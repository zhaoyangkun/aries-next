<script setup lang="ts">
/** 多页签栏：已访问页面的页签展示、图标映射、切换与关闭。 */
import { ChevronDownIcon, XIcon } from '@lucide/vue'
import { storeToRefs } from 'pinia'
import { Button } from '@/components/ui/button'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import { resolveNavRoute } from '@/shared/utils/nav-route'
import { useTabsStore, type PageTab } from '@/stores/tabs'

const route = useRoute()
const router = useRouter()
const tabsStore = useTabsStore()

const { tabs } = storeToRefs(tabsStore)

// 访问即开标签；概览固定不可关闭。
watch(() => route.fullPath, () => {
  const resolved = resolveNavRoute(route.path, route.meta.title)
  tabsStore.open({
    path: route.path,
    title: resolved.title,
    closable: route.path !== '/dashboard',
  })
}, { immediate: true })

function isActive(tab: PageTab) {
  return route.path === tab.path
}

function go(tab: PageTab) {
  if (!isActive(tab))
    router.push(tab.path)
}

function closeTab(tab: PageTab) {
  const next = tabsStore.close(tab.path)
  // 关闭的是当前页时跳到相邻标签；无标签可去时回概览。
  if (isActive(tab))
    router.push(next ?? '/dashboard')
}

function closeOthers() {
  tabsStore.closeOthers(route.path)
  if (!tabsStore.tabs.some(tab => tab.path === route.path))
    router.push('/dashboard')
}

function closeAll() {
  tabsStore.closeAll()
  if (!tabsStore.tabs.some(tab => tab.path === route.path))
    router.push('/dashboard')
}

const otherClosable = computed(() => tabs.value.some(tab => tab.closable && tab.path !== route.path))
const anyClosable = computed(() => tabs.value.some(tab => tab.closable))
// 缓存每个页签对应的图标组件，避免渲染期间重复调用 resolveNavRoute。
const displayTabs = computed(() => tabs.value.map(tab => ({
  tab,
  icon: resolveNavRoute(tab.path).icon,
})))
</script>

<template>
  <div class="flex h-10 shrink-0 items-center gap-1.5 border-b border-border/80 bg-muted/35 px-3" aria-label="页面标签">
    <div class="flex min-w-0 flex-1 items-center gap-1 overflow-x-auto py-1" role="tablist">
      <div
        v-for="{ tab, icon } in displayTabs"
        :key="tab.path"
        role="tab"
        tabindex="0"
        :aria-selected="isActive(tab)"
        class="group flex h-7 shrink-0 cursor-pointer items-center gap-1.5 rounded-md border px-2.5 text-xs transition-colors outline-none select-none focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/30"
        :class="isActive(tab)
          ? 'border-border/80 bg-background font-medium text-foreground shadow-2xs'
          : 'border-transparent text-muted-foreground hover:bg-background/60 hover:text-foreground'"
        @click="go(tab)"
        @keydown.enter.self.prevent="go(tab)"
        @keydown.space.self.prevent="go(tab)"
        @auxclick.middle.prevent="tab.closable && closeTab(tab)"
      >
        <component
          :is="icon"
          v-if="icon"
          :stroke-width="1.75"
          class="size-3.5 shrink-0"
          :class="isActive(tab) ? 'text-primary' : 'text-muted-foreground/75'"
        />
        <span class="max-w-32 truncate">{{ tab.title }}</span>
        <button
          v-if="tab.closable"
          type="button"
          class="-mr-1 rounded-sm p-0.5 transition-[background-color,opacity] hover:bg-muted sm:opacity-0 sm:group-hover:opacity-100 sm:group-focus-within:opacity-100"
          :class="isActive(tab) ? 'opacity-65 sm:opacity-65 hover:opacity-100' : 'opacity-40 sm:opacity-0'"
          :aria-label="`关闭标签：${tab.title}`"
          @click.stop="closeTab(tab)"
        >
          <XIcon :stroke-width="1.75" class="size-3" />
        </button>
      </div>
    </div>

    <DropdownMenu>
      <DropdownMenuTrigger as-child>
        <Button variant="ghost" size="icon-sm" class="size-7 shrink-0 text-muted-foreground hover:text-foreground" aria-label="标签操作">
          <ChevronDownIcon :stroke-width="1.75" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" class="w-36">
        <DropdownMenuItem :disabled="!otherClosable" @click="closeOthers">
          关闭其他标签
        </DropdownMenuItem>
        <DropdownMenuItem :disabled="!anyClosable" @click="closeAll">
          关闭全部标签
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  </div>
</template>
