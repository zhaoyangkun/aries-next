<script setup lang="ts">
// 右下角「布布」AI 导航助手：
// - 与 AppToolbar 共享右侧垂直轨道：顶栏未滚动时贴底，滚动 >300px 后自动上移 52px 让位给回顶按钮。
// - 支持纯本地快捷导航（随便逛逛、阅读库、专栏、归档、友链、站内搜索）与本地意图识别。
// - 当站点已开启 AI 检索（site.related_articles_enabled）时，直接复用 /api/public/search/ask 的 SSE 流式问答；
//   若站点启用了搜索/问答验证码，则温和引导至 /search?tab=ai 完成验证与提问。
import type { PublicArticlePage, PublicSite } from '~/composables/usePublicApi'
import { matchBubuNavIntent } from '~/utils/bubuNav'
import { resolveFormErrorCode } from '~/utils/formErrors'

interface AskSource {
  slug: string
  title: string
}

interface BubuMessage {
  id: number
  role: 'user' | 'assistant'
  text: string
  link?: { label: string, to: string }
  sources?: AskSource[]
  error?: boolean
}

const route = useRoute()
const siteState = useState<PublicSite | null>('public-site')
const { open, hide, toggle, consumePendingQuestion } = useBubuAssistant()
const { show: showSearch } = useSearchPalette()

const assistantConfig = computed(() => siteState.value?.assistant)
const assistantEnabled = computed(() => assistantConfig.value?.enabled ?? true)
const assistantName = computed(() => assistantConfig.value?.name?.trim() || '布布')
const assistantGreeting = computed(
  () => assistantConfig.value?.greeting?.trim() || `嗨～我是${assistantName.value}！想找哪篇文章、去哪个页面，或者直接问我问题都可以哦。`,
)
const avatarPreset = computed(() => assistantConfig.value?.avatar_preset || 'bubu')
const avatarUrl = computed(() => assistantConfig.value?.avatar_url?.trim() || '')
const avatarLoadFailed = ref(false)
watch(avatarUrl, () => {
  avatarLoadFailed.value = false
})
const showCustomAvatar = computed(() => Boolean(avatarUrl.value) && !avatarLoadFailed.value)

const aiReady = computed(() => Boolean(assistantConfig.value?.ai_qa_enabled))
const assistantSubtitle = computed(
  () => assistantConfig.value?.subtitle?.trim() || (aiReady.value ? 'AI 问答 + 站内快捷导航' : '站内快捷导航与文章检索'),
)
const askCaptchaRequired = computed(() => {
  const scopes = siteState.value?.captcha?.scopes ?? []
  return Boolean(siteState.value?.captcha && scopes.some(scope => scope === 'search' || scope === 'ask'))
})

// 与 AppToolbar 的出现阈值（300px）保持一致，避免两个圆形按钮重叠
const scrolled = ref(false)
const isArticlePage = computed(() => route.path.startsWith('/articles/'))

const input = ref('')
const inputRef = ref<HTMLInputElement | null>(null)
const listRef = ref<HTMLElement | null>(null)
const loading = ref(false)
const roaming = ref(false)
let nextId = 2
let controller: AbortController | null = null

const messages = ref<BubuMessage[]>([
  {
    id: 1,
    role: 'assistant',
    text: assistantGreeting.value,
  },
])

watch(assistantGreeting, (greeting) => {
  const first = messages.value[0]
  if (messages.value.length === 1 && first?.id === 1) {
    first.text = greeting
  }
})

function scrollToLatest() {
  nextTick(() => {
    if (listRef.value) listRef.value.scrollTop = listRef.value.scrollHeight
  })
}

function parseEventData<T>(data: string): T | null {
  try {
    return JSON.parse(data) as T
  } catch {
    return null
  }
}

function pushMessage(message: Omit<BubuMessage, 'id'>): BubuMessage {
  const created: BubuMessage = { ...message, id: nextId++ }
  messages.value.push(created)
  // 保留最近 12 条对话，避免会话内存无限增长
  if (messages.value.length > 12) {
    messages.value.splice(0, messages.value.length - 12)
  }
  scrollToLatest()
  return created
}

function stopAsking() {
  controller?.abort()
  controller = null
  loading.value = false
}

