<script setup lang="ts">
/** 首页：Hero 区 + 最新文章分页列表。 */
import type {
  PublicArticlePage,
  PublicCategory,
  PublicHomepageSection,
  PublicTaxonomyRef,
} from '~/composables/usePublicApi'
import { buildWebSiteJsonLd, normalizeSiteOrigin, serializeJsonLd } from '~/utils/seo'

const route = useRoute()
const site = await useSite()
const siteUrl = useSiteUrl()

const page = computed(() => Math.max(1, Number(route.query.page) || 1))
const homepageEnabled = computed(() => page.value === 1)

// 三个独立请求并行执行，减少 SSR 首屏等待；分类表与标签表用于 id → 名称/Slug 映射
const [
  { data, status },
  { data: categories },
  { resolveTags },
  { data: homepageSections },
] = await Promise.all([
  usePublicApi<PublicArticlePage>('article-feed', '/articles', {
    query: { page },
    watch: [page],
  }),
  usePublicApi<PublicCategory[]>('category-list', '/categories'),
  useTags(),
  usePublicApi<PublicHomepageSection[]>('homepage-sections', '/homepage', {
    enabled: homepageEnabled,
    watch: [homepageEnabled],
  }),
])

const categoryMap = computed(() => {
  const map = new Map<number, PublicTaxonomyRef>()
  for (const c of categories.value ?? []) map.set(c.id, c)
  return map
})

// 分页页标题带上页码，保证各页 Title 唯一
useSeoMeta({
  title: () => (page.value > 1 ? `最新文章 - 第 ${page.value} 页` : '最新文章'),
  description: () => site.value.site_description || '最新发布的文章',
  ogTitle: () => site.value.site_name,
  ogDescription: () => site.value.site_description,
  ogType: 'website',
  ogUrl: () => {
    const origin = normalizeSiteOrigin(siteUrl.value)
    if (!origin) return undefined
    return page.value > 1 ? `${origin}/?page=${page.value}` : `${origin}/`
  },
  ogImage: () => toAbsoluteUrl(site.value.default_cover_url, siteUrl.value),
  twitterCard: 'summary_large_image',
  twitterTitle: () => site.value.site_name,
  twitterDescription: () => site.value.site_description || '最新发布的文章',
  twitterImage: () => toAbsoluteUrl(site.value.default_cover_url, siteUrl.value),
})
useCanonical(computed(() => (page.value > 1 ? `/?page=${page.value}` : '/')))
useHead(
  computed(() => {
    if (page.value > 1) return {}
    const ld = buildWebSiteJsonLd(siteUrl.value, site.value.site_name, site.value.site_description)
    if (!ld) return {}
    return {
      script: [
        {
          type: 'application/ld+json' as const,
          innerHTML: serializeJsonLd(ld),
        },
      ],
    }
  }),
)
</script>

<template>
  <!-- 全屏封面：站点名 + slogan + 下滑箭头（xue 式首页） -->
  <HomeHero />

  <template v-if="page === 1">
    <section
      v-for="section in homepageSections ?? []"
      :key="section.id"
      class="mb-12"
      :aria-label="section.title || '策划文章'"
    >
      <div class="mb-5">
        <h2 class="list-heading">{{ section.title || '精选内容' }}</h2>
        <p v-if="section.subtitle" class="mt-2 text-sm text-muted-foreground">{{ section.subtitle }}</p>
      </div>
      <div v-if="section.articles.length" class="article-list">
        <ArticleCard
          v-for="article in section.articles"
          :key="article.id"
          :article="article"
          :category="article.category_id != null ? categoryMap.get(article.category_id) : undefined"
          :tags="resolveTags(article.tag_ids)"
        />
      </div>
    </section>

    <ContinueReadingBar />
  </template>

  <section id="article-list" class="scroll-mt-24" aria-label="文章列表" aria-live="polite">
    <h2 class="list-heading">最新文章</h2>
    <div
      class="article-list transition-opacity duration-150"
      :class="status === 'pending' && data ? 'pointer-events-none opacity-60' : ''"
      :aria-busy="status === 'pending'"
    >
      <ArticleListSkeleton v-if="status === 'pending' && !data" :count="4" />
      <AppEmptyState v-else-if="!data || data.items.length === 0" icon="article" message="暂无已发布文章" />
      <template v-else>
        <ArticleCard
          v-for="article in data.items"
          :key="article.id"
          :article="article"
          :category="article.category_id != null ? categoryMap.get(article.category_id) : undefined"
          :tags="resolveTags(article.tag_ids)"
        />
        <AppPagination :page="data.page" :page-size="data.page_size" :total="data.total" hash="#article-list" />
      </template>
    </div>
  </section>
  <SubscriptionForm />
</template>
