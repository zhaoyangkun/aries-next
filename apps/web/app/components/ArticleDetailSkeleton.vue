<script setup lang="ts">
// 文章详情页骨架屏：匹配正文栏 + 桌面侧栏目录布局，减少首次切换与加载时的视觉闪烁
</script>

<template>
  <div class="xl:flex xl:items-start xl:gap-12" role="status" aria-label="正在加载文章详情">
    <div class="mx-auto min-w-0 max-w-3xl flex-1 space-y-6 xl:mx-0" aria-hidden="true">
      <div class="space-y-3">
        <div class="flex items-center gap-2">
          <div class="h-5 w-14 animate-pulse rounded-full bg-muted" />
          <div class="h-5 w-16 animate-pulse rounded-full bg-muted" />
        </div>
        <div class="h-10 w-5/6 animate-pulse rounded-lg bg-muted" />
        <div class="h-10 w-2/3 animate-pulse rounded-lg bg-muted sm:hidden" />
        <div class="flex flex-wrap items-center gap-3 pt-1">
          <div class="h-4 w-28 animate-pulse rounded bg-muted/80" />
          <div class="h-4 w-16 animate-pulse rounded bg-muted/80" />
          <div class="h-4 w-20 animate-pulse rounded bg-muted/80" />
        </div>
      </div>
      <div class="aspect-[21/9] w-full animate-pulse rounded-xl bg-muted" />
      <div class="space-y-3 pt-2">
        <div class="h-4 w-full animate-pulse rounded bg-muted/80" />
        <div class="h-4 w-11/12 animate-pulse rounded bg-muted/80" />
        <div class="h-4 w-4/5 animate-pulse rounded bg-muted/80" />
        <div class="h-4 w-full animate-pulse rounded bg-muted/80" />
        <div class="h-4 w-3/4 animate-pulse rounded bg-muted/80" />
      </div>
    </div>
    <div class="hidden w-56 shrink-0 space-y-2.5 xl:block" aria-hidden="true">
      <div class="h-3.5 w-12 animate-pulse rounded bg-muted" />
      <div class="h-4 w-40 animate-pulse rounded bg-muted/80" />
      <div class="h-4 w-32 animate-pulse rounded bg-muted/70" />
      <div class="h-4 w-44 animate-pulse rounded bg-muted/80" />
      <div class="h-4 w-28 animate-pulse rounded bg-muted/70" />
    </div>
    <span class="sr-only">加载中…</span>
  </div>
</template>
