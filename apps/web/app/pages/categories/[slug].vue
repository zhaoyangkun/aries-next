<script setup lang="ts">
/** 分类详情页：该分类下的文章分页列表。 */
import type { PublicArticlePage, PublicCategory } from '~/composables/usePublicApi'
import { buildBreadcrumbJsonLd, serializeJsonLd } from '~/utils/seo'

const route = useRoute()

const slug = computed(() => String(route.params.slug))
const page = computed(() => Math.max(1, Number(route.query.page) || 1))

// 未知分类 Slug 时后端返回 404，由 usePublicApi 转为 error.vue；独立数据并行获取以缩短 SSR 等待
const [
  { data, status },
  { data: categories },
  { resolveTags },
] = await Promise.all([
  usePublicApi<PublicArticlePage>(
    'category-articles',
    () => `/categories/${slug.value}/articles`,
    { query: { page }, watch: [slug, page] },
  ),
  // 分类名称/描述用于标题与 SEO；标签表供卡片标签 chips 查名
  usePublicApi<PublicCategory[]>('category-list', '/categories'),
  useTags(),
])
const category = computed(() => (categories.value ?? []).find((c) => c.slug === slug.value))

const siteUrl = useSiteUrl()

usePageSeo({
  title: () =>
    `${category.value?.name ?? slug.value} 分类${page.value > 1 ? ` - 第 ${page.value} 页` : ''}`,
  description: () =>
    category.value?.description || `分类「${category.value?.name ?? slug.value}」下的文章`,
})
useCanonical(
  computed(() =>
    page.value > 1 ? `/categories/${slug.value}?page=${page.value}` : `/categories/${slug.value}`,
  ),
)
useHead(
  computed(() => {
    const ld = buildBreadcrumbJsonLd(siteUrl.value, [
      { name: '首页', path: '/' },
      { name: '分类', path: '/categories' },
      { name: category.value?.name ?? slug.value, path: `/categories/${slug.value}` },
    ])
    return ld ? { script: [{ type: 'application/ld+json' as const, innerHTML: serializeJsonLd(ld) }] } : {}
  }),
)
</script>

<template>
  <PageHero
    :title="category?.name ?? slug"
    label="分类"
    :description="category?.description || undefined"
  />

  <section
    class="article-list transition-opacity duration-150"
    :class="status === 'pending' && data ? 'pointer-events-none opacity-60' : ''"
    :aria-busy="status === 'pending'"
    aria-label="分类文章列表"
    aria-live="polite"
  >
    <ArticleListSkeleton v-if="status === 'pending' && !data" :count="4" />
    <AppEmptyState v-else-if="!data || data.items.length === 0" icon="folder" message="该分类下暂无文章" />
    <template v-else>
      <ArticleCard
        v-for="article in data.items"
        :key="article.id"
        :article="article"
        :category="category"
        :tags="resolveTags(article.tag_ids)"
      />
      <AppPagination :page="data.page" :page-size="data.page_size" :total="data.total" />
    </template>
  </section>
</template>