async function randomRoam() {
  if (roaming.value) return
  roaming.value = true
  try {
    const firstPage = await $fetch<PublicArticlePage>('/articles', {
      baseURL: '/api/public',
      query: { page: 1 },
    })
    const items = firstPage.items ?? []
    if (items.length === 0) {
      pushMessage({ role: 'assistant', text: '站点目前还没有已发布文章呢，稍后再来看看吧。' })
      return
    }
    const maxPage = Math.max(1, Math.min(20, Math.ceil(firstPage.total / Math.max(1, firstPage.page_size))))
    let pool = items
    if (maxPage > 1) {
      const pickPage = Math.floor(Math.random() * maxPage) + 1
      if (pickPage !== 1) {
        const pageData = await $fetch<PublicArticlePage>('/articles', {
          baseURL: '/api/public',
          query: { page: pickPage },
        })
        if (pageData.items.length > 0) pool = pageData.items
      }
    }
    const chosen = pool[Math.floor(Math.random() * pool.length)]
    if (chosen) {
      pushMessage({
        role: 'assistant',
        text: `给你挑了一篇：《${chosen.title}》，点击就能开始阅读～`,
        link: { label: '去看看这篇', to: `/articles/${chosen.slug}` },
      })
    }
  } catch {
    pushMessage({ role: 'assistant', text: '刚刚网络开小差了，没能随机挑出文章。', error: true })
  } finally {
    roaming.value = false
  }
}

function quickNavigate(label: string, to: string) {
  hide()
  navigateTo(to)
  pushMessage({ role: 'assistant', text: `已带你前往「${label}」～` })
}

function openFullSearch(q?: string) {
  hide()
  if (q) {
    navigateTo({ path: '/search', query: aiReady.value ? { q, tab: 'ai' } : { q } })
  } else {
    showSearch()
  }
}

async function send(raw?: string) {
  const text = (raw ?? input.value).trim()
  if (!text || loading.value) return
  input.value = ''
  pushMessage({ role: 'user', text })

  const navMatch = matchBubuNavIntent(text)
  if (navMatch) {
    pushMessage({
      role: 'assistant',
      text: navMatch.reply,
      link: { label: navMatch.label, to: navMatch.to },
    })
    return
  }

  if (!aiReady.value) {
    pushMessage({
      role: 'assistant',
      text: '站点暂未开启 AI 问答，我可以帮你用关键词搜文章，或者点上面快捷按钮导航～',
      link: { label: `搜索「${text}」`, to: `/search?q=${encodeURIComponent(text)}` },
    })
    return
  }

  if (askCaptchaRequired.value) {
    pushMessage({
      role: 'assistant',
      text: '当前站点启用了人机验证，请点下面前往搜索页完成验证后向 AI 提问。',
      link: { label: '前往问 AI 页面', to: `/search?tab=ai&q=${encodeURIComponent(text)}` },
    })
    return
  }

  const reply = pushMessage({ role: 'assistant', text: '' })
  loading.value = true
  controller = new AbortController()
  try {
    const response = await fetch('/api/public/search/ask', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ question: text, captcha_token: null }),
      signal: controller.signal,
    })
    if (!response.ok || !response.body) {
      if (response.status === 404) {
        reply.text = '站点暂未开启 AI 问答，你可以试试站内搜索。'
      } else if (response.status === 429) {
        reply.text = '提问有点太快啦，歇几秒再问我吧～'
      } else {
        const body = (await response.json().catch(() => null)) as {
          error?: { code?: string, message?: string }
        } | null
        reply.text = resolveFormErrorCode(body?.error?.code, body?.error?.message, '布布刚刚走神了，稍后再试试～')
      }
      reply.error = true
      reply.link = { label: `搜索「${text}」`, to: `/search?q=${encodeURIComponent(text)}` }
      return
    }
    for await (const event of readSseEvents(response.body)) {
      if (event.event === 'delta') {
        const payload = parseEventData<{ text?: string }>(event.data)
        if (payload?.text) {
          reply.text += payload.text
          scrollToLatest()
        }
      } else if (event.event === 'sources') {
        const payload = parseEventData<{ items?: AskSource[] }>(event.data)
        reply.sources = payload?.items ?? []
        scrollToLatest()
      } else if (event.event === 'error') {
        reply.text = reply.text || 'AI 回答出错了，稍后再试试吧。'
        reply.error = true
        break
      } else if (event.event === 'done') {
        break
      }
    }
    if (!reply.text && !reply.error) {
      reply.text = '暂时没有找到相关内容，换个关键词或去搜索页看看？'
      reply.link = { label: `搜索「${text}」`, to: `/search?q=${encodeURIComponent(text)}` }
    }
  } catch (error) {
    if ((error as Error).name !== 'AbortError') {
      reply.text = reply.text || '网络好像有点不稳，请稍后再试。'
      reply.error = true
    }
  } finally {
    loading.value = false
    controller = null
    scrollToLatest()
  }
}

