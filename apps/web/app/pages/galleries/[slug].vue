<script setup lang="ts">
/** 图库详情页：相册条目浏览与灯箱查看。 */
import type { PublicGalleryDetail } from '~/composables/usePublicApi'
import { buildBreadcrumbJsonLd, normalizeSiteOrigin, serializeJsonLd } from '~/utils/seo'

const route = useRoute()
const siteUrl = useSiteUrl()

const slug = computed(() => String(route.params.slug))

// 灯箱状态：点击瀑布流图片原地预览（缩放/拖拽/左右切换），不再跳新窗口
const lightboxOpen = ref(false)
const lightboxIndex = ref(0)

const failedUrls = ref(new Set<string>())
function onImgError(url: string) {
  failedUrls.value = new Set([...failedUrls.value, url])
}

function openLightbox(index: number) {
  lightboxIndex.value = index
  lightboxOpen.value = true
}

// 不存在或未发布的图库由后端返回 404，经 usePublicApi 转为 error.vue
const { data: gallery, status } = await usePublicApi<PublicGalleryDetail>(
  'gallery-detail',
  () => `/galleries/${slug.value}`,
  { watch: [slug] },
)

useSeoMeta({
  title: () => gallery.value?.title,
  description: () =>
    gallery.value?.description || `图库「${gallery.value?.title ?? slug.value}」`,
  ogTitle: () => gallery.value?.title,
  ogDescription: () => gallery.value?.description,
  ogType: 'website',
  ogUrl: () => {
    const origin = normalizeSiteOrigin(siteUrl.value)
    return origin ? `${origin}/galleries/${slug.value}` : undefined
  },
  // og:image 必须绝对地址，取第一张图
  ogImage: () => toAbsoluteUrl(gallery.value?.items[0]?.url, siteUrl.value),
  twitterCard: 'summary_large_image',
  twitterTitle: () => gallery.value?.title,
  twitterDescription: () =>
    gallery.value?.description || `图库「${gallery.value?.title ?? slug.value}」`,
  twitterImage: () => toAbsoluteUrl(gallery.value?.items[0]?.url, siteUrl.value),
})
useCanonical(computed(() => `/galleries/${slug.value}`))
useHead(
  computed(() => {
    const ld = buildBreadcrumbJsonLd(siteUrl.value, [
      { name: '首页', path: '/' },
      { name: '图库', path: '/galleries' },
      { name: gallery.value?.title ?? slug.value, path: `/galleries/${slug.value}` },
    ])
    return ld ? { script: [{ type: 'application/ld+json' as const, innerHTML: serializeJsonLd(ld) }] } : {}
  }),
)
</script>

<template>
  <PageHero
    :title="gallery?.title ?? slug"
    label="图库"
    :description="gallery?.description || undefined"
    :cover-url="gallery?.items[0]?.url"
  />

  <div v-if="status === 'pending'" class="mt-10 grid gap-4 sm:grid-cols-2 lg:grid-cols-3" role="status" aria-label="正在加载图库图片">
    <div v-for="i in 6" :key="i" class="aspect-[4/3] animate-pulse rounded-xl bg-muted" aria-hidden="true" />
  </div>
  <AppEmptyState v-else-if="!gallery || gallery.items.length === 0" icon="image" message="该图库暂无图片" />

  <!-- CSS columns 瀑布流：按自然高度排列，不引布局依赖；点击开灯箱预览 -->
  <div v-else class="mt-10 columns-1 gap-4 sm:columns-2 lg:columns-3">
    <figure v-for="(item, index) in gallery.items" :key="index" class="mb-4 break-inside-avoid">
      <button
        type="button"
        class="group relative block w-full cursor-zoom-in overflow-hidden rounded-xl border-0 bg-muted p-0 shadow-xs ring-1 ring-border/70 transition-shadow hover:shadow-md"
        :aria-label="`预览图片：${item.alt || gallery.title}`"
        @click="openLightbox(index)"
      >
        <img
          v-if="!failedUrls.has(item.url)"
          :src="thumbUrl(item.url, 768)"
          :srcset="thumbSrcset(item.url, [480, 768, 1200])"
          sizes="(max-width: 639px) 100vw, (max-width: 1023px) 50vw, 330px"
          :alt="item.alt || gallery.title"
          :width="item.width ?? undefined"
          :height="item.height ?? undefined"
          loading="lazy"
          class="block w-full transition-transform duration-300 group-hover:scale-[1.03] motion-reduce:transition-none motion-reduce:transform-none"
          @error="onImgError(item.url)"
        >
        <span
          v-else
          class="grid aspect-[4/3] w-full place-items-center bg-muted text-xs text-muted-foreground"
        >图片加载失败</span>
        <span
          v-if="!failedUrls.has(item.url)"
          class="pointer-events-none absolute right-2.5 bottom-2.5 grid size-8 place-items-center rounded-full bg-black/55 text-white opacity-85 backdrop-blur-sm transition-opacity duration-200 sm:opacity-0 sm:group-hover:opacity-100"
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
      <figcaption v-if="item.location" class="mt-2 flex items-center gap-1 text-xs text-muted-foreground">
        <svg xmlns="http://www.w3.org/2000/svg" width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="shrink-0 opacity-70" aria-hidden="true">
          <path d="M20 10c0 4.993-5.539 10.193-7.399 11.799a1 1 0 0 1-1.202 0C9.539 20.193 4 14.993 4 10a8 8 0 0 1 16 0" />
          <circle cx="12" cy="10" r="3" />
        </svg>
        <span class="truncate">{{ item.location }}</span>
      </figcaption>
    </figure>
  </div>

  <AppImageLightbox
    v-if="gallery"
    v-model:open="lightboxOpen"
    v-model:index="lightboxIndex"
    :items="gallery.items"
  />
</template>
