<script setup lang="ts">
// 文章列表骨架屏：几何尺寸与 ArticleCard（.post-item）对齐，避免异步加载时版面跳动
withDefaults(
  defineProps<{
    /** 渲染的骨架条目数量 */
    count?: number
  }>(),
  { count: 4 },
)
</script>

<template>
  <div class="divide-y" role="status" aria-label="正在加载文章列表">
    <div
      v-for="index in count"
      :key="index"
      class="-mx-3 flex flex-col gap-4 rounded-2xl px-3 py-8 sm:-mx-4 sm:flex-row sm:gap-8 sm:px-4"
      aria-hidden="true"
    >
      <div class="min-w-0 flex-1 space-y-3">
        <div class="flex items-center gap-2">
          <div class="h-4 w-20 animate-pulse rounded-full bg-muted" />
          <div class="h-4 w-14 animate-pulse rounded-full bg-muted" />
        </div>
        <div class="h-7 w-4/5 animate-pulse rounded-md bg-muted" />
        <div class="space-y-2 pt-1">
          <div class="h-4 w-full animate-pulse rounded bg-muted/80" />
          <div class="h-4 w-3/4 animate-pulse rounded bg-muted/80" />
        </div>
        <div class="flex items-center gap-3 pt-2">
          <div class="h-4 w-16 animate-pulse rounded bg-muted" />
          <div class="h-4 w-12 animate-pulse rounded-full bg-muted/70" />
        </div>
      </div>
      <div
        v-if="index % 2 === 1"
        class="aspect-[3/2] w-full animate-pulse rounded-lg bg-muted sm:order-last sm:w-52 sm:shrink-0"
      />
    </div>
    <span class="sr-only">加载中…</span>
  </div>
</template>
