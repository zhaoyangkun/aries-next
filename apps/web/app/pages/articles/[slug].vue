<script setup lang="ts">
import type { PublicArticleDetail } from '~/composables/usePublicApi'
import { buildArticleCoverCandidates } from '~/utils/cover'
import { buildBreadcrumbJsonLd, normalizeSiteOrigin, serializeJsonLd } from '~/utils/seo'

// 后端并行实现中的新契约字段：AI 导读（未生成时为 null）。
// @aries/api-client 重新生成后此交叉类型应并入 PublicArticleDetail
type ArticleDetailWithAi = PublicArticleDetail & { ai_brief?: string | null }

// GET /articles/{slug}/related?limit=6 的条目
interface RelatedArticleItem {
  slug: string
  title: string
  cover_url: string | null
  published_at: string | null
}

const route = useRoute()
const site = await useSite()
const siteUrl = useSiteUrl()

const slug = computed(() => String(route.params.slug))

const articleRequest = usePublicApi<ArticleDetailWithAi>(
  'article-detail',
  () => `/articles/${slug.value}`,
  {
    watch: [slug],
    // 密码文章解锁后浏览器持有 HttpOnly Cookie，SSR 需透传才能拿到正文
    forwardCookies: true,
    ignoreError: true,
  },
)

// 相关阅读：仅在站点已开启 AI 检索且配置 Embedding 时请求，避免默认关闭时每次进详情页触发 404 控制台报错；
// ignoreError 兜底运行期开关变更或上游瞬时故障，不让整页落入 404
const relatedEnabled = computed(() => Boolean(site.value.related_articles_enabled))
const relatedRequest = usePublicApi<RelatedArticleItem[]>(
  'article-related',
  () => `/articles/${slug.value}/related`,
  {
    query: { limit: 6 },
    watch: [slug, relatedEnabled],
    enabled: relatedEnabled,
    ignoreError: true,
  },
)
const [
  { data: article, status, error: articleError },
  { data: related },
] = await Promise.all([articleRequest, relatedRequest])
if (articleError.value) {
  let redirected = false
  if (articleError.value.statusCode === 404) {
    const { data: redirect } = await usePublicApi<{ target_path: string }>(
      'article-redirect',
      () => `/article-redirects/${slug.value}`,
      { watch: [slug], ignoreError: true },
    )
    if (redirect.value?.target_path) {
      redirected = true
      await navigateTo(redirect.value.target_path, { redirectCode: 301, replace: true })
    }
  }
  if (!redirected) {
    throw createError({
      statusCode: articleError.value.statusCode ?? 500,
      message: articleError.value.message,
      fatal: true,
    })
  }
}
const relatedArticles = computed(() => related.value ?? [])

const locked = computed(
  () => !!article.value && article.value.password_protected && !article.value.rendered_html,
)

const { recordProgress } = useReaderLibrary()
const { contentClass: readingContentClass, widthClass: readingWidthClass, load: loadReadingPrefs } = useReadingPrefs()
onMounted(loadReadingPrefs)

const mdCopyState = ref<'idle' | 'copying' | 'copied' | 'error'>('idle')
const shareOpen = ref(false)
const shareCopyState = ref<'idle' | 'copied' | 'error'>('idle')

async function copyArticleMarkdown() {
  if (!article.value || mdCopyState.value === 'copying') return
  mdCopyState.value = 'copying'
  try {
    const md = await $fetch<string>(`/articles/${encodeURIComponent(article.value.slug)}/markdown`, {
      baseURL: '/api/public',
      responseType: 'text',
    })
    await navigator.clipboard.writeText(md)
    mdCopyState.value = 'copied'
  }
  catch {
    mdCopyState.value = 'error'
  }
  setTimeout(() => {
    mdCopyState.value = 'idle'
  }, 1800)
}

