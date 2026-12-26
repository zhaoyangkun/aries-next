<script setup lang="ts">
/** 标签详情页：该标签下的文章分页列表。 */
import type { PublicArticlePage } from '~/composables/usePublicApi'
import { buildBreadcrumbJsonLd, serializeJsonLd } from '~/utils/seo'

const route = useRoute()

const slug = computed(() => String(route.params.slug))
const page = computed(() => Math.max(1, Number(route.query.page) || 1))

// 未知标签 Slug 时后端返回 404，由 usePublicApi 转为 error.vue；文章与标签表并行获取
const [
  { data, status },
  { tags, resolveTags },
] = await Promise.all([
  usePublicApi<PublicArticlePage>(
    'tag-articles',
    () => `/tags/${slug.value}/articles`,
    { query: { page }, watch: [slug, page] },
  ),
  useTags(),
])
const tag = computed(() => tags.value.find((t) => t.slug === slug.value))

const siteUrl = useSiteUrl()

usePageSeo({
  title: () =>
    `${tag.value?.name ?? slug.value} 标签${page.value > 1 ? ` - 第 ${page.value} 页` : ''}`,
  description: () => `标签「${tag.value?.name ?? slug.value}」下的文章`,
})
useCanonical(
  computed(() =>
    page.value > 1 ? `/tags/${slug.value}?page=${page.value}` : `/tags/${slug.value}`,
  ),
)
useHead(
  computed(() => {
    const ld = buildBreadcrumbJsonLd(siteUrl.value, [
      { name: '首页', path: '/' },
      { name: '标签', path: '/tags' },
      { name: tag.value?.name ?? slug.value, path: `/tags/${slug.value}` },
    ])
    return ld ? { script: [{ type: 'application/ld+json' as const, innerHTML: serializeJsonLd(ld) }] } : {}
  }),
)
</script>

<template>
  <PageHero
    :title="tag?.name ?? slug"
    label="标签"
    :description="tag ? `共 ${tag.article_count} 篇文章` : undefined"
  />

  <section
    class="article-list transition-opacity duration-150"
    :class="status === 'pending' && data ? 'pointer-events-none opacity-60' : ''"
    :aria-busy="status === 'pending'"
    aria-label="标签文章列表"
    aria-live="polite"
  >
    <ArticleListSkeleton v-if="status === 'pending' && !data" :count="4" />
    <AppEmptyState v-else-if="!data || data.items.length === 0" icon="tag" message="该标签下暂无文章" />
    <template v-else>
      <ArticleCard
        v-for="article in data.items"
        :key="article.id"
        :article="article"
        :tags="resolveTags(article.tag_ids)"
      />
      <AppPagination :page="data.page" :page-size="data.page_size" :total="data.total" />
    </template>
  </section>
</template>
