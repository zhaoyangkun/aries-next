<script setup lang="ts">
/** AI 内链建议弹窗：生成、查看证据与 Diff，应用操作交给编辑器保存。 */
import { LoaderCircleIcon, SparklesIcon } from '@lucide/vue'
import { toast } from 'vue-sonner'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { contentMaintenanceApi, type ContentSuggestion } from '@/modules/content-maintenance/api'
import { jobsApi } from '@/modules/jobs/api'
import { getApiError } from '@/shared/api/client'
import { applyInternalLink } from '@/modules/articles/utils/internalLinks'

const open = defineModel<boolean>('open', { required: true })
const props = defineProps<{ articleId: number, markdown: string }>()
const emit = defineEmits<{ apply: [suggestion: ContentSuggestion] }>()
const items = ref<ContentSuggestion[]>([])
const loading = ref(false)
const generating = ref(false)

async function load() {
  loading.value = true
  try {
    const result = await contentMaintenanceApi.listArticleSuggestions(props.articleId)
    items.value = result.items.filter(item => item.kind === 'internal_link')
  }
  catch (error) { toast.error(getApiError(error, '内链建议加载失败')) }
  finally { loading.value = false }
}

async function generate() {
  generating.value = true
  try {
    let job = await contentMaintenanceApi.createInternalLinks(props.articleId)
    for (let attempt = 0; attempt < 20 && ['pending', 'running'].includes(job.status); attempt++) {
      await new Promise(resolve => setTimeout(resolve, 1500))
      job = await jobsApi.get(job.id)
    }
    if (job.status === 'failed') throw new Error(job.error_message ?? 'AI 内链任务失败')
    await load()
    toast.success('内链建议已更新')
  }
  catch (error) { toast.error(getApiError(error, '生成内链建议失败')) }
  finally { generating.value = false }
}

function preview(item: ContentSuggestion) {
  return applyInternalLink(props.markdown, item)
}

watch(open, value => { if (value) void load() })
</script>

<template>
  <Dialog v-model:open="open">
    <DialogContent class="max-h-[85dvh] overflow-y-auto sm:max-w-3xl">
      <DialogHeader><DialogTitle>AI 内链建议</DialogTitle><DialogDescription>AI 只生成建议。应用后正文仍需通过编辑器保存，不会自动发布。</DialogDescription></DialogHeader>
      <div class="flex justify-end"><Button :disabled="generating" @click="generate"><LoaderCircleIcon v-if="generating" class="animate-spin" /><SparklesIcon v-else />生成建议</Button></div>
      <div v-if="loading" class="py-6 text-center text-sm text-muted-foreground">正在加载…</div>
      <div v-else-if="items.length === 0" class="rounded-lg border border-dashed p-8 text-center text-sm text-muted-foreground">暂无内链建议，请先保存正文并生成。</div>
      <div v-else class="space-y-4">
        <div v-for="item in items" :key="item.id" class="rounded-lg border p-4">
          <div class="flex flex-wrap items-center gap-2"><span class="font-medium">{{ item.article_title }}</span><Badge variant="outline">{{ item.status }}</Badge><span class="text-xs text-muted-foreground">→ {{ item.target_slug }}</span></div>
          <p class="mt-2 text-sm">{{ item.message }}</p><p v-if="item.reason" class="mt-1 text-xs text-muted-foreground">{{ item.reason }}</p>
          <div class="mt-3 grid gap-2 text-xs md:grid-cols-2"><pre class="overflow-auto rounded bg-muted p-3 whitespace-pre-wrap">{{ item.source_excerpt }}</pre><pre class="overflow-auto rounded bg-muted p-3 whitespace-pre-wrap">{{ preview(item) ?? '原句不唯一或正文已变化，请重新生成' }}</pre></div>
          <div v-if="item.status === 'pending'" class="mt-3 flex justify-end gap-2"><Button variant="ghost" size="sm" @click="contentMaintenanceApi.dismiss(item.id).then(load)">忽略</Button><Button size="sm" :disabled="!preview(item)" @click="emit('apply', item)">应用并保存</Button></div>
        </div>
      </div>
    </DialogContent>
  </Dialog>
</template>