async function copyShareLink() {
  const target = normalizeSiteOrigin(siteUrl.value) ? permalink.value : window.location.href
  try {
    await navigator.clipboard.writeText(target)
    shareCopyState.value = 'copied'
  }
  catch {
    shareCopyState.value = 'error'
  }
  setTimeout(() => {
    shareCopyState.value = 'idle'
  }, 1800)
}
onMounted(() => {
  let scheduled = false
  const onScroll = () => {
    if (scheduled || !article.value || locked.value) return
    scheduled = true
    requestAnimationFrame(() => {
      scheduled = false
      const total = document.documentElement.scrollHeight - window.innerHeight
      const progress = total > 0 ? (window.scrollY / total) * 100 : 100
      const current = article.value
      if (current) recordProgress({
        article_id: current.id, slug: current.slug, title: current.title,
        cover_url: current.cover_url ?? null, published_at: current.published_at ?? null,
      }, progress)
    })
  }
  onScroll()
  window.addEventListener('scroll', onScroll, { passive: true })
  onBeforeUnmount(() => window.removeEventListener('scroll', onScroll))
})

// 阅读时长/字数：由后端渲染好的正文 HTML 统计（公开 API 不含 markdown_source），
// SSR 与客户端输入一致，无 hydration 差异
const reading = computed(() => readingTimeFromHtml(article.value?.rendered_html))

// 浏览量上报：每会话每篇只上报一次，服务端另有 30 分钟滑动窗口去重
watch(
  () => article.value?.slug,
  (currentSlug) => {
    if (!currentSlug || !import.meta.client) return
    const marker = `aries_viewed_${currentSlug}`
    if (sessionStorage.getItem(marker)) return
    sessionStorage.setItem(marker, '1')
    postPublicApi(`/articles/${currentSlug}/views`).catch(() => {
      // 浏览量上报失败不影响阅读，清除标记允许下次重试
      sessionStorage.removeItem(marker)
    })
  },
  { immediate: true },
)

const hasCustomCover = computed(() => Boolean(article.value?.cover_url))

const dynamicOgImage = computed(() => {
  const a = article.value
  if (!a) return ''
  const version = a.updated_at ? encodeURIComponent(a.updated_at.slice(0, 19)) : ''
  const path = `/og/${encodeURIComponent(slug.value)}.png${version ? `?v=${version}` : ''}`
  return siteUrl.value ? `${siteUrl.value.replace(/\/+$/, '')}${path}` : path
})

const coverImage = computed(() =>
  hasCustomCover.value
    ? toAbsoluteUrl(article.value?.cover_url, siteUrl.value)
    : (dynamicOgImage.value || toAbsoluteUrl(site.value.default_cover_url, siteUrl.value)),
)

const permalink = computed(() =>
  siteUrl.value
    ? `${siteUrl.value.replace(/\/+$/, '')}/articles/${slug.value}`
    : `/articles/${slug.value}`,
)

const authorName = computed(() =>
  article.value?.author?.display_name || site.value.site_name,
)

// 若最后更新时间晚于发布时间超过 24 小时，显著展示「更新于」并用于过时检测
const showUpdatedAt = computed(() => {
  const a = article.value
  if (!a?.published_at || !a.updated_at) return false
  return new Date(a.updated_at).getTime() - new Date(a.published_at).getTime() > 24 * 60 * 60 * 1000
})

// 冻结 SSR 与首帧 Hydration 的参考日，避免跨午夜渲染时触发 Hydration 文本差异
const hydratedDay = useState<number>('article-current-day', () => Math.floor(Date.now() / (24 * 60 * 60 * 1000)))

const outdatedDays = computed(() => {
  const a = article.value
  const threshold = site.value.outdated_notice_days ?? 0
  if (!a || threshold <= 0) return 0
  const baseTime = new Date(a.updated_at || a.published_at || '').getTime()
  if (!Number.isFinite(baseTime)) return 0
  const days = hydratedDay.value - Math.floor(baseTime / (24 * 60 * 60 * 1000))
  return days >= threshold ? days : 0
})

const hasCoverDims = computed(() =>
  !!article.value?.cover_width && !!article.value?.cover_height,
)