watch(open, async (isOpen) => {
  if (!import.meta.client) return
  if (isOpen) {
    const queued = consumePendingQuestion()
    await nextTick()
    inputRef.value?.focus()
    scrollToLatest()
    if (queued) send(queued)
  }
})

onMounted(() => {
  const onScroll = () => {
    scrolled.value = window.scrollY > 300
  }
  const onKeydown = (event: KeyboardEvent) => {
    if (event.key === 'Escape' && open.value) hide()
  }
  onScroll()
  window.addEventListener('scroll', onScroll, { passive: true })
  window.addEventListener('keydown', onKeydown)
  onBeforeUnmount(() => {
    window.removeEventListener('scroll', onScroll)
    window.removeEventListener('keydown', onKeydown)
    stopAsking()
  })
})
</script>

<template>
  <ClientOnly>
    <div
      v-if="assistantEnabled"
      class="bubu-root"
      :class="{
        'is-raised': scrolled,
        'is-article': isArticlePage,
        'is-open': open,
      }"
    >
      <Transition name="bubu-panel">
        <section
          v-if="open"
          class="bubu-panel"
          role="dialog"
          aria-modal="false"
          :aria-label="`${assistantName}导航助手`"
        >
          <header class="bubu-header">
            <div class="flex items-center gap-2.5">
              <span class="bubu-avatar overflow-hidden" aria-hidden="true">
                <img
                  v-if="showCustomAvatar"
                  :src="avatarUrl"
                  :alt="assistantName"
                  class="size-full object-cover"
                  @error="avatarLoadFailed = true"
                >
                <svg v-else-if="avatarPreset === 'cat'" viewBox="0 0 32 32" width="20" height="20" fill="none">
                  <path d="M8 12 10 5l5 5h2l5-5 2 7c1 1.7 1.5 3.6 1.5 5.6 0 5.5-4.3 9.4-9.5 9.4S6.5 23.1 6.5 17.6C6.5 15.6 7 13.7 8 12Z" fill="currentColor" />
                  <circle cx="12.5" cy="17" r="1.6" fill="var(--background)" />
                  <circle cx="19.5" cy="17" r="1.6" fill="var(--background)" />
                  <path d="M14 21.2 16 22.4 18 21.2" stroke="var(--background)" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" />
                </svg>
                <svg v-else-if="avatarPreset === 'robot'" viewBox="0 0 32 32" width="20" height="20" fill="none">
                  <path d="M16 5v4" stroke="currentColor" stroke-width="2" stroke-linecap="round" />
                  <circle cx="16" cy="5" r="1.8" fill="currentColor" />
                  <rect x="6" y="10" width="20" height="15" rx="5" fill="currentColor" />
                  <circle cx="12.5" cy="17" r="2" fill="var(--background)" />
                  <circle cx="19.5" cy="17" r="2" fill="var(--background)" />
                  <path d="M12.5 21.5h7" stroke="var(--background)" stroke-width="1.7" stroke-linecap="round" />
                </svg>
                <svg v-else-if="avatarPreset === 'sparkle'" viewBox="0 0 32 32" width="20" height="20" fill="none">
                  <path d="M16 4c1.4 6.2 5.8 10.6 12 12-6.2 1.4-10.6 5.8-12 12-1.4-6.2-5.8-10.6-12-12 6.2-1.4 10.6-5.8 12-12Z" fill="currentColor" />
                  <circle cx="13.5" cy="15.8" r="1.3" fill="var(--background)" />
                  <circle cx="18.5" cy="15.8" r="1.3" fill="var(--background)" />
                </svg>
                <svg v-else viewBox="0 0 32 32" width="20" height="20" fill="none">
                  <circle cx="9.5" cy="8.5" r="3.2" fill="currentColor" opacity="0.9" />
                  <circle cx="22.5" cy="8.5" r="3.2" fill="currentColor" opacity="0.9" />
                  <rect x="6" y="8" width="20" height="18" rx="9" fill="currentColor" />
                  <circle cx="12.5" cy="16.2" r="1.7" fill="var(--background)" />
                  <circle cx="19.5" cy="16.2" r="1.7" fill="var(--background)" />
                  <path d="M13.5 20.5c1.4 1.3 3.6 1.3 5 0" stroke="var(--background)" stroke-width="1.8" stroke-linecap="round" />
                </svg>
              </span>
              <div>
                <p class="m-0 text-sm font-semibold text-title">{{ assistantName }}</p>
                <p class="m-0 text-[11px] text-muted-foreground">
                  {{ assistantSubtitle }}
                </p>
              </div>
            </div>
            <button
              type="button"
              class="grid size-7 cursor-pointer place-items-center rounded-full text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
              :aria-label="`收起${assistantName}`"
              @click="hide"
            >
              <svg xmlns="http://www.w3.org/2000/svg" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M18 6 6 18" />
                <path d="m6 6 12 12" />
              </svg>
            </button>
          </header>

          <div class="bubu-chips" aria-label="快捷导航">
            <button type="button" class="bubu-chip" :disabled="roaming" @click="randomRoam">
              {{ roaming ? '挑选中…' : '随便逛逛' }}
            </button>
            <button type="button" class="bubu-chip" @click="quickNavigate('我的阅读库', '/library')">阅读库</button>
            <button type="button" class="bubu-chip" @click="quickNavigate('专栏', '/series')">专栏</button>
            <button type="button" class="bubu-chip" @click="quickNavigate('归档', '/archives')">归档</button>
            <button type="button" class="bubu-chip" @click="openFullSearch()">搜索</button>
          </div>

          <div ref="listRef" class="bubu-messages" aria-live="polite">
            <div
              v-for="msg in messages"
              :key="msg.id"
              class="bubu-msg"
              :class="msg.role === 'user' ? 'is-user' : 'is-assistant'"
            >
              <p class="m-0 whitespace-pre-wrap text-[13px] leading-relaxed" :class="msg.error ? 'text-destructive' : ''">
                {{ msg.text || (loading ? '布布正在思考…' : '') }}
              </p>
              <NuxtLink
                v-if="msg.link"
                :to="msg.link.to"
                class="mt-2 inline-flex items-center gap-1 rounded-full border border-primary/30 bg-accent/60 px-2.5 py-1 text-xs font-medium text-primary no-underline transition-colors hover:bg-accent"
                @click="hide"
              >
                {{ msg.link.label }} →
              </NuxtLink>
              <div v-if="msg.sources && msg.sources.length > 0" class="mt-2 flex flex-col gap-1 border-t border-border/60 pt-2">
                <span class="text-[11px] text-muted-foreground">参考文章：</span>
                <NuxtLink
                  v-for="src in msg.sources"
                  :key="src.slug"
                  :to="`/articles/${src.slug}`"
                  class="truncate text-xs text-primary no-underline hover:underline"
                  @click="hide"
                >
                  · {{ src.title }}
                </NuxtLink>
              </div>
            </div>
          </div>

          <form class="bubu-input-bar" @submit.prevent="send()">
            <input
              ref="inputRef"
              v-model="input"
              type="text"
              maxlength="160"
              class="bubu-input"
              :placeholder="aiReady ? '问点什么，或输入「归档/阅读库」…' : '输入关键词搜文章，或「阅读库/专栏」…'"
              aria-label="向布布提问"
            >
            <button
              v-if="loading"
              type="button"
              class="bubu-send"
              aria-label="停止生成"
              @click="stopAsking"
            >
              <svg xmlns="http://www.w3.org/2000/svg" width="13" height="13" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                <rect x="6" y="6" width="12" height="12" rx="2" />
              </svg>
            </button>
            <button
              v-else
              type="submit"
              class="bubu-send"
              :disabled="!input.trim()"
              aria-label="发送"
            >
              <svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="m22 2-7 20-4-9-9-4Z" />
                <path d="M22 2 11 13" />
              </svg>
            </button>
          </form>
        </section>
      </Transition>

      <button
        type="button"
        class="bubu-fab overflow-hidden"
        :aria-label="open ? `收起${assistantName}` : `打开${assistantName}`"
        :aria-expanded="open"
        @click="toggle"
      >
        <img
          v-if="showCustomAvatar"
          :src="avatarUrl"
          :alt="assistantName"
          class="size-full rounded-full object-cover"
          @error="avatarLoadFailed = true"
        >
        <svg v-else-if="avatarPreset === 'cat'" viewBox="0 0 32 32" width="22" height="22" fill="none" aria-hidden="true">
          <path d="M8 12 10 5l5 5h2l5-5 2 7c1 1.7 1.5 3.6 1.5 5.6 0 5.5-4.3 9.4-9.5 9.4S6.5 23.1 6.5 17.6C6.5 15.6 7 13.7 8 12Z" fill="currentColor" />
          <circle cx="12.5" cy="17" r="1.6" fill="var(--card)" />
          <circle cx="19.5" cy="17" r="1.6" fill="var(--card)" />
          <path d="M14 21.2 16 22.4 18 21.2" stroke="var(--card)" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" />
        </svg>
        <svg v-else-if="avatarPreset === 'robot'" viewBox="0 0 32 32" width="22" height="22" fill="none" aria-hidden="true">
          <path d="M16 5v4" stroke="currentColor" stroke-width="2" stroke-linecap="round" />
          <circle cx="16" cy="5" r="1.8" fill="currentColor" />
          <rect x="6" y="10" width="20" height="15" rx="5" fill="currentColor" />
          <circle cx="12.5" cy="17" r="2" fill="var(--card)" />
          <circle cx="19.5" cy="17" r="2" fill="var(--card)" />
          <path d="M12.5 21.5h7" stroke="var(--card)" stroke-width="1.7" stroke-linecap="round" />
        </svg>
        <svg v-else-if="avatarPreset === 'sparkle'" viewBox="0 0 32 32" width="22" height="22" fill="none" aria-hidden="true">
          <path d="M16 4c1.4 6.2 5.8 10.6 12 12-6.2 1.4-10.6 5.8-12 12-1.4-6.2-5.8-10.6-12-12 6.2-1.4 10.6-5.8 12-12Z" fill="currentColor" />
          <circle cx="13.5" cy="15.8" r="1.3" fill="var(--card)" />
          <circle cx="18.5" cy="15.8" r="1.3" fill="var(--card)" />
        </svg>
        <svg v-else viewBox="0 0 32 32" width="22" height="22" fill="none" aria-hidden="true">
          <circle cx="9.5" cy="8.5" r="3.2" fill="currentColor" opacity="0.92" />
          <circle cx="22.5" cy="8.5" r="3.2" fill="currentColor" opacity="0.92" />
          <rect x="6" y="8" width="20" height="18" rx="9" fill="currentColor" />
          <circle cx="12.5" cy="16.2" r="1.7" fill="var(--card)" />
          <circle cx="19.5" cy="16.2" r="1.7" fill="var(--card)" />
          <path d="M13.5 20.5c1.4 1.3 3.6 1.3 5 0" stroke="var(--card)" stroke-width="1.8" stroke-linecap="round" />
        </svg>
        <span class="bubu-fab-dot" :class="aiReady ? 'bg-emerald-500' : 'bg-primary'" aria-hidden="true" />
      </button>
    </div>
  </ClientOnly>
