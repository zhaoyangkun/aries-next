<script setup lang="ts">
/** 专栏详情页：按专栏顺序展示已发布文章目录。 */
import { buildBreadcrumbJsonLd, serializeJsonLd } from '~/utils/seo'

interface SeriesArticle {
  slug: string
  title: string
  summary: string
  position: number
  published_at: string | null
}

interface SeriesDetail {
  slug: string
  title: string
  description: string
  cover_url: string | null
  articles: SeriesArticle[]
}

const route = useRoute()
const slug = computed(() => String(route.params.slug ?? ''))

const { data: series, status } = await usePublicApi<SeriesDetail>(
  'series-detail',
  () => `/series/${encodeURIComponent(slug.value)}`,
  { watch: [slug] },
)

const siteUrl = useSiteUrl()

usePageSeo({
  title: () => series.value?.title ?? '专栏',
  description: () => series.value?.description || undefined,
})
useCanonical(computed(() => `/series/${slug.value}`))
useHead(
  computed(() => {
    const ld = buildBreadcrumbJsonLd(siteUrl.value, [
      { name: '首页', path: '/' },
      { name: '专栏', path: '/series' },
      { name: series.value?.title ?? slug.value, path: `/series/${slug.value}` },
    ])
    return ld ? { script: [{ type: 'application/ld+json' as const, innerHTML: serializeJsonLd(ld) }] } : {}
  }),
)
</script>

<template>
  <PageHero
    :title="series?.title ?? slug"
    label="专栏系列"
    :description="series?.description || undefined"
    :cover-url="series?.cover_url || undefined"
  />

  <div v-if="status === 'pending'" class="mx-auto mt-10 max-w-3xl space-y-3">
    <div v-for="i in 4" :key="i" class="h-16 animate-pulse rounded-xl bg-muted" aria-hidden="true" />
  </div>
  <AppEmptyState v-else-if="!series || series.articles.length === 0" icon="article" message="该专栏暂无已发布文章" />

  <ol v-else class="mx-auto mt-10 max-w-3xl list-none space-y-3 p-0">
    <li v-for="(article, index) in series.articles" :key="article.slug">
      <NuxtLink
        :to="`/articles/${article.slug}`"
        class="group flex items-start gap-4 rounded-xl border border-border/80 bg-card p-4 no-underline shadow-xs transition-[border-color,box-shadow] hover:border-primary/40 hover:shadow-sm"
      >
        <span class="grid size-8 shrink-0 place-items-center rounded-lg bg-primary/10 text-sm font-semibold text-primary tabular-nums">
          {{ index + 1 }}
        </span>
        <div class="min-w-0 flex-1">
          <h2 class="m-0 text-base font-semibold text-title transition-colors group-hover:text-primary">{{ article.title }}</h2>
          <p v-if="article.summary" class="m-0 mt-1 line-clamp-2 text-xs leading-relaxed text-muted-foreground">{{ article.summary }}</p>
          <time v-if="article.published_at" class="mt-1.5 block text-xs text-muted-foreground tabular-nums">
            {{ formatDate(article.published_at) }}
          </time>
        </div>
      </NuxtLink>
    </li>
  </ol>
</template>