// 详情封面与相关阅读缩略图统一按「文章封面 -> 站点默认封面 -> 内置默认图」逐级兜底；
// 相关阅读按已失败的 URL 去重跳过，同一失效地址只触发一次回退
const {
  coverUrl: displayCoverUrl,
  isOwnCover,
  isBuiltinDefault,
  onCoverError,
} = useArticleCover(() => article.value?.cover_url)
const coverLightboxOpen = ref(false)
const coverLightboxIndex = ref(0)
const coverLightboxImages = computed(() =>
  displayCoverUrl.value && !isBuiltinDefault.value
    ? [{ url: displayCoverUrl.value, alt: article.value?.title ?? '' }]
    : [],
)
function openCoverLightbox() {
  if (coverLightboxImages.value.length === 0) return
  coverLightboxIndex.value = 0
  coverLightboxOpen.value = true
}
const failedRelatedCovers = ref(new Set<string>())
function onRelatedCoverError(url: string) {
  if (!url) return
  failedRelatedCovers.value = new Set([...failedRelatedCovers.value, url])
}
function resolveRelatedCover(rawCover: string | null | undefined): string {
  const candidates = buildArticleCoverCandidates(rawCover, site.value.default_cover_url)
  return candidates.find((url) => !failedRelatedCovers.value.has(url)) ?? ''
}

useSeoMeta({
  title: () => article.value?.seo_title || article.value?.title || '',
  description: () => article.value?.seo_description || article.value?.summary || site.value.site_description,
  // 密码保护与作者显式 noindex 都优先于常规索引设置。
  robots: () => (article.value?.password_protected || article.value?.noindex ? 'noindex, nofollow' : undefined),
  ogTitle: () => article.value?.seo_title || article.value?.title,
  ogDescription: () => article.value?.seo_description || article.value?.summary,
  ogType: 'article',
  ogUrl: () => (normalizeSiteOrigin(siteUrl.value) ? permalink.value : undefined),
  ogImage: coverImage,
  ogImageWidth: () => (hasCustomCover.value ? undefined : 1200),
  ogImageHeight: () => (hasCustomCover.value ? undefined : 630),
  articlePublishedTime: () => article.value?.published_at ?? undefined,
  articleModifiedTime: () => article.value?.updated_at ?? undefined,
  articleAuthor: () => (article.value ? [authorName.value] : undefined),
  articleSection: () => article.value?.category?.name,
  articleTag: () => article.value?.tags.map((t) => t.name),
  twitterCard: 'summary_large_image',
  twitterTitle: () => article.value?.seo_title || article.value?.title,
  twitterDescription: () => article.value?.seo_description || article.value?.summary || site.value.site_description,
  twitterImage: coverImage,
})
useCanonical(computed(() => article.value?.canonical_url || `/articles/${slug.value}`))

// BlogPosting 与面包屑结构化数据；统一用 serializeJsonLd 转义 '<' 防止截断 script 标签
useHead(
  computed(() => {
    const a = article.value
    if (!a || a.password_protected) return {}
    const origin = normalizeSiteOrigin(siteUrl.value)
    const jsonLd = {
      '@context': 'https://schema.org',
      '@type': 'BlogPosting',
      headline: a.title,
      description: a.seo_description || a.summary,
      inLanguage: 'zh-CN',
      articleSection: a.category?.name,
      wordCount: reading.value.count > 0 ? reading.value.count : undefined,
      image: coverImage.value ? [coverImage.value] : undefined,
      datePublished: a.published_at ?? undefined,
      dateModified: a.updated_at,
      keywords: a.seo_keywords.join(', '),
      // 优先使用文章真实作者 Person 实体（仅公开展示名与头像）；缺省回退站点 Organization
      author: a.author
        ? {
            '@type': 'Person',
            name: a.author.display_name,
            image: toAbsoluteUrl(a.author.avatar_url, siteUrl.value) || undefined,
            url: origin ? `${origin}/` : undefined,
          }
        : {
            '@type': 'Organization',
            name: site.value.site_name,
            url: origin ? `${origin}/` : undefined,
          },
      publisher: {
        '@type': 'Organization',
        name: site.value.site_name,
        logo: toAbsoluteUrl(site.value.logo_url, siteUrl.value)
          ? {
              '@type': 'ImageObject',
              url: toAbsoluteUrl(site.value.logo_url, siteUrl.value),
            }
          : undefined,
      },
      mainEntityOfPage: origin
        ? { '@type': 'WebPage', '@id': `${origin}/articles/${a.slug}` }
        : undefined,
    }
    const breadcrumbLd = buildBreadcrumbJsonLd(siteUrl.value, [
      { name: '首页', path: '/' },
      ...(a.category ? [{ name: a.category.name, path: `/categories/${a.category.slug}` }] : []),
      { name: a.title, path: `/articles/${a.slug}` },
    ])
    return {
      meta:
        a.seo_keywords.length > 0
          ? [{ name: 'keywords', content: a.seo_keywords.join(', ') }]
          : [],
      script: [
        {
          type: 'application/ld+json' as const,
          innerHTML: serializeJsonLd(jsonLd),
        },
        ...(breadcrumbLd
          ? [
              {
                type: 'application/ld+json' as const,
                innerHTML: serializeJsonLd(breadcrumbLd),
              },
            ]
          : []),
      ],
    }
  }),
)
</script>

