<script setup lang="ts">
/** 图库列表页：全部已发布图库。 */
import type { PublicGalleryPage } from '~/composables/usePublicApi'

const route = useRoute()
const site = await useSite()
const siteUrl = useSiteUrl()

const page = computed(() => Math.max(1, Number(route.query.page) || 1))
const failedCovers = ref(new Set<string>())
function onCoverError(url: string) {
  failedCovers.value = new Set([...failedCovers.value, url])
}

const { data, status } = await usePublicApi<PublicGalleryPage>('gallery-list', '/galleries', {
  query: { page },
  watch: [page],
})

// 分页页标题带上页码，保证各页 Title 唯一
useSeoMeta({
  title: () => (page.value > 1 ? `图库 - 第 ${page.value} 页` : '图库'),
  description: '摄影与图片集',
  ogTitle: '图库',
  ogType: 'website',
  ogImage: () => toAbsoluteUrl(site.value.default_cover_url, siteUrl.value),
})
useCanonical(computed(() => (page.value > 1 ? `/galleries?page=${page.value}` : '/galleries')))
</script>

<template>
  <PageHero title="图库" label="光影记录" />

  <div v-if="status === 'pending' && !data" class="mt-10 grid gap-6 sm:grid-cols-2 lg:grid-cols-3" role="status" aria-label="正在加载图库">
    <div
      v-for="i in 6"
      :key="i"
      class="overflow-hidden rounded-xl border border-border/80 bg-card"
      aria-hidden="true"
    >
      <div class="aspect-[3/2] w-full animate-pulse bg-muted" />
      <div class="space-y-2 p-4">
        <div class="h-5 w-2/3 animate-pulse rounded bg-muted" />
        <div class="h-3.5 w-full animate-pulse rounded bg-muted/80" />
        <div class="h-3.5 w-4/5 animate-pulse rounded bg-muted/70" />
      </div>
    </div>
    <span class="sr-only">正在加载图库…</span>
  </div>
  <AppEmptyState v-else-if="!data || data.items.length === 0" icon="image" message="暂无图库" />

  <template v-else>
    <div
      class="mt-10 grid gap-6 transition-opacity duration-150 sm:grid-cols-2 lg:grid-cols-3"
      :class="status === 'pending' ? 'pointer-events-none opacity-60' : ''"
      :aria-busy="status === 'pending'"
    >
      <NuxtLink
        v-for="gallery in data.items"
        :key="gallery.slug"
        :to="`/galleries/${gallery.slug}`"
        class="group overflow-hidden rounded-xl border border-border/80 bg-card no-underline shadow-xs transition-[border-color,box-shadow,transform] duration-200 hover:-translate-y-0.5 hover:border-primary/50 hover:shadow-md motion-reduce:transition-none motion-reduce:transform-none"
      >
        <div class="overflow-hidden">
          <SmoothImage
            v-if="gallery.cover_url && !failedCovers.has(gallery.cover_url)"
            :src="thumbUrl(gallery.cover_url, 768)"
            :srcset="thumbSrcset(gallery.cover_url, [480, 768, 1200])"
            sizes="(max-width: 639px) 100vw, (max-width: 1023px) 50vw, 330px"
            :alt="gallery.title"
            loading="lazy"
            wrapper-class="aspect-[3/2] w-full"
            img-class="h-full w-full object-cover group-hover:scale-[1.04] motion-reduce:transition-none motion-reduce:transform-none"
            @error="onCoverError(gallery.cover_url!)"
          />
          <!-- 未设置封面时用渐变底 + 标题首字占位，保持网格高度一致 -->
          <div
            v-else
            class="grid aspect-[3/2] w-full place-items-center bg-gradient-to-br from-neutral-700 via-neutral-800 to-neutral-900 text-3xl font-semibold text-white/70"
            aria-hidden="true"
          >{{ gallery.title.charAt(0) }}</div>
        </div>
        <div class="p-4">
          <h2 class="m-0 truncate text-base font-semibold text-title transition-colors group-hover:text-primary">{{ gallery.title }}</h2>
          <p v-if="gallery.description" class="mt-1.5 mb-0 line-clamp-2 text-sm leading-relaxed text-muted-foreground">
            {{ gallery.description }}
          </p>
        </div>
      </NuxtLink>
    </div>
    <AppPagination :page="data.page" :page-size="data.page_size" :total="data.total" />
  </template>
</template>
