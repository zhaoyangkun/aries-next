<script setup lang="ts">
/** 草稿临时分享只读预览页：禁止搜索引擎收录，始终动态 SSR。 */
import type { PublicTaxonomyRef } from '~/composables/usePublicApi'

interface PreviewArticle {
  title: string
  slug: string
  status: string
  summary: string
  ai_brief?: string | null
  cover_url: string | null
  category: PublicTaxonomyRef | null
  tags: PublicTaxonomyRef[]
  rendered_html: string
  scheduled_at: string | null
  updated_at: string
  expires_at: string
}

const route = useRoute()
const token = computed(() => String(route.params.token ?? ''))

const { data: article, status } = await usePublicApi<PreviewArticle>(
  'article-preview',
  () => `/preview/${encodeURIComponent(token.value)}`,
  { watch: [token] },
)

const {
  coverUrl: displayCoverUrl,
  isOwnCover,
  isBuiltinDefault,
  onCoverError,
} = useArticleCover(() => article.value?.cover_url)

useHead({
  title: () => (article.value ? `[预览] ${article.value.title}` : '草稿预览'),
  meta: [
    { name: 'robots', content: 'noindex, nofollow' },
    // 双保险：配合 Route Rule 的 Referrer-Policy，避免预览 Token 经 Referer 外泄。
    { name: 'referrer', content: 'no-referrer' },
  ],
})
</script>

<template>
  <ArticleDetailSkeleton v-if="status === 'pending'" />

  <article v-else-if="article" class="mx-auto max-w-3xl">
    <div
      class="article-callout article-callout--warning mb-8 flex flex-wrap items-center justify-between gap-2 text-xs"
      role="note"
    >
      <span class="text-foreground/85">
        <strong class="font-semibold text-title">草稿只读预览</strong>（状态：{{ article.status }}）
        <template v-if="article.scheduled_at"> · 计划发布：{{ formatDateTime(article.scheduled_at) }}</template>
      </span>
      <span class="text-muted-foreground tabular-nums">链接有效期至 {{ formatDateTime(article.expires_at) }}</span>
    </div>

    <header>
      <div v-if="article.category" class="text-xs text-muted-foreground">
        <span class="post-category">{{ article.category.name }}</span>
      </div>
      <h1 class="mt-3 text-3xl font-semibold leading-tight tracking-tight sm:text-4xl">
        {{ article.title }}
      </h1>
      <p class="mt-3 text-xs text-muted-foreground tabular-nums">最后编辑于 {{ formatDateTime(article.updated_at) }}</p>
      <div v-if="article.tags.length > 0" class="mt-4 flex flex-wrap gap-2">
        <span v-for="tag in article.tags" :key="tag.id" class="post-tag">#{{ tag.name }}</span>
      </div>
    </header>

    <img
      v-if="displayCoverUrl"
      :src="thumbUrl(displayCoverUrl, 768)"
      :alt="article.title"
      :width="isBuiltinDefault ? 1200 : undefined"
      :height="isBuiltinDefault ? 800 : undefined"
      class="mt-8 w-full rounded-xl object-cover shadow-xs ring-1 ring-border/70"
      :class="isOwnCover ? '' : 'aspect-[21/9]'"
      @error="onCoverError"
    >

    <div v-if="article.ai_brief" class="article-callout article-callout--ai mt-7">
      <p class="m-0 text-xs font-semibold tracking-wide text-primary">AI 导读</p>
      <p class="m-0 mt-1.5 text-sm leading-relaxed text-foreground/85">{{ article.ai_brief }}</p>
    </div>

    <HighlightedContent :html="article.rendered_html" />
  </article>
</template>
