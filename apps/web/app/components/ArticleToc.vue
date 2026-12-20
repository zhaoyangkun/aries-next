<script setup lang="ts">
// 桌面端（xl 侧栏）文章目录：提取逻辑在 useArticleToc（与移动端 TocDrawer 共用），
// 这里只负责把「当前文章是否存在目录」同步给浮动工具栏（hasToc 供其决定是否展示目录按钮）
const { items, activeId } = useArticleToc()
const { hasToc } = useTocDrawer()

watch(
  items,
  (list) => {
    hasToc.value = list.length > 0
  },
  { immediate: true },
)

onBeforeUnmount(() => {
  hasToc.value = false
})
</script>

<template>
  <nav v-if="items.length > 0" aria-label="文章目录" class="text-sm">
    <p class="m-0 flex items-center gap-1.5 text-xs font-medium tracking-widest text-primary uppercase">
      <svg
        xmlns="http://www.w3.org/2000/svg"
        width="13"
        height="13"
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        stroke-width="2"
        stroke-linecap="round"
        stroke-linejoin="round"
        aria-hidden="true"
      >
        <path d="M3 6h18" />
        <path d="M3 12h12" />
        <path d="M3 18h8" />
      </svg>
      <span>目录</span>
    </p>
    <ul class="thin-scrollbar mt-3 max-h-[calc(100vh-9rem)] space-y-1 overflow-y-auto border-l border-border pl-0 pr-1">
      <li v-for="item in items" :key="item.id" class="list-none">
        <a
          :href="`#${item.id}`"
          class="-ml-px block rounded-r-md border-l-2 py-1 pr-2 text-[13px] leading-snug no-underline transition-colors"
          :class="[
            item.level === 3 ? 'pl-5' : 'pl-3',
            activeId === item.id
              ? 'border-primary bg-primary/[0.06] font-medium text-title'
              : 'border-transparent text-muted-foreground hover:bg-muted/50 hover:text-foreground',
          ]"
        >
          <span class="line-clamp-2">{{ item.text }}</span>
        </a>
      </li>
    </ul>
  </nav>
</template>
