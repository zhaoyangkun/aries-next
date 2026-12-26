<script setup lang="ts">
/** 命令面板内容搜索：防抖请求、取消旧请求并忽略过期响应。 */
import type { Component } from 'vue'
import { FileTextIcon, GlobeIcon, ImageIcon, ImagesIcon, LayoutPanelTopIcon, LoaderCircleIcon, NotebookPenIcon } from '@lucide/vue'
import { CommandGroup, CommandItem } from '@/components/ui/command'
import { getApiError } from '@/shared/api/client'
import { searchAdminContent, type AdminSearchItem } from '@/modules/search/api'

const props = defineProps<{ keyword: string }>()
const emit = defineEmits<{ select: [] }>()
const router = useRouter()
const items = ref<AdminSearchItem[]>([])
const loading = ref(false)
const error = ref('')
let controller: AbortController | null = null
let timer: ReturnType<typeof setTimeout> | undefined
let generation = 0

const labels: Record<string, string> = {
  article: '文章', page: '页面', journal: '日志', gallery: '图库', link: '友链', media: '媒体',
}
const icons: Record<string, Component> = {
  article: FileTextIcon, page: LayoutPanelTopIcon, journal: NotebookPenIcon,
  gallery: ImagesIcon, link: GlobeIcon, media: ImageIcon,
}

async function search(keyword: string, currentGeneration: number) {
  controller?.abort()
  controller = new AbortController()
  loading.value = true
  error.value = ''
  try {
    const result = await searchAdminContent(keyword, controller.signal)
    if (currentGeneration === generation) items.value = result
  }
  catch (requestError) {
    if (currentGeneration === generation && !controller?.signal.aborted) {
      error.value = getApiError(requestError, '搜索失败，请稍后重试')
      items.value = []
    }
  }
  finally {
    if (currentGeneration === generation) loading.value = false
  }
}

watch(() => props.keyword, (value) => {
  const keyword = value.trim()
  generation += 1
  const currentGeneration = generation
  if (timer) clearTimeout(timer)
  controller?.abort()
  if (!keyword) {
    items.value = []
    loading.value = false
    error.value = ''
    return
  }
  loading.value = true
  timer = setTimeout(() => void search(keyword, currentGeneration), 250)
}, { immediate: true })

onBeforeUnmount(() => {
  if (timer) clearTimeout(timer)
  controller?.abort()
})

function open(item: AdminSearchItem) {
  emit('select')
  router.push(item.url)
}
</script>

<template>
  <CommandGroup v-if="keyword.trim()" heading="内容搜索">
    <CommandItem v-if="loading" value="正在搜索内容" disabled>
      <LoaderCircleIcon class="animate-spin" /> 正在搜索…
    </CommandItem>
    <CommandItem v-else-if="error" :value="error" disabled>{{ error }}</CommandItem>
    <template v-if="!loading && !error">
      <CommandItem
        v-for="item in items"
        :key="`${item.resource_type}-${item.id}`"
        :value="`${item.title} ${item.excerpt} ${item.resource_type}`"
        @select="open(item)"
      >
        <component :is="icons[item.resource_type]" class="size-4 text-muted-foreground" />
        <div class="min-w-0 flex-1">
          <div class="truncate text-sm">{{ item.title }}</div>
          <div v-if="item.excerpt" class="truncate text-xs text-muted-foreground">{{ item.excerpt }}</div>
        </div>
        <span class="shrink-0 text-xs text-muted-foreground">{{ labels[item.resource_type] }} · {{ item.status }}</span>
      </CommandItem>
    </template>
  </CommandGroup>
</template>
