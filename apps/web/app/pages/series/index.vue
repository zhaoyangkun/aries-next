<script setup lang="ts">
/** 专栏索引页：展示全部已发布专栏卡片。 */
interface PublicSeriesSummary {
  slug: string
  title: string
  description: string
  cover_url: string | null
  article_count: number
}

const { data: list, status } = await usePublicApi<PublicSeriesSummary[]>('series-list', '/series')

const failedCovers = ref(new Set<string>())
function onCoverError(url: string) {
  failedCovers.value = new Set([...failedCovers.value, url])
}

usePageSeo({
  title: '专栏系列',
  description: '按主题系统编排的系列文章合集',
})
useCanonical('/series')
</script>

<template>
  <PageHero title="专栏系列" label="系统阅读" />

  <div v-if="status === 'pending'" class="mt-10 grid gap-5 sm:grid-cols-2" role="status" aria-label="正在加载专栏">
    <div
      v-for="i in 4"
      :key="i"
      class="overflow-hidden rounded-xl border border-border/80 bg-card"
      aria-hidden="true"
    >
      <div class="aspect-[16/7] w-full animate-pulse bg-muted" />
      <div class="space-y-2.5 p-5">
        <div class="flex items-center justify-between gap-3">
          <div class="h-5 w-1/2 animate-pulse rounded bg-muted" />
          <div class="h-5 w-12 animate-pulse rounded-full bg-muted/80" />
        </div>
        <div class="h-3.5 w-full animate-pulse rounded bg-muted/80" />
        <div class="h-3.5 w-3/4 animate-pulse rounded bg-muted/70" />
      </div>
    </div>
    <span class="sr-only">正在加载专栏…</span>
  </div>
  <AppEmptyState v-else-if="!list || list.length === 0" icon="article" message="暂无已发布专栏" />

  <div v-else class="mt-10 grid gap-5 sm:grid-cols-2">
    <NuxtLink
      v-for="item in list"
      :key="item.slug"
      :to="`/series/${item.slug}`"
      class="group flex flex-col overflow-hidden rounded-xl border border-border/80 bg-card no-underline shadow-xs transition-[border-color,box-shadow,transform] duration-200 hover:-translate-y-0.5 hover:border-primary/40 hover:shadow-md motion-reduce:transition-none motion-reduce:transform-none"
    >
      <div class="overflow-hidden">
        <SmoothImage
          v-if="item.cover_url && !failedCovers.has(item.cover_url)"
          :src="thumbUrl(item.cover_url, 640)"
          :srcset="thumbSrcset(item.cover_url, [480, 768, 1200])"
          sizes="(max-width: 639px) 100vw, 50vw"
          :alt="item.title"
          loading="lazy"
          wrapper-class="aspect-[16/7] w-full"
          img-class="h-full w-full object-cover group-hover:scale-[1.03] motion-reduce:transition-none motion-reduce:transform-none"
          @error="onCoverError(item.cover_url!)"
        />
        <div
          v-else
          class="grid aspect-[16/7] w-full place-items-center bg-gradient-to-br from-neutral-700 via-neutral-800 to-neutral-900 text-2xl font-semibold text-white/75"
          aria-hidden="true"
        >{{ item.title.charAt(0) }}</div>
      </div>
      <div class="flex flex-1 flex-col p-5">
        <div class="flex items-center justify-between gap-2">
          <h2 class="m-0 text-lg font-semibold text-title transition-colors group-hover:text-primary">{{ item.title }}</h2>
          <span class="shrink-0 rounded-full bg-muted px-2.5 py-0.5 text-xs text-muted-foreground tabular-nums">
            {{ item.article_count }} 篇
          </span>
        </div>
        <p v-if="item.description" class="m-0 mt-2 line-clamp-2 text-sm leading-relaxed text-muted-foreground">
          {{ item.description }}
        </p>
      </div>
    </NuxtLink>
  </div>
</template>