</template>

<style scoped>
.bubu-root {
  position: fixed;
  right: 1.5rem;
  bottom: calc(1.5rem + env(safe-area-inset-bottom, 0px));
  z-index: 41;
  display: flex;
  flex-direction: column;
  align-items: flex-end;
  gap: 0.75rem;
  transition: transform 0.24s ease;
}

/* 滚动超过 300px 后 AppToolbar 回顶主按钮出现，布布顺滑上移 52px 共用右侧竖轴 */
.bubu-root.is-raised {
  transform: translateY(-52px);
}

.bubu-fab {
  position: relative;
  display: grid;
  width: 44px;
  height: 44px;
  cursor: pointer;
  place-items: center;
  color: var(--primary);
  background: color-mix(in oklab, var(--card) 92%, transparent);
  backdrop-filter: blur(10px);
  border: 1px solid color-mix(in oklab, var(--primary) 30%, var(--border));
  border-radius: 9999px;
  box-shadow: 0 6px 20px rgb(0 0 0 / 0.12);
  transition:
    transform 0.2s ease,
    border-color 0.2s ease,
    opacity 0.2s ease;
}

.bubu-fab:hover {
  transform: translateY(-2px);
  border-color: var(--primary);
}

.bubu-fab-dot {
  position: absolute;
  top: 2px;
  right: 2px;
  width: 8px;
  height: 8px;
  border: 1.5px solid var(--card);
  border-radius: 9999px;
}