<template>
  <ArticleDetailSkeleton v-if="status === 'pending'" />

  <template v-else-if="article">
    <PasswordChallenge v-if="locked" :slug="article.slug" />

    <div v-else class="xl:flex xl:items-start xl:gap-12">
      <article class="mx-auto min-w-0 flex-1 transition-[max-width] duration-200 xl:mx-0" :class="readingWidthClass">
        <header>
          <!-- 轻面包屑与置顶/分类胶囊：圆角统一为 full，与列表页保持一致 -->
          <div class="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
            <NuxtLink to="/" class="no-underline transition-colors hover:text-primary">首页</NuxtLink>
            <template v-if="article.category">
              <span aria-hidden="true" class="text-muted-foreground/45">/</span>
              <NuxtLink
                :to="`/categories/${article.category.slug}`"
                class="post-category"
              >{{ article.category.name }}</NuxtLink>
            </template>
            <span v-if="article.is_pinned" class="badge-pinned">置顶</span>
          </div>
          <h1 class="mt-3 text-3xl font-semibold leading-tight tracking-tight sm:text-4xl lg:text-[2.625rem]">
            {{ article.title }}
          </h1>
          <div class="mt-4 flex flex-wrap items-center gap-x-4 gap-y-2 text-xs text-muted-foreground tabular-nums">
            <time
              v-if="article.published_at"
              :datetime="article.published_at"
              class="inline-flex items-center gap-1.5"
            >
              <svg xmlns="http://www.w3.org/2000/svg" width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M8 2v4" />
                <path d="M16 2v4" />
                <rect width="18" height="18" x="3" y="4" rx="2" />
                <path d="M3 10h18" />
              </svg>
              发布于 {{ formatDate(article.published_at) }}
            </time>
            <time
              v-if="showUpdatedAt"
              :datetime="article.updated_at"
              class="inline-flex items-center gap-1.5"
            >
              更新于 {{ formatDate(article.updated_at) }}
            </time>
            <span class="inline-flex items-center gap-1.5">
              <svg xmlns="http://www.w3.org/2000/svg" width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M2.062 12.348a1 1 0 0 1 0-.696 10.75 10.75 0 0 1 19.876 0 1 1 0 0 1 0 .696 10.75 10.75 0 0 1-19.876 0" />
                <circle cx="12" cy="12" r="3" />
              </svg>
              {{ article.visit_count }} 次阅读
            </span>
            <span class="inline-flex items-center gap-1.5">
              <svg xmlns="http://www.w3.org/2000/svg" width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <circle cx="12" cy="12" r="10" />
                <polyline points="12 6 12 12 16 14" />
              </svg>
              约 {{ reading.minutes }} 分钟 · {{ reading.count }} 字
            </span>
            <span v-if="article.comment_count > 0" class="inline-flex items-center gap-1.5">
              <svg xmlns="http://www.w3.org/2000/svg" width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z" />
              </svg>
              {{ article.comment_count }} 条评论
            </span>
          </div>
          <div class="mt-4 flex flex-wrap items-center gap-2">
            <ArticleFavoriteButton :article="article" />
            <ReadingPrefsButton />
            <button
              v-if="!article.password_protected"
              type="button"
              class="inline-flex min-h-9 cursor-pointer items-center gap-1.5 rounded-full border px-3 text-sm transition-colors hover:bg-accent hover:text-foreground disabled:opacity-60"
              :class="mdCopyState === 'copied' ? 'border-primary/40 text-primary' : 'text-muted-foreground'"
              :disabled="mdCopyState === 'copying'"
              @click="copyArticleMarkdown"
            >
              <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" class="size-4" aria-hidden="true">
                <rect width="14" height="14" x="8" y="8" rx="2" ry="2" />
                <path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2" />
              </svg>
              {{ mdCopyState === 'copied' ? '已复制 Markdown' : mdCopyState === 'error' ? '复制失败' : mdCopyState === 'copying' ? '复制中…' : '复制 Markdown' }}
            </button>
            <button
              v-if="!article.password_protected"
              type="button"
              class="inline-flex min-h-9 cursor-pointer items-center gap-1.5 rounded-full border px-3 text-sm text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
              @click="shareOpen = true"
            >
              <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" class="size-4" aria-hidden="true">
                <circle cx="18" cy="5" r="3" />
                <circle cx="6" cy="12" r="3" />
                <circle cx="18" cy="19" r="3" />
                <line x1="8.59" x2="15.42" y1="13.51" y2="17.49" />
                <line x1="15.41" x2="8.59" y1="6.51" y2="10.49" />
              </svg>
              分享卡片
            </button>
          </div>
          <div v-if="article.tags.length > 0" class="mt-4 flex flex-wrap gap-2">
            <NuxtLink
              v-for="tag in article.tags"
              :key="tag.id"
              :to="`/tags/${tag.slug}`"
              class="post-tag"
            >#{{ tag.name }}</NuxtLink>
          </div>
        </header>

        <!-- 详情封面：原来直出原图，改为 ?w= 缩略图 + srcset（正文栏最大 768px）；
             view-transition-name 与列表卡片封面配对，实现共享元素过渡。
             公开 API 无封面尺寸元数据，用 aspect-ratio: auto 21/9 折衷防 CLS：
             加载前按 21/9 预留高度，加载后 auto 让位给图片固有比例，
             CLS 从「0 → 全高」缩减为「21/9 → 实际比例」的小幅校正；
             此处高度始终由 aspect-ratio 决定，object-cover 不产生裁切，仅为过渡配对保留 -->
        <button
          v-if="displayCoverUrl && !isBuiltinDefault"
          type="button"
          class="group relative mt-8 block w-full cursor-zoom-in overflow-hidden rounded-2xl border-0 bg-muted p-0 shadow-xs ring-1 ring-border/70 transition-shadow hover:shadow-md"
          :aria-label="`预览封面图：${article.title}`"
          @click="openCoverLightbox"
        >
          <img
            :src="thumbUrl(displayCoverUrl, 768)"
            :srcset="thumbSrcset(displayCoverUrl, [480, 768, 1200])"
            sizes="(max-width: 800px) calc(100vw - 2rem), 768px"
            :alt="article.title"
            :width="isOwnCover ? (article.cover_width ?? undefined) : undefined"
            :height="isOwnCover ? (article.cover_height ?? undefined) : undefined"
            :style="{ viewTransitionName: `cover-${article.id}` }"
            fetchpriority="high"
            decoding="async"
            class="block w-full object-cover"
            :class="isOwnCover ? (hasCoverDims ? 'h-auto' : 'aspect-[auto_21/9]') : 'aspect-[21/9]'"
            @error="onCoverError"
          >
          <span
            class="pointer-events-none absolute right-3 bottom-3 grid size-8 place-items-center rounded-full bg-black/55 text-white opacity-0 backdrop-blur-sm transition-opacity duration-200 group-hover:opacity-100"
            aria-hidden="true"
          >
            <svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
              <circle cx="11" cy="11" r="8" />
              <path d="m21 21-4.3-4.3" />
              <path d="M11 8v6" />
              <path d="M8 11h6" />
            </svg>
          </span>
        </button>
        <img
          v-else-if="displayCoverUrl"
          :src="thumbUrl(displayCoverUrl, 768)"
          :srcset="thumbSrcset(displayCoverUrl, [480, 768, 1200])"
          sizes="(max-width: 800px) calc(100vw - 2rem), 768px"
          :alt="article.title"
          :width="1200"
          :height="800"
          :style="{ viewTransitionName: `cover-${article.id}` }"
          fetchpriority="high"
          decoding="async"
          class="mt-8 aspect-[21/9] w-full rounded-2xl object-cover shadow-xs ring-1 ring-border/70"
          @error="onCoverError"
        >

        <!-- 顶部提示块统一收纳：克制的编辑风 Callout 体系，避免高饱和横幅连续堆叠 -->
        <div
          v-if="outdatedDays > 0 || article.ai_brief || (article.series && article.series.length > 0)"
          class="mt-7 space-y-3"
        >
          <!-- 过时提醒：距最后更新超过站点设定阈值时展示克制提示 -->
          <div
            v-if="outdatedDays > 0"
            class="article-callout article-callout--warning flex items-start gap-2.5 text-xs leading-relaxed"
            role="note"
          >
            <svg xmlns="http://www.w3.org/2000/svg" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" class="mt-0.5 shrink-0 text-amber-600 dark:text-amber-400" aria-hidden="true">
              <path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3" />
              <path d="M12 9v4" />
              <path d="M12 17h.01" />
            </svg>
            <span class="text-foreground/85">本文最后更新于 <strong class="font-semibold text-title tabular-nums">{{ outdatedDays }}</strong> 天前，文中的部分内容、代码或链接可能已过时，请注意甄别。</span>
          </div>

          <!-- AI 导读：统一低饱和底色与左侧细条 -->
          <div
            v-if="article.ai_brief"
            class="article-callout article-callout--ai"
          >
            <p class="m-0 flex items-center gap-1.5 text-xs font-semibold tracking-wide text-primary">
              <svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M9.937 15.5A2 2 0 0 0 8.5 14.063l-6.135-1.582a.5.5 0 0 1 0-.962L8.5 9.936A2 2 0 0 0 9.937 8.5l1.582-6.135a.5.5 0 0 1 .963 0L14.063 8.5A2 2 0 0 0 15.5 9.937l6.135 1.581a.5.5 0 0 1 0 .964L15.5 14.063a2 2 0 0 0-1.437 1.437l-1.582 6.135a.5.5 0 0 1-.963 0z" />
                <path d="M20 3v4" />
                <path d="M22 5h-4" />
              </svg>
              <span>AI 导读</span>
            </p>
            <p class="m-0 mt-1.5 text-sm leading-relaxed text-foreground/85">{{ article.ai_brief }}</p>
          </div>

          <!-- 专栏导航卡：与 AI 导读共用中性低饱和卡片语言 -->
          <section
            v-if="article.series && article.series.length > 0"
            class="space-y-3"
            aria-label="所属专栏"
          >
            <div
              v-for="s in article.series"
              :key="s.slug"
              class="article-callout article-callout--series"
            >
              <div class="flex flex-wrap items-center justify-between gap-2 text-xs">
                <NuxtLink :to="`/series/${s.slug}`" class="font-semibold text-title no-underline transition-colors hover:text-primary">
                  专栏：{{ s.title }}
                </NuxtLink>
                <span class="rounded-full bg-muted px-2 py-0.5 text-[11px] text-muted-foreground tabular-nums">第 {{ s.current_index + 1 }} / {{ s.total }} 篇</span>
              </div>
              <ol class="mt-2.5 mb-0 list-none space-y-0.5 p-0 text-xs">
                <li v-for="(entry, idx) in s.articles" :key="entry.slug">
                  <NuxtLink
                    :to="`/articles/${entry.slug}`"
                    class="flex items-center gap-2 rounded-md px-2 py-1 no-underline transition-colors hover:bg-muted/70"
                    :class="entry.slug === article.slug ? 'bg-muted/80 font-semibold text-primary' : 'text-muted-foreground hover:text-foreground'"
                  >
                    <span class="w-4 text-muted-foreground/75 tabular-nums">{{ idx + 1 }}.</span>
                    <span class="truncate">{{ entry.title }}</span>
                  </NuxtLink>
                </li>
              </ol>
            </div>
          </section>
        </div>

        <!-- 后端已完成 comrak 渲染与 ammonia 消毒，可直接输出 -->
        <HighlightedContent id="article-content" :class="readingContentClass" :html="article.rendered_html ?? ''" />

        <!-- 文章轻量级表情回应 -->
        <ArticleReactions :slug="article.slug" />

        <!-- 版权声明与一键复制引用链接 -->
        <ArticleCopyrightCard
          :title="article.title"
          :author-name="authorName"
          :permalink="permalink"
          :published-at="article.published_at"
          :updated-at="showUpdatedAt ? article.updated_at : null"
          :license-text="site.license_text"
          :license-url="site.license_url"
        />

        <!-- 相关阅读：未开启或 Embedding 未配置时后端 404、无相近文章时为空数组，两者都不渲染 -->
        <section v-if="relatedArticles.length > 0" class="mt-14 border-t pt-10" aria-label="相关阅读">
          <h2 class="m-0 flex items-center gap-2.5 text-lg font-semibold">
            <span class="inline-block h-4 w-1 rounded-full bg-primary" aria-hidden="true" />
            相关阅读
          </h2>
          <div class="mt-5 grid gap-3.5 sm:grid-cols-2">
            <NuxtLink
              v-for="item in relatedArticles"
              :key="item.slug"
              :to="`/articles/${item.slug}`"
              class="group flex min-w-0 items-center gap-3.5 rounded-xl border border-border/80 bg-card/60 p-3 no-underline transition-[border-color,background-color,box-shadow] duration-200 hover:border-primary/40 hover:bg-card hover:shadow-xs"
            >
              <div
                v-if="resolveRelatedCover(item.cover_url)"
                class="h-14 w-20 shrink-0 overflow-hidden rounded-lg ring-1 ring-border/60"
              >
                <SmoothImage
                  :src="thumbUrl(resolveRelatedCover(item.cover_url), 160)"
                  :srcset="thumbSrcset(resolveRelatedCover(item.cover_url), [160, 320])"
                  sizes="80px"
                  :alt="item.title"
                  loading="lazy"
                  wrapper-class="h-full w-full"
                  img-class="h-full w-full object-cover group-hover:scale-105 motion-reduce:transition-none motion-reduce:transform-none"
                  @error="onRelatedCoverError(resolveRelatedCover(item.cover_url))"
                />
              </div>
              <div class="min-w-0 flex-1">
                <span class="line-clamp-2 text-sm font-medium leading-snug text-title transition-colors group-hover:text-primary">{{ item.title }}</span>
                <time v-if="item.published_at" class="mt-1 block text-xs text-muted-foreground tabular-nums">
                  {{ formatDate(item.published_at) }}
                </time>
              </div>
            </NuxtLink>
          </div>
        </section>

        <nav
          v-if="article.previous || article.next"
          class="mt-12 grid gap-4 border-t pt-10 sm:grid-cols-2"
          aria-label="上一篇 / 下一篇"
        >
          <NuxtLink
            v-if="article.previous"
            :to="`/articles/${article.previous.slug}`"
            class="group flex min-w-0 flex-col justify-between rounded-xl border border-border/80 bg-card/60 p-5 no-underline transition-[border-color,background-color,box-shadow] duration-200 hover:border-primary/40 hover:bg-card hover:shadow-xs"
            rel="prev"
          >
            <span class="inline-flex items-center gap-1.5 text-xs tracking-wide text-muted-foreground">
              <span class="inline-block transition-transform duration-200 group-hover:-translate-x-0.5 motion-reduce:transform-none">←</span>
              上一篇
            </span>
            <span class="mt-2 line-clamp-2 text-base font-semibold leading-snug text-title transition-colors group-hover:text-primary">
              {{ article.previous.title }}
            </span>
          </NuxtLink>
          <NuxtLink
            v-if="article.next"
            :to="`/articles/${article.next.slug}`"
            class="group flex min-w-0 flex-col justify-between rounded-xl border border-border/80 bg-card/60 p-5 no-underline transition-[border-color,background-color,box-shadow] duration-200 hover:border-primary/40 hover:bg-card hover:shadow-xs sm:col-start-2 sm:items-end sm:text-right"
            rel="next"
          >
            <span class="inline-flex items-center gap-1.5 text-xs tracking-wide text-muted-foreground">
              下一篇
              <span class="inline-block transition-transform duration-200 group-hover:translate-x-0.5 motion-reduce:transform-none">→</span>
            </span>
            <span class="mt-2 line-clamp-2 text-base font-semibold leading-snug text-title transition-colors group-hover:text-primary">
              {{ article.next.title }}
            </span>
          </NuxtLink>
        </nav>

        <!-- 密码文章在上方 locked 分支拦截，走到这里说明允许展示评论 -->
        <section class="mt-14 border-t pt-8" aria-label="评论">
          <CommentSection
            v-if="article.allow_comments"
            target-type="article"
            :target-slug="article.slug"
            :list-path="`/articles/${article.slug}/comments`"
          />
          <p v-else class="m-0 text-sm text-muted-foreground">评论已关闭</p>
        </section>
      </article>

      <aside class="mt-10 hidden w-56 shrink-0 xl:sticky xl:top-24 xl:mt-0 xl:block">
        <ArticleToc />
      </aside>

      <!-- 移动端目录抽屉：由浮动工具栏在 xl 以下视口唤出 -->
      <TocDrawer />

      <!-- 分享卡片预览弹窗：复用现有 /og/[slug].png 动态图 -->
      <Teleport to="body">
        <Transition name="share-modal">
          <div
            v-if="shareOpen && article"
            class="fixed inset-0 z-50 grid place-items-center bg-black/55 p-4 backdrop-blur-xs"
            role="dialog"
            aria-modal="true"
            aria-label="文章分享卡片"
            @click.self="shareOpen = false"
          >
            <div class="w-full max-w-lg overflow-hidden rounded-2xl border border-border bg-card shadow-2xl">
              <div class="flex items-center justify-between border-b border-border/80 px-4 py-3">
                <h2 class="m-0 text-sm font-semibold text-title">分享卡片</h2>
                <button
                  type="button"
                  class="grid size-7 cursor-pointer place-items-center rounded-full text-muted-foreground hover:bg-muted hover:text-foreground"
                  aria-label="关闭分享卡片"
                  @click="shareOpen = false"
                >
                  <svg xmlns="http://www.w3.org/2000/svg" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                    <path d="M18 6 6 18" />
                    <path d="m6 6 12 12" />
                  </svg>
                </button>
              </div>
              <div class="p-4">
                <img
                  :src="`/og/${encodeURIComponent(article.slug)}.png`"
                  :alt="`${article.title} 分享卡片`"
                  class="aspect-[1200/630] w-full rounded-xl border border-border/70 bg-muted object-cover"
                >
                <div class="mt-4 flex flex-wrap justify-end gap-2">
                  <button
                    type="button"
                    class="inline-flex min-h-9 cursor-pointer items-center rounded-full border border-border px-4 text-sm text-foreground transition-colors hover:bg-accent"
                    @click="copyShareLink"
                  >
                    {{ shareCopyState === 'copied' ? '已复制链接' : shareCopyState === 'error' ? '复制失败' : '复制文章链接' }}
                  </button>
                  <a
                    :href="`/og/${encodeURIComponent(article.slug)}.png`"
                    :download="`${article.slug}-share.png`"
                    class="inline-flex min-h-9 items-center rounded-full bg-primary px-4 text-sm font-medium text-primary-foreground no-underline transition-opacity hover:opacity-90"
                  >
                    下载卡片图片
                  </a>
                </div>
              </div>
            </div>
          </div>
        </Transition>
      </Teleport>

      <AppImageLightbox
        v-if="coverLightboxImages.length > 0"
        v-model:open="coverLightboxOpen"
        v-model:index="coverLightboxIndex"
        :images="coverLightboxImages"
      />
    </div>
  </template>
</template>
