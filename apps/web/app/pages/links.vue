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
const { data: links, status } = await usePublicApi<PublicLink[]>('link-list', '/links')
const { data: feed, status: feedStatus } = await usePublicApi<LinkFeedPage>(
  'link-feed',
  '/links/feed',
  { query: { page: 1, page_size: 20 }, ignoreError: true },
)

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

// 自助申请友链表单
const applyOpen = ref(false)
const applyForm = reactive({
  title: '',
  url: '',
  icon_url: '',
  feed_url: '',
  owner_email: '',
  description: '',
})
const captchaToken = ref('')
const applyBusy = ref(false)
const applyMsg = ref('')
const applyError = ref('')

async function submitApply() {
  applyError.value = ''
  applyMsg.value = ''
  if (!applyForm.title.trim() || !applyForm.url.trim()) {
    applyError.value = '请填写站点名称和 URL'
    return
  }
  applyBusy.value = true
  try {
    await postPublicApi('/links/apply', {
      title: applyForm.title.trim(),
      url: applyForm.url.trim(),
      icon_url: applyForm.icon_url.trim() || null,
      feed_url: applyForm.feed_url.trim() || null,
      owner_email: applyForm.owner_email.trim() || null,
      description: applyForm.description.trim(),
      captcha_token: captchaToken.value || null,
    })
    applyMsg.value = '申请已提交，待站长审核通过后展示。'
    Object.assign(applyForm, { title: '', url: '', icon_url: '', feed_url: '', owner_email: '', description: '' })
    captchaToken.value = ''
  }
  catch (err) {
    const data = (err as { data?: { error?: { message?: string } } }).data?.error
    applyError.value = data?.message || '提交失败，请检查输入后重试'
  }
  finally {
    applyBusy.value = false
  }
}

usePageSeo({
  title: '友情链接',
  description: '友情链接、常去的站点与朋友圈 RSS 动态',
})
useCanonical('/links')
</script>

<template>
  <PageHero title="友情链接" label="邻居们" />

  <div class="mt-8 flex flex-wrap items-center justify-between gap-3">
    <div class="inline-flex rounded-lg border border-border/80 bg-muted/40 p-0.5 text-xs" role="tablist">
      <button
        type="button"
        role="tab"
        class="rounded-md px-3.5 py-1.5 font-medium transition-colors"
        :class="activeTab === 'links' ? 'bg-background text-foreground shadow-2xs' : 'text-muted-foreground hover:text-foreground'"
        @click="activeTab = 'links'"
      >友链列表</button>
      <button
        type="button"
        role="tab"
        class="rounded-md px-3.5 py-1.5 font-medium transition-colors"
        :class="activeTab === 'feed' ? 'bg-background text-foreground shadow-2xs' : 'text-muted-foreground hover:text-foreground'"
        @click="activeTab = 'feed'"
      >朋友圈动态</button>
    </div>
    <button
      type="button"
      class="inline-flex items-center gap-1.5 rounded-lg border border-primary/40 bg-primary/10 px-3.5 py-1.5 text-xs font-medium text-primary transition-colors hover:bg-primary hover:text-primary-foreground"
      @click="applyOpen = true; applyMsg = ''; applyError = ''"
    >申请友链</button>
  </div>

  <!-- 友链列表 -->
  <template v-if="activeTab === 'links'">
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
            class="group relative flex items-center gap-3.5 rounded-xl border border-border/80 bg-card p-4 no-underline shadow-xs transition-all duration-200 hover:-translate-y-0.5 hover:border-primary/50 hover:shadow-md motion-reduce:transition-none motion-reduce:transform-none"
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
                    :title="link.health_status === 'healthy' ? '站点可达' : '近期探测异常'"
                  />
                  <span class="truncate font-medium text-title transition-colors group-hover:text-primary">{{ link.title }}</span>
                </span>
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

  <!-- 朋友圈 RSS 聚合动态 -->
  <template v-else>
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
          class="group block rounded-xl border border-border/80 bg-card p-4 no-underline shadow-xs transition-all hover:border-primary/40 hover:shadow-sm"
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
  </template>

  <!-- 友链自助申请弹窗 -->
  <div v-if="applyOpen" class="fixed inset-0 z-50 grid place-items-center bg-black/50 p-4 backdrop-blur-xs" role="dialog" aria-modal="true" aria-label="申请友链" @click.self="applyOpen = false">
    <div class="w-full max-w-md rounded-2xl border bg-card p-6 shadow-xl">
      <div class="flex items-center justify-between">
        <h2 class="m-0 text-lg font-semibold">申请友情链接</h2>
        <button type="button" class="text-sm text-muted-foreground hover:text-foreground" aria-label="关闭" @click="applyOpen = false">✕</button>
      </div>
      <p class="mt-1 mb-4 text-xs text-muted-foreground">提交后进入人工审核，邮箱仅用于必要联系，不会公开展示。</p>
      <form class="space-y-3" @submit.prevent="submitApply">
        <input v-model="applyForm.title" placeholder="站点名称 *" class="w-full rounded-lg border bg-background px-3 py-2 text-sm outline-none focus:border-primary" required />
        <input v-model="applyForm.url" type="url" placeholder="站点 URL *（https://...）" class="w-full rounded-lg border bg-background px-3 py-2 text-sm outline-none focus:border-primary" required />
        <input v-model="applyForm.icon_url" type="url" placeholder="站点图标 URL（可选）" class="w-full rounded-lg border bg-background px-3 py-2 text-sm outline-none focus:border-primary" />
        <input v-model="applyForm.feed_url" type="url" placeholder="RSS / Atom 地址（可选，用于朋友圈）" class="w-full rounded-lg border bg-background px-3 py-2 text-sm outline-none focus:border-primary" />
        <input v-model="applyForm.owner_email" type="email" placeholder="联系邮箱（可选，保密）" class="w-full rounded-lg border bg-background px-3 py-2 text-sm outline-none focus:border-primary" />
        <textarea v-model="applyForm.description" rows="2" placeholder="站点简介（可选）" class="w-full rounded-lg border bg-background px-3 py-2 text-sm outline-none focus:border-primary" />
        <CaptchaWidget v-model="captchaToken" scope="link_apply" />
        <p v-if="applyError" class="m-0 text-xs text-destructive">{{ applyError }}</p>
        <p v-if="applyMsg" class="m-0 text-xs text-emerald-600 dark:text-emerald-400">{{ applyMsg }}</p>
        <div class="flex justify-end gap-2 pt-2">
          <button type="button" class="rounded-lg border px-4 py-2 text-xs hover:bg-muted" @click="applyOpen = false">取消</button>
          <button type="submit" :disabled="applyBusy" class="rounded-lg bg-primary px-4 py-2 text-xs font-medium text-primary-foreground hover:opacity-90 disabled:opacity-60">
            {{ applyBusy ? '提交中…' : '提交申请' }}
          </button>
        </div>
      </form>
    </div>
  </div>
</template>
