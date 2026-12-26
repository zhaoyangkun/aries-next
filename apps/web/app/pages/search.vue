<script setup lang="ts">
import type {
  PublicArticlePage,
  PublicCategory,
  PublicTaxonomyRef,
} from '~/composables/usePublicApi'
import { parseKeywords } from '~/utils/highlight'
import { resolveFormErrorCode } from '~/utils/formErrors'

// 问 AI（SSE）：局部类型，待 @aries/api-client 统一生成后迁移
interface AskSource {
  slug: string
  title: string
}

type SearchMode = 'articles' | 'ask'

const route = useRoute()

const q = computed(() => String(route.query.q ?? '').trim())
const page = computed(() => Math.max(1, Number(route.query.page) || 1))
const keyword = ref(q.value)
// 浏览器回退/前进时同步搜索框
watch(q, (value) => {
  keyword.value = value
})

const hasKeyword = computed(() => q.value.length > 0)
// 高亮用关键词列表（空格分词、去重）
const keywords = computed(() => parseKeywords(q.value))

const [
  { data, status },
  { data: categories },
  { resolveTags },
] = await Promise.all([
  usePublicApi<PublicArticlePage>(
    'search-results',
    '/search',
    { query: { q, page }, watch: [q, page], enabled: hasKeyword },
  ),
  // 分类与标签表供结果卡片查名，保持与首页卡片视觉一致
  usePublicApi<PublicCategory[]>('category-list', '/categories'),
  useTags(),
])
const categoryMap = computed(() => {
  const map = new Map<number, PublicTaxonomyRef>()
  for (const c of categories.value ?? []) map.set(c.id, c)
  return map
})

function submit() {
  const value = keyword.value.trim()
  navigateTo({ path: '/search', query: value ? { q: value } : {} })
}

// —— 问 AI：纯客户端交互（点击触发 POST + SSE），不做 SSR 预取 ——
const mode = ref<SearchMode>(route.query.tab === 'ai' ? 'ask' : 'articles')
const question = ref(route.query.tab === 'ai' ? q.value : '')
// 支持 /search?q=xxx&tab=ai 直达问 AI，以及切 Tab 时把已有搜索词带入提问框
watch(
  () => route.query.tab,
  (tab) => {
    mode.value = tab === 'ai' ? 'ask' : 'articles'
  },
)
watch(q, (value) => {
  if (mode.value === 'ask' && value && !question.value.trim()) {
    question.value = value
  }
})
watch(mode, (next) => {
  if (next === 'ask' && !question.value.trim()) {
    const seed = keyword.value.trim() || q.value
    if (seed) question.value = seed
  }
})
const answer = ref('')
const sources = ref<AskSource[]>([])
const asking = ref(false)
const askError = ref('')
const askCaptchaToken = ref('')
const askCaptchaRef = ref<{ required?: boolean, reset: () => void } | null>(null)
let askController: AbortController | null = null

function parseEventData<T>(data: string): T | null {
  try {
    return JSON.parse(data) as T
  } catch {
    return null
  }
}

async function submitAsk() {
  const value = question.value.trim()
  if (!value || asking.value) return
  if (askCaptchaRef.value?.required && !askCaptchaToken.value) {
    askError.value = '请先完成人机验证'
    return
  }
  asking.value = true
  askError.value = ''
  answer.value = ''
  sources.value = []
  askController = new AbortController()
  try {
    const response = await fetch('/api/public/search/ask', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        question: value,
        captcha_token: askCaptchaToken.value || null,
      }),
      signal: askController.signal,
    })
    if (!response.ok || !response.body) {
      if (response.status === 404) {
        askError.value = '站点未开启 AI 问答'
      } else if (response.status === 429) {
        askError.value = '提问太频繁，请稍后再试'
      } else {
        const body = (await response.json().catch(() => null)) as {
          error?: { code?: string, message?: string }
        } | null
        askError.value = resolveFormErrorCode(
          body?.error?.code,
          body?.error?.message,
          'AI 回答失败，请稍后再试',
        )
      }
      return
    }
    for await (const event of readSseEvents(response.body)) {
      if (event.event === 'delta') {
        const payload = parseEventData<{ text?: string }>(event.data)
        if (payload?.text) answer.value += payload.text
      }
      else if (event.event === 'sources') {
        const payload = parseEventData<{ items?: AskSource[] }>(event.data)
        sources.value = payload?.items ?? []
      }
      else if (event.event === 'error') {
        askError.value = 'AI 回答失败，请稍后再试'
        break
      }
      else if (event.event === 'done') {
        break
      }
      // start / usage 事件无展示需求，忽略
    }
  } catch (error) {
    // AbortError：用户点击停止，保留已生成的部分内容
    if ((error as Error).name !== 'AbortError') {
      askError.value = 'AI 回答失败，请稍后再试'
    }
  } finally {
    asking.value = false
    askController = null
    askCaptchaToken.value = ''
    askCaptchaRef.value?.reset()
  }
}

