<script setup lang="ts">
import type { PublicLink } from '~/composables/usePublicApi'

const { data: links, status } = await usePublicApi<PublicLink[]>('link-list', '/links')
const failedIcons = ref(new Set<string>())
function onIconError(url: string) {
  failedIcons.value = new Set([...failedIcons.value, url])
}

// 按分类分组展示：保持接口返回顺序（sort_order 已排好），未分类固定排最后
const groups = computed(() => {
  const UNCATEGORIZED = '未分类'
  const map = new Map<string, PublicLink[]>()
  for (const link of links.value ?? []) {
    const name = link.category_name || UNCATEGORIZED
    const list = map.get(name) ?? []
    list.push(link)
    map.set(name, list)
  }
  const entries = Array.from(map.entries())
  entries.sort(([a], [b]) => (a === UNCATEGORIZED ? 1 : b === UNCATEGORIZED ? -1 : 0))
  return entries.map(([name, items]) => ({ name, items }))
})

usePageSeo({
  title: '友情链接',
  description: '友情链接与常去的站点',
})
useCanonical('/links')
</script>

<template>
  <PageHero title="友情链接" label="邻居们" />

  <div v-if="status === 'pending'" class="mt-10 grid gap-4 sm:grid-cols-2 lg:grid-cols-3" role="status" aria-label="正在加载友情链接">
    <div v-for="i in 6" :key="i" class="h-20 animate-pulse rounded-xl bg-muted" aria-hidden="true" />
  </div>
  <AppEmptyState v-else-if="groups.length === 0" icon="link" message="暂无友情链接" />

  <div v-else class="mt-10 space-y-12">
    <section v-for="group in groups" :key="group.name" :aria-label="group.name">
      <h2 class="m-0 flex items-center gap-2.5 text-xl font-semibold">
        <span class="inline-block h-5 w-1 rounded-full bg-primary" aria-hidden="true" />
        {{ group.name }}
      </h2>
      <div class="mt-5 grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
        <a
          v-for="link in group.items"
          :key="link.url"
          :href="link.url"
          target="_blank"
          rel="noopener noreferrer"
          class="group flex items-center gap-3.5 rounded-xl border border-border/80 bg-card p-4 no-underline shadow-xs transition-all duration-200 hover:-translate-y-0.5 hover:border-primary/50 hover:shadow-md motion-reduce:transition-none motion-reduce:transform-none"
        >
          <img
            v-if="link.icon_url && !failedIcons.has(link.icon_url)"
            :src="link.icon_url"
            :alt="`${link.title} 图标`"
            width="48"
            height="48"
            loading="lazy"
            class="size-12 shrink-0 rounded-full object-cover ring-1 ring-border/70"
            @error="onIconError(link.icon_url!)"
          >
          <!-- 无图标或图标加载失败时用首字符占位，保持卡片高度一致 -->
          <span
            v-else
            class="grid size-12 shrink-0 place-items-center rounded-full bg-muted text-lg font-semibold text-muted-foreground ring-1 ring-border/70"
            aria-hidden="true"
          >{{ link.title.charAt(0) }}</span>
          <span class="min-w-0 flex-1">
            <span class="flex items-center justify-between gap-1.5">
              <span class="truncate font-medium text-title transition-colors group-hover:text-primary">{{ link.title }}</span>
              <span class="shrink-0 text-xs text-muted-foreground/50 transition-all group-hover:translate-x-0.5 group-hover:-translate-y-0.5 group-hover:text-primary motion-reduce:transform-none" aria-hidden="true">↗</span>
            </span>
            <span v-if="link.description" class="mt-1 block line-clamp-2 text-xs leading-relaxed text-muted-foreground">
              {{ link.description }}
            </span>
          </span>
        </a>
      </div>
    </section>
  </div>
</template>