@media (max-width: 767.98px) {
  .bubu-root.is-article:not(.is-open) .bubu-fab {
    width: 38px;
    height: 38px;
    opacity: 0.78;
  }
}

:global(.dark) .bubu-fab {
  box-shadow:
    inset 0 1px 0 rgb(255 255 255 / 0.08),
    0 8px 24px rgb(0 0 0 / 0.45);
}

.bubu-panel {
  display: flex;
  flex-direction: column;
  width: min(340px, calc(100vw - 2.5rem));
  max-height: min(460px, calc(100vh - 9rem));
  overflow: hidden;
  background: color-mix(in oklab, var(--card) 96%, transparent);
  backdrop-filter: blur(14px);
  border: 1px solid var(--border);
  border-radius: 1.125rem;
  box-shadow: 0 18px 48px rgb(0 0 0 / 0.18);
}

:global(.dark) .bubu-panel {
  box-shadow:
    inset 0 1px 0 rgb(255 255 255 / 0.06),
    0 18px 48px rgb(0 0 0 / 0.55);
}

.bubu-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0.75rem 0.9rem;
  border-bottom: 1px solid color-mix(in oklab, var(--border) 80%, transparent);
}

.bubu-avatar {
  display: grid;
  width: 32px;
  height: 32px;
  place-items: center;
  color: var(--primary);
  background: var(--accent);
  border-radius: 9999px;
}