function stopAsk() {
  askController?.abort()
}

useSeoMeta({
  title: () => (q.value ? `搜索「${q.value}」` : '搜索'),
  description: '站内文章搜索',
  // 搜索结果页是动态薄内容，不参与索引但允许跟踪站内链接
  robots: 'noindex, follow',
})
useCanonical('/search')
</script>

<template>
  <PageHero title="搜索" label="站内搜索" />

  <!-- 分段式切换控件：文章搜索 / 问 AI -->
  <div class="mx-auto mt-8 max-w-3xl">
    <div
      class="inline-flex items-center gap-1 rounded-xl border border-border/80 bg-muted/70 p-1"
      role="tablist"
      aria-label="搜索方式"
    >
      <button
        id="search-tab-articles"
        type="button"
        role="tab"
        aria-controls="search-panel-articles"
        :aria-selected="mode === 'articles'"
        class="cursor-pointer rounded-lg px-3.5 py-1.5 text-sm transition-colors"
        :class="
          mode === 'articles'
            ? 'bg-card font-medium text-title shadow-2xs'
            : 'text-muted-foreground hover:text-foreground'
        "
        @click="mode = 'articles'"
      >文章</button>
      <button
        id="search-tab-ask"
        type="button"
        role="tab"
        aria-controls="search-panel-ask"
        :aria-selected="mode === 'ask'"
        class="inline-flex cursor-pointer items-center gap-1.5 rounded-lg px-3.5 py-1.5 text-sm transition-colors"
        :class="
          mode === 'ask'
            ? 'bg-card font-medium text-primary shadow-2xs'
            : 'text-muted-foreground hover:text-foreground'
        "
        @click="mode = 'ask'"
      >
        <svg xmlns="http://www.w3.org/2000/svg" width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <path d="M9.937 15.5A2 2 0 0 0 8.5 14.063l-6.135-1.582a.5.5 0 0 1 0-.962L8.5 9.936A2 2 0 0 0 9.937 8.5l1.582-6.135a.5.5 0 0 1 .963 0L14.063 8.5A2 2 0 0 0 15.5 9.937l6.135 1.581a.5.5 0 0 1 0 .964L15.5 14.063a2 2 0 0 0-1.437 1.437l-1.582 6.135a.5.5 0 0 1-.963 0z" />
        </svg>
        问 AI
      </button>
    </div>
  </div>

  <!-- 问 AI：纯客户端 SSE 交互 -->
  <section
    v-if="mode === 'ask'"
    id="search-panel-ask"
    role="tabpanel"
    aria-labelledby="search-tab-ask"
    class="prose-page mt-4"
  >
    <form class="space-y-2" @submit.prevent="submitAsk">
      <div class="flex gap-2">
        <input
          v-model="question"
          type="text"
          maxlength="200"
          placeholder="用一句话描述你想了解的问题…"
          aria-label="向 AI 提问"
          class="min-w-0 flex-1 rounded-lg border bg-background px-3.5 py-2.5 text-sm outline-none transition-[border-color,box-shadow] focus:border-primary focus:ring-3 focus:ring-primary/15"
        />
        <button
          v-if="!asking"
          type="submit"
          :disabled="!question.trim()"
          class="shrink-0 cursor-pointer rounded-lg bg-primary px-5 py-2.5 text-sm font-medium text-primary-foreground shadow-xs transition-[opacity,transform] hover:opacity-90 active:scale-[0.98] disabled:cursor-not-allowed disabled:opacity-50"
        >提问</button>
        <button
          v-else
          type="button"
          class="shrink-0 cursor-pointer rounded-lg border px-5 py-2.5 text-sm transition-colors hover:bg-muted"
          @click="stopAsk"
        >停止</button>
      </div>
      <CaptchaWidget ref="askCaptchaRef" v-model="askCaptchaToken" scope="search_ask" />
    </form>

    <p v-if="askError" class="mt-6 rounded-xl border border-destructive/30 bg-destructive/10 px-4 py-3 text-sm text-destructive">
      {{ askError }}
    </p>
    <div v-if="asking && !answer" class="mt-6 flex items-center gap-2 rounded-xl border bg-card/70 px-4 py-3.5 text-sm text-muted-foreground">
      <span class="size-2 animate-ping rounded-full bg-primary" aria-hidden="true" />
      <span>正在结合站内文章思考…</span>
    </div>

    <div v-if="answer" class="article-callout article-callout--ai mt-6">
      <p class="m-0 flex items-center gap-1.5 text-xs font-semibold tracking-wide text-primary">
        <svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <path d="M9.937 15.5A2 2 0 0 0 8.5 14.063l-6.135-1.582a.5.5 0 0 1 0-.962L8.5 9.936A2 2 0 0 0 9.937 8.5l1.582-6.135a.5.5 0 0 1 .963 0L14.063 8.5A2 2 0 0 0 15.5 9.937l6.135 1.581a.5.5 0 0 1 0 .964L15.5 14.063a2 2 0 0 0-1.437 1.437l-1.582 6.135a.5.5 0 0 1-.963 0z" />
        </svg>
        <span>AI 回答</span>
      </p>
      <!-- delta 为纯文本（引用形如 [1]），按原文换行展示 -->
      <p class="m-0 mt-2.5 whitespace-pre-wrap text-sm leading-relaxed text-foreground">
        {{ answer }}<span v-if="asking" class="ml-0.5 inline-block h-4 w-1.5 align-text-bottom animate-pulse rounded-xs bg-primary" aria-hidden="true" />
      </p>
    </div>

    <section v-if="sources.length > 0" class="mt-6 rounded-xl border border-border/80 bg-card/60 p-4" aria-label="参考文章">
      <h2 class="m-0 text-xs font-semibold tracking-wider text-muted-foreground uppercase">参考文章</h2>
      <ul class="m-0 mt-3 list-none space-y-2 p-0">
        <li v-for="(item, index) in sources" :key="item.slug">
          <NuxtLink
            :to="`/articles/${item.slug}`"
            class="group flex items-center gap-2.5 rounded-lg px-2 py-1.5 text-sm text-foreground no-underline transition-colors hover:bg-muted/70 hover:text-primary"
          >
            <span class="grid size-5 shrink-0 place-items-center rounded-full bg-primary/10 font-mono text-[11px] font-medium text-primary">
              {{ index + 1 }}
            </span>
            <span class="min-w-0 flex-1 truncate">{{ item.title }}</span>
            <span class="text-xs text-muted-foreground opacity-0 transition-opacity group-hover:opacity-100">→</span>
          </NuxtLink>
        </li>
      </ul>
    </section>
  </section>

  <div v-else id="search-panel-articles" role="tabpanel" aria-labelledby="search-tab-articles">
    <form class="mx-auto mt-4 flex max-w-3xl gap-2" role="search" @submit.prevent="submit">
      <input
        v-model="keyword"
        type="search"
        maxlength="100"
        placeholder="输入关键词搜索文章…"
        aria-label="搜索关键词"
        class="min-w-0 flex-1 rounded-lg border bg-background px-3.5 py-2.5 text-sm outline-none transition-[border-color,box-shadow] focus:border-primary focus:ring-3 focus:ring-primary/15"
      />
      <button
        type="submit"
        class="shrink-0 cursor-pointer rounded-lg bg-primary px-5 py-2.5 text-sm font-medium text-primary-foreground shadow-xs transition-[opacity,transform] hover:opacity-90 active:scale-[0.98]"
      >搜索</button>
    </form>

    <div id="search-results" class="mx-auto max-w-3xl scroll-mt-24" aria-live="polite">
      <AppEmptyState
        v-if="!hasKeyword"
        icon="search"
        message="输入关键词开始搜索"
        description="支持按标题与正文检索，也可切换上方「问 AI」直接提问。"
      />
      <ArticleListSkeleton v-else-if="status === 'pending' && !data" :count="3" class="mt-4" />
      <AppEmptyState
        v-else-if="!data || data.items.length === 0"
        icon="search"
        :message="`没有找到与「${q}」相关的文章`"
        description="试试换个更简短的关键词，或切换到「问 AI」提问。"
      />
      <div
        v-else
        class="transition-opacity duration-150"
        :class="status === 'pending' ? 'pointer-events-none opacity-60' : ''"
        :aria-busy="status === 'pending'"
      >
        <!-- 命中总数放在 .article-list 外部，避免被 divide-y 在文字紧下方画出局促分割线 -->
        <p class="mt-6 mb-0 text-xs text-muted-foreground tabular-nums">
          共找到 <strong class="font-semibold text-foreground">{{ data.total }}</strong> 篇与「{{ q }}」相关的文章
        </p>
        <section class="article-list mt-2!" aria-label="搜索结果">
          <ArticleCard
            v-for="article in data.items"
            :key="article.id"
            :article="article"
            :category="article.category_id != null ? categoryMap.get(article.category_id) : undefined"
            :tags="resolveTags(article.tag_ids)"
            :keywords="keywords"
          />
          <AppPagination :page="data.page" :page-size="data.page_size" :total="data.total" hash="#search-results" />
        </section>
      </div>
    </div>
  </div>
</template>
