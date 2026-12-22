<script setup lang="ts">
/** 分类列表页：全部分类及文章数。 */
import type { PublicCategory } from '~/composables/usePublicApi'

const { data: categories, status } = await usePublicApi<PublicCategory[]>(
  'category-list',
  '/categories',
)

useSeoMeta({
  title: '分类',
  description: '按分类浏览文章',
})
useCanonical('/categories')
</script>

<template>
  <PageHero title="分类" label="按主题浏览" />

  <div v-if="status === 'pending'" class="mt-10 grid gap-4 sm:grid-cols-2 lg:grid-cols-3" role="status" aria-label="正在加载分类">
    <div v-for="i in 6" :key="i" class="h-24 animate-pulse rounded-xl bg-muted" aria-hidden="true" />
  </div>
  <AppEmptyState v-else-if="!categories || categories.length === 0" icon="folder" message="暂无分类" />
  <div v-else class="mt-10 grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
    <NuxtLink
      v-for="category in categories"
      :key="category.id"
      :to="`/categories/${category.slug}`"
      class="group flex flex-col justify-between rounded-xl border border-border/80 bg-card p-5 no-underline shadow-xs transition-[border-color,box-shadow,transform] duration-200 hover:-translate-y-0.5 hover:border-primary/50 hover:shadow-md motion-reduce:transition-none motion-reduce:transform-none"
    >
      <div>
        <div class="flex items-center justify-between gap-2">
          <h2 class="m-0 text-base font-semibold text-title transition-colors group-hover:text-primary">{{ category.name }}</h2>
          <span class="shrink-0 rounded-full bg-muted px-2.5 py-0.5 text-xs tabular-nums text-muted-foreground transition-colors group-hover:bg-primary/10 group-hover:text-primary">
            {{ category.article_count }} 篇
          </span>
        </div>
        <p v-if="category.description" class="mt-2.5 mb-0 line-clamp-2 text-sm leading-relaxed text-muted-foreground">
          {{ category.description }}
        </p>
      </div>
      <span class="mt-4 inline-flex items-center gap-1 text-xs font-medium text-muted-foreground transition-colors group-hover:text-primary">
        浏览文章
        <span class="inline-block transition-transform duration-200 group-hover:translate-x-0.5 motion-reduce:transform-none">→</span>
      </span>
    </NuxtLink>
  </div>
</template>