.bubu-chips {
  display: flex;
  flex-wrap: nowrap;
  gap: 0.375rem;
  overflow-x: auto;
  padding: 0.6rem 0.9rem;
  border-bottom: 1px solid color-mix(in oklab, var(--border) 60%, transparent);
  scrollbar-width: none;
}

.bubu-chips::-webkit-scrollbar {
  display: none;
}

.bubu-chip {
  flex: none;
  cursor: pointer;
  padding: 0.25rem 0.65rem;
  font-size: 0.72rem;
  color: var(--muted-foreground);
  background: var(--muted);
  border: 1px solid transparent;
  border-radius: 9999px;
  transition: color 0.15s ease, border-color 0.15s ease, background-color 0.15s ease;
}

.bubu-chip:hover:not(:disabled) {
  color: var(--primary);
  background: var(--accent);
  border-color: color-mix(in oklab, var(--primary) 30%, transparent);
}

.bubu-chip:disabled {
  cursor: wait;
  opacity: 0.6;
}

.bubu-messages {
  flex: 1;
  display: flex;
  flex-direction: column;
  gap: 0.6rem;
  overflow-y: auto;
  padding: 0.85rem 0.9rem;
}

.bubu-msg {
  max-width: 90%;
  padding: 0.55rem 0.8rem;
  border-radius: 0.9rem;
}

.bubu-msg.is-assistant {
  align-self: flex-start;
  color: var(--foreground);
  background: color-mix(in oklab, var(--muted) 75%, transparent);
  border-bottom-left-radius: 0.25rem;
}

.bubu-msg.is-user {
  align-self: flex-end;
  color: var(--primary-foreground);
  background: var(--primary);
  border-bottom-right-radius: 0.25rem;
}

.bubu-input-bar {
  display: flex;
  align-items: center;
  gap: 0.45rem;
  padding: 0.65rem 0.75rem;
  border-top: 1px solid color-mix(in oklab, var(--border) 80%, transparent);
}

.bubu-input {
  flex: 1;
  min-width: 0;
  padding: 0.45rem 0.7rem;
  font-size: 0.8125rem;
  color: var(--foreground);
  background: var(--background);
  border: 1px solid var(--border);
  border-radius: 9999px;
  outline: none;
  transition: border-color 0.15s ease;
}

.bubu-input:focus {
  border-color: var(--primary);
}

.bubu-send {
  display: grid;
  flex: none;
  width: 32px;
  height: 32px;
  cursor: pointer;
  place-items: center;
  color: var(--primary-foreground);
  background: var(--primary);
  border: none;
  border-radius: 9999px;
  transition: opacity 0.15s ease;
}

.bubu-send:disabled {
  cursor: not-allowed;
  opacity: 0.45;
}

.bubu-panel-enter-active,
.bubu-panel-leave-active {
  transition: opacity 0.2s ease, transform 0.2s ease;
}

.bubu-panel-enter-from,
.bubu-panel-leave-to {
  opacity: 0;
  transform: translateY(12px) scale(0.96);
}

@media (prefers-reduced-motion: reduce) {
  .bubu-root,
  .bubu-fab,
  .bubu-panel-enter-active,
  .bubu-panel-leave-active {
    transition: none;
  }
}
</style>
