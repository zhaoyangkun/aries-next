<script setup lang="ts">
/** 命令面板（Cmd+K）：页面跳转、主题切换等全局命令入口。 */
import { SearchIcon, SearchXIcon } from '@lucide/vue'
import { useEventListener } from '@vueuse/core'

import { Button } from '@/components/ui/button'
import { CommandDialog, CommandEmpty, CommandInput, CommandList, CommandSeparator } from '@/components/ui/command'
import { Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { Kbd, KbdGroup } from '@/components/ui/kbd'

import CommandChangeTheme from './command-change-theme.vue'
import CommandSearchResults from './command-search-results.vue'
import CommandToPage from './command-to-page.vue'

const open = shallowRef(false)
const keyword = ref('')
// 首次打开前不挂载命令面板 Dialog 与列表项，减少所有后台页面的初始组件树开销。
const hasOpened = shallowRef(false)

useEventListener('keydown', (event: KeyboardEvent) => {
  if (event.key === 'k' && (event.metaKey || event.ctrlKey)) {
    event.preventDefault()
    handleOpenChange()
  }
})

function handleOpenChange() {
  hasOpened.value = true
  open.value = !open.value
}

function closePanel() {
  open.value = false
}

const firstKey = computed(() => navigator?.userAgent.includes('Mac OS') ? '⌘' : 'Ctrl')
</script>

<template>
  <div>
    <button
      type="button"
      class="text-sm h-8 items-center justify-between text-muted-foreground border bg-background px-2.5 rounded-md md:min-w-48 cursor-pointer hidden md:flex hover:bg-accent/50 hover:text-foreground transition-colors focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/30 outline-none"
      aria-label="打开命令面板"
      @click="handleOpenChange"
    >
      <div class="flex items-center gap-1.5">
        <SearchIcon :stroke-width="1.75" class="size-3.5" />
        <span class="text-xs">{{ $t('homePage.searchKeyWords') }}</span>
      </div>
      <KbdGroup>
        <Kbd>{{ firstKey }}</Kbd>
        <Kbd>K</Kbd>
      </KbdGroup>
    </button>

    <Button variant="outline" size="icon-sm" class="md:hidden" aria-label="打开命令面板" @click="handleOpenChange">
      <SearchIcon :stroke-width="1.75" />
    </Button>

    <CommandDialog v-if="hasOpened" v-model:open="open">
      <CommandInput placeholder="搜索菜单、文章、页面、媒体…" @update:model-value="keyword = String($event)" />
      <CommandList>
        <CommandEmpty>
          <Empty class="py-8">
            <EmptyHeader>
              <EmptyMedia variant="icon">
                <SearchXIcon :stroke-width="1.75" />
              </EmptyMedia>
              <EmptyTitle>未找到匹配结果</EmptyTitle>
              <EmptyDescription>
                试试其他关键词或检查拼写。
              </EmptyDescription>
            </EmptyHeader>
          </Empty>
        </CommandEmpty>

        <CommandSearchResults :keyword="keyword" @select="closePanel" />
        <CommandToPage @select="closePanel" />
        <CommandSeparator />
        <CommandChangeTheme @select="closePanel" />
      </CommandList>

      <div class="flex items-center justify-between border-t bg-muted/30 px-3.5 py-2 text-[11px] text-muted-foreground">
        <div class="flex items-center gap-3">
          <span class="inline-flex items-center gap-1">
            <Kbd>↑</Kbd>
            <Kbd>↓</Kbd>
            <span>选择</span>
          </span>
          <span class="inline-flex items-center gap-1">
            <Kbd>↵</Kbd>
            <span>打开</span>
          </span>
        </div>
        <span class="inline-flex items-center gap-1">
          <Kbd>Esc</Kbd>
          <span>关闭</span>
        </span>
      </div>
    </CommandDialog>
  </div>
</template>
