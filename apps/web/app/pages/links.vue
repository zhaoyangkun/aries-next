<script setup lang="ts">
/** 友情链接页：支持友链分组展示、健康状态点、朋友圈 RSS 聚合与自助申请弹窗。 */
import type { PublicLink } from '~/composables/usePublicApi'

interface LinkFeedItem {
  id: number
  link_title: string
  link_url: string
  link_icon_url: string | null
  title: string
  url: string
  summary: string
  published_at: string
}

interface LinkFeedPage {
  items: LinkFeedItem[]
  total: number
  page: number
  page_size: number
}

const activeTab = ref<'links' | 'feed'>('links')
const [
  { data: links, status },
  { data: feed, status: feedStatus },
] = await Promise.all([
  usePublicApi<PublicLink[]>('link-list', '/links'),
  usePublicApi<LinkFeedPage>(
    'link-feed',
    '/links/feed',
    { query: { page: 1, page_size: 20 }, ignoreError: true },
  ),
])

const failedIcons = ref(new Set<string>())
function onIconError(url: string) {
  failedIcons.value = new Set([...failedIcons.value, url])
}

// SSR 渲染的图标可能在 Vue 挂载 @error 监听前就已加载失败，挂载后兜底检测一次
function sweepBrokenIcons() {
  const broken = new Set(failedIcons.value)
  document.querySelectorAll<HTMLImageElement>('img[data-link-icon]').forEach((img) => {
    const src = img.dataset.linkIcon
    if (src && img.complete && img.naturalWidth === 0) broken.add(src)
  })
  if (broken.size !== failedIcons.value.size) failedIcons.value = broken
}

onMounted(sweepBrokenIcons)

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

// 自助申请友链弹窗开关（表单、校验与无障碍焦点圈定见 LinkApplyDialog.vue）
const applyOpen = ref(false)

usePageSeo({
  title: '友情链接',
  description: '友情链接、常去的站点与朋友圈 RSS 动态',
})
useCanonical('/links')
</script>

<template>
  <PageHero title="友情链接" label="邻居们" />

  <div class="mt-8 flex flex-wrap items-center justify-between gap-3">
    <div class="inline-flex rounded-lg border border-border/80 bg-muted/40 p-0.5 text-xs" role="tablist" aria-label="友情链接视图">
      <button
        id="links-tab-list"
        type="button"
        role="tab"
        aria-controls="links-panel-list"
        :aria-selected="activeTab === 'links'"
        class="rounded-md px-3.5 py-1.5 font-medium transition-colors"
        :class="activeTab === 'links' ? 'bg-background text-foreground shadow-2xs' : 'text-muted-foreground hover:text-foreground'"
        @click="activeTab = 'links'"
      >友链列表</button>
      <button
        id="links-tab-feed"
        type="button"
        role="tab"
        aria-controls="links-panel-feed"
        :aria-selected="activeTab === 'feed'"
        class="rounded-md px-3.5 py-1.5 font-medium transition-colors"
        :class="activeTab === 'feed' ? 'bg-background text-foreground shadow-2xs' : 'text-muted-foreground hover:text-foreground'"
        @click="activeTab = 'feed'"
      >朋友圈动态</button>
    </div>
    <button
      type="button"
      class="inline-flex items-center gap-1.5 rounded-lg border border-primary/40 bg-primary/10 px-3.5 py-1.5 text-xs font-medium text-primary transition-colors hover:bg-primary hover:text-primary-foreground"
      @click="applyOpen = true"
    >申请友链</button>
  </div>

  <!-- 友链列表 -->
  <div v-if="activeTab === 'links'" id="links-panel-list" role="tabpanel" aria-labelledby="links-tab-list">
    <div v-if="status === 'pending'" class="mt-8 grid gap-4 sm:grid-cols-2 lg:grid-cols-3" role="status" aria-label="正在加载友情链接">
      <div v-for="i in 6" :key="i" class="h-20 animate-pulse rounded-xl bg-muted" aria-hidden="true" />
    </div>
    <AppEmptyState v-else-if="groups.length === 0" icon="link" message="暂无友情链接" />

    <div v-else class="mt-8 space-y-12">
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
            class="group relative flex items-center gap-3.5 rounded-xl border border-border/80 bg-card p-4 no-underline shadow-xs transition-[border-color,box-shadow,transform] duration-200 hover:-translate-y-0.5 hover:border-primary/50 hover:shadow-md motion-reduce:transition-none motion-reduce:transform-none"
          >
            <img
              v-if="link.icon_url && !failedIcons.has(link.icon_url)"
              :src="link.icon_url"
              :data-link-icon="link.icon_url"
              :alt="`${link.title} 图标`"
              width="48"
              height="48"
              loading="lazy"
              class="size-12 shrink-0 rounded-full object-cover ring-1 ring-border/70"
              @error="onIconError(link.icon_url!)"
            >
            <span
              v-else
              class="grid size-12 shrink-0 place-items-center rounded-full bg-muted text-lg font-semibold text-muted-foreground ring-1 ring-border/70"
              aria-hidden="true"
            >{{ link.title.charAt(0) }}</span>
            <span class="min-w-0 flex-1">
              <span class="flex items-center justify-between gap-1.5">
                <span class="flex min-w-0 items-center gap-1.5">
                  <span
                    v-if="link.health_status && link.health_status !== 'unknown'"
                    class="size-2 shrink-0 rounded-full"
                    :class="link.health_status === 'healthy' ? 'bg-emerald-500' : 'bg-amber-500'"
                    role="img"
                    :aria-label="link.health_status === 'healthy' ? '站点可达' : '近期探测异常'"
                    :title="link.health_status === 'healthy' ? '站点可达' : '近期探测异常'"
                  />
                  <span class="truncate font-medium text-title transition-colors group-hover:text-primary">{{ link.title }}</span>
                </span>
                <span class="shrink-0 text-xs text-muted-foreground/50 transition-[color,transform] group-hover:translate-x-0.5 group-hover:-translate-y-0.5 group-hover:text-primary motion-reduce:transform-none" aria-hidden="true">↗</span>
              </span>
              <span v-if="link.description" class="mt-1 block line-clamp-2 text-xs leading-relaxed text-muted-foreground">
                {{ link.description }}
              </span>
            </span>
          </a>
        </div>
      </section>
    </div>
  </div>

  <!-- 朋友圈 RSS 聚合动态 -->
  <div v-else id="links-panel-feed" role="tabpanel" aria-labelledby="links-tab-feed">
    <div v-if="feedStatus === 'pending'" class="mt-8 space-y-3">
      <div v-for="i in 5" :key="i" class="h-20 animate-pulse rounded-xl bg-muted" aria-hidden="true" />
    </div>
    <AppEmptyState v-else-if="!feed || feed.items.length === 0" icon="link" message="暂无朋友圈 RSS 动态" />
    <ul v-else class="mt-8 list-none space-y-3 p-0">
      <li v-for="item in feed.items" :key="item.id">
        <a
          :href="item.url"
          target="_blank"
          rel="noopener noreferrer"
          class="group block rounded-xl border border-border/80 bg-card p-4 no-underline shadow-xs transition-[border-color,box-shadow] hover:border-primary/40 hover:shadow-sm"
        >
          <div class="flex flex-wrap items-center justify-between gap-2 text-xs text-muted-foreground">
            <span class="font-medium text-foreground/85">{{ item.link_title }}</span>
            <time class="tabular-nums">{{ formatDate(item.published_at) }}</time>
          </div>
          <h3 class="m-0 mt-1.5 text-base font-semibold text-title transition-colors group-hover:text-primary">{{ item.title }}</h3>
          <p v-if="item.summary" class="m-0 mt-1 line-clamp-2 text-xs leading-relaxed text-muted-foreground">{{ item.summary }}</p>
        </a>
      </li>
    </ul>
  </div>

  <LinkApplyDialog v-model:open="applyOpen" />
</template>
