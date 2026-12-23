<script setup lang="ts">
// 评论表单：根评论与回复共用。支持 Markdown 快捷工具栏、实时预览（走后端同源渲染消毒管线）、
// 轻量 Emoji 选择器，身份信息（昵称/邮箱/网址）持久化至 localStorage 下次自动回填。
import type { PublicCommentCreated, PublicCommentPreview } from '~/composables/usePublicApi'
import { COMMENT_EMOJIS, insertMarkdownSnippet, type MarkdownAction } from '~/utils/comments'
import { resolveFormError } from '~/utils/formErrors'

const props = defineProps<{
  /** 根评论模式必填 */
  targetType?: 'article' | 'page' | 'journal'
  targetSlug?: string
  /** 回复模式：被回复评论的 id 与昵称 */
  replyTo?: { id: number, nickname: string }
  /** 站点评论策略，用于在审核制下提前提示访客 */
  commentPolicy?: string
}>()

const emit = defineEmits<{
  submitted: [payload: { status: 'pending' | 'approved' | 'rejected' | 'spam', comment: PublicCommentCreated }]
  cancel: []
}>()

const IDENTITY_STORAGE_KEY = 'aries_comment_identity'

const nickname = ref('')
const email = ref('')
const website = ref('')
const content = ref('')
const fax = ref('')
const formRenderedAt = ref<number | null>(null)
const captchaToken = ref('')
const captchaRef = ref<{ required?: boolean, reset: () => void } | null>(null)
const submitting = ref(false)
const errorMessage = ref('')

// 编辑 / 预览双标签与 Emoji 面板状态
const mode = ref<'write' | 'preview'>('write')
const previewHtml = ref('')
const previewSource = ref('')
const previewLoading = ref(false)
const previewError = ref('')
const emojiOpen = ref(false)
const emojiContainerRef = ref<HTMLElement | null>(null)
const textareaRef = ref<HTMLTextAreaElement | null>(null)

function onEmojiOutsidePointerDown(event: PointerEvent) {
  const container = emojiContainerRef.value
  if (container && event.target instanceof Node && !container.contains(event.target)) {
    emojiOpen.value = false
  }
}

function onEmojiKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape') {
    event.preventDefault()
    emojiOpen.value = false
  }
}

// 仅在表情面板展开时挂载全局监听，避免常驻事件开销
watch(emojiOpen, (open) => {
  if (!import.meta.client) return
  if (open) {
    document.addEventListener('pointerdown', onEmojiOutsidePointerDown)
    window.addEventListener('keydown', onEmojiKeydown)
  }
  else {
    document.removeEventListener('pointerdown', onEmojiOutsidePointerDown)
    window.removeEventListener('keydown', onEmojiKeydown)
  }
})

onBeforeUnmount(() => {
  if (!import.meta.client) return
  document.removeEventListener('pointerdown', onEmojiOutsidePointerDown)
  window.removeEventListener('keydown', onEmojiKeydown)
})

// localStorage 仅客户端可用，onMounted 里读取避免 SSR 报错；同时记录表单挂载时间用于防秒提校验
onMounted(() => {
  formRenderedAt.value = Math.floor(Date.now() / 1000)
  try {
    const raw = localStorage.getItem(IDENTITY_STORAGE_KEY)
    if (!raw) return
    const saved = JSON.parse(raw) as { nickname?: string, email?: string, website?: string }
    nickname.value = saved.nickname ?? ''
    email.value = saved.email ?? ''
    website.value = saved.website ?? ''
  }
  catch {
    // 损坏的本地数据直接忽略，不阻塞评论
  }
})

const contentLength = computed(() => content.value.length)
const isModerated = computed(() => props.commentPolicy === 'moderated')

async function switchMode(next: 'write' | 'preview') {
  mode.value = next
  emojiOpen.value = false
  if (next !== 'preview') return
  const trimmed = content.value.trim()
  if (!trimmed) {
    previewHtml.value = ''
    previewSource.value = ''
    previewError.value = ''
    return
  }
  // 源文本未变化时复用上次预览结果，减少无效请求
  if (trimmed === previewSource.value && previewHtml.value) return
  previewLoading.value = true
  previewError.value = ''
  try {
    const res = await postPublicApi<PublicCommentPreview>('/comments/preview', { content: trimmed })
    previewHtml.value = res.html
    previewSource.value = trimmed
  }
  catch (error) {
    previewError.value = resolveError(error)
  }
  finally {
    previewLoading.value = false
  }
}

function applyMarkdown(action: MarkdownAction) {
  mode.value = 'write'
  emojiOpen.value = false
  const el = textareaRef.value
  const start = el?.selectionStart ?? content.value.length
  const end = el?.selectionEnd ?? content.value.length
  const next = insertMarkdownSnippet(content.value, start, end, action)
  content.value = next.text
  nextTick(() => {
    const target = textareaRef.value
    if (!target) return
    target.focus()
    target.setSelectionRange(next.selectionStart, next.selectionEnd)
  })
}

function insertEmoji(emoji: string) {
  mode.value = 'write'
  const el = textareaRef.value
  const start = el?.selectionStart ?? content.value.length
  const end = el?.selectionEnd ?? content.value.length
  content.value = `${content.value.slice(0, start)}${emoji}${content.value.slice(end)}`
  emojiOpen.value = false
  nextTick(() => {
    const target = textareaRef.value
    if (!target) return
    const cursor = start + emoji.length
    target.focus()
    target.setSelectionRange(cursor, cursor)
  })
}

// 前端先挡一轮明显错误，减少无效请求（服务端仍会完整校验）
function validate(): string | null {
  if (!nickname.value.trim()) return '请填写昵称'
  if (nickname.value.trim().length > 60) return '昵称最长 60 字'
  if (!email.value.trim()) return '请填写邮箱'
  if (!/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(email.value.trim())) return '邮箱格式不正确'
  if (website.value.trim() && !/^https?:\/\//.test(website.value.trim()))
    return '网址只支持 http/https 链接'
  const length = content.value.trim().length
  if (length < 1) return '评论内容不能为空'
  if (length > 2000) return '评论内容最长 2000 字'
  return null
}

function resolveError(error: unknown): string {
  return resolveFormError(error)
}

async function submit() {
  errorMessage.value = validate() ?? ''
  if (errorMessage.value) return
  if (captchaRef.value?.required && !captchaToken.value) {
    errorMessage.value = '请先完成人机验证'
    return
  }
  if (submitting.value) return
  submitting.value = true

  // 字段形状对应 openapi 的 ReplyCommentRequest；根评论再补 target_type/target_slug
  const base = {
    nickname: nickname.value.trim(),
    email: email.value.trim(),
    website: website.value.trim() || null,
    content: content.value.trim(),
    captcha_token: captchaToken.value || null,
    fax: fax.value || null,
    form_rendered_at: formRenderedAt.value,
  }

  try {
    const created = props.replyTo
      ? await postPublicApi<PublicCommentCreated>(`/comments/${props.replyTo.id}/replies`, base)
      : await postPublicApi<PublicCommentCreated>('/comments', {
          ...base,
          target_type: props.targetType,
          target_slug: props.targetSlug,
        })

    // 提交成功才持久化身份信息；清空内容框但保留身份（Twikoo 行为）
    try {
      localStorage.setItem(
        IDENTITY_STORAGE_KEY,
        JSON.stringify({ nickname: base.nickname, email: base.email, website: base.website ?? '' }),
      )
    }
    catch {
      // 隐私模式等写入失败不影响提交结果
    }
    content.value = ''
    fax.value = ''
    formRenderedAt.value = Math.floor(Date.now() / 1000)
    captchaToken.value = ''
    captchaRef.value?.reset()
    previewHtml.value = ''
    previewSource.value = ''
    mode.value = 'write'
    emojiOpen.value = false
    const status =
      created.status === 'approved' || created.status === 'rejected' || created.status === 'spam'
        ? created.status
        : 'pending'
    emit('submitted', {
      status,
      comment: created,
    })
  }
  catch (error) {
    errorMessage.value = resolveError(error)
    // 提交失败时重置一次性挑战（Altcha / Turnstile），避免重试报 CAPTCHA_REUSED 或持有过期 Token
    captchaToken.value = ''
    captchaRef.value?.reset()
  }
  finally {
    submitting.value = false
  }
}

function onContentKeydown(event: KeyboardEvent) {
  if ((event.ctrlKey || event.metaKey) && event.key === 'Enter') {
    event.preventDefault()
    submit()
  }
}

const inputClass =
  'w-full rounded-lg border bg-background px-3 py-2 text-sm outline-none transition-[border-color,box-shadow] placeholder:text-muted-foreground/70 focus:border-primary focus:ring-3 focus:ring-primary/15'
const labelClass = 'mb-1.5 block text-xs font-medium text-muted-foreground'
const toolBtnClass =
  'inline-flex h-7 w-7 items-center justify-center rounded-md text-xs text-muted-foreground transition-colors hover:bg-muted hover:text-foreground'
</script>

<template>
  <form class="rounded-xl border border-border/80 bg-card p-5 shadow-xs" @submit.prevent="submit">
    <p v-if="replyTo" class="m-0 mb-3 flex items-center justify-between text-sm text-muted-foreground">
      <span>回复 <span class="font-medium text-foreground">@{{ replyTo.nickname }}</span></span>
      <button
        type="button"
        class="text-xs text-muted-foreground underline-offset-4 hover:text-primary hover:underline"
        @click="emit('cancel')"
      >取消回复</button>
    </p>

    <div class="sr-only" aria-hidden="true">
      <input
        v-model="fax"
        type="text"
        name="fax"
        tabindex="-1"
        autocomplete="new-password"
      >
    </div>

    <div class="grid gap-3 sm:grid-cols-3">
      <div>
        <label :class="labelClass" :for="`comment-nick-${replyTo?.id ?? 'root'}`">昵称 *</label>
        <input :id="`comment-nick-${replyTo?.id ?? 'root'}`" v-model="nickname" :class="inputClass" type="text" placeholder="怎么称呼你" maxlength="60">
      </div>
      <div>
        <label :class="labelClass" :for="`comment-email-${replyTo?.id ?? 'root'}`">邮箱 *（不公开）</label>
        <input :id="`comment-email-${replyTo?.id ?? 'root'}`" v-model="email" :class="inputClass" type="email" placeholder="用于头像与回复通知" maxlength="254">
      </div>
      <div>
        <label :class="labelClass" :for="`comment-site-${replyTo?.id ?? 'root'}`">网址（可选）</label>
        <input :id="`comment-site-${replyTo?.id ?? 'root'}`" v-model="website" :class="inputClass" type="url" placeholder="https://" maxlength="2048">
      </div>
    </div>

    <div class="mt-3">
      <div class="mb-1.5 flex flex-wrap items-center justify-between gap-2">
        <div class="inline-flex items-center rounded-lg border border-border/80 bg-muted/40 p-0.5 text-xs">
          <button
            type="button"
            class="rounded-md px-2.5 py-1 font-medium transition-colors"
            :class="mode === 'write' ? 'bg-background text-foreground shadow-2xs' : 'text-muted-foreground hover:text-foreground'"
            @click="switchMode('write')"
          >编辑</button>
          <button
            type="button"
            class="rounded-md px-2.5 py-1 font-medium transition-colors"
            :class="mode === 'preview' ? 'bg-background text-foreground shadow-2xs' : 'text-muted-foreground hover:text-foreground'"
            @click="switchMode('preview')"
          >预览</button>
        </div>

        <!-- Markdown 快捷工具栏 + 轻量 Emoji 面板 -->
        <div v-if="mode === 'write'" ref="emojiContainerRef" class="relative flex items-center gap-0.5">
          <button type="button" :class="toolBtnClass" title="加粗" aria-label="加粗" @click="applyMarkdown('bold')">
            <span class="font-bold">B</span>
          </button>
          <button type="button" :class="toolBtnClass" title="斜体" aria-label="斜体" @click="applyMarkdown('italic')">
            <span class="italic">I</span>
          </button>
          <button type="button" :class="toolBtnClass" title="行内代码" aria-label="行内代码" @click="applyMarkdown('code')">
            <svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <polyline points="16 18 22 12 16 6" /><polyline points="8 6 2 12 8 18" />
            </svg>
          </button>
          <button type="button" :class="toolBtnClass" title="代码块" aria-label="代码块" @click="applyMarkdown('codeblock')">
            <svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <rect width="18" height="18" x="3" y="3" rx="2" /><path d="m10 9-3 3 3 3" /><path d="m14 15 3-3-3-3" />
            </svg>
          </button>
          <button type="button" :class="toolBtnClass" title="引用" aria-label="引用" @click="applyMarkdown('quote')">
            <svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <path d="M16 3a2 2 0 0 0-2 2v6a2 2 0 0 0 2 2 1 1 0 0 1 1 1v1a2 2 0 0 1-2 2 1 1 0 0 0-1 1v2a1 1 0 0 0 1 1 6 6 0 0 0 6-6V5a2 2 0 0 0-2-2z" />
              <path d="M5 3a2 2 0 0 0-2 2v6a2 2 0 0 0 2 2 1 1 0 0 1 1 1v1a2 2 0 0 1-2 2 1 1 0 0 0-1 1v2a1 1 0 0 0 1 1 6 6 0 0 0 6-6V5a2 2 0 0 0-2-2z" />
            </svg>
          </button>
          <button type="button" :class="toolBtnClass" title="插入链接" aria-label="插入链接" @click="applyMarkdown('link')">
            <svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <path d="M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71" />
              <path d="M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71" />
            </svg>
          </button>
          <button
            type="button"
            :class="[toolBtnClass, emojiOpen ? 'bg-muted text-foreground' : '']"
            title="插入表情"
            aria-label="插入表情"
            :aria-expanded="emojiOpen"
            @click="emojiOpen = !emojiOpen"
          >
            <svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <circle cx="12" cy="12" r="10" /><path d="M8 14s1.5 2 4 2 4-2 4-2" /><line x1="9" x2="9.01" y1="9" y2="9" /><line x1="15" x2="15.01" y1="9" y2="9" />
            </svg>
          </button>

          <div
            v-if="emojiOpen"
            class="absolute right-0 top-8 z-20 grid w-56 grid-cols-8 gap-1 rounded-xl border border-border bg-card p-2 shadow-lg"
            role="listbox"
            aria-label="常用表情"
          >
            <button
              v-for="emoji in COMMENT_EMOJIS"
              :key="emoji"
              type="button"
              class="flex h-7 w-7 items-center justify-center rounded-md text-base transition-colors hover:bg-muted"
              @click="insertEmoji(emoji)"
            >{{ emoji }}</button>
          </div>
        </div>
      </div>

      <label class="sr-only" :for="`comment-content-${replyTo?.id ?? 'root'}`">评论内容 *</label>
      <textarea
        v-if="mode === 'write'"
        :id="`comment-content-${replyTo?.id ?? 'root'}`"
        ref="textareaRef"
        v-model="content"
        :class="[inputClass, 'min-h-28 resize-y']"
        placeholder="写下你的评论… 支持 Markdown"
        maxlength="2000"
        @keydown="onContentKeydown"
      />
      <div
        v-else
        class="min-h-28 rounded-lg border border-border/80 bg-muted/25 px-3.5 py-2.5 text-sm"
      >
        <p v-if="previewLoading" class="m-0 text-xs text-muted-foreground">正在渲染预览…</p>
        <p v-else-if="previewError" class="m-0 text-xs text-destructive">{{ previewError }}</p>
        <HighlightedContent v-else-if="previewHtml" class="comment-content" :html="previewHtml" />
        <p v-else class="m-0 text-xs text-muted-foreground">暂无预览内容</p>
      </div>
    </div>

    <div class="mt-3 flex flex-wrap items-center justify-between gap-2">
      <CaptchaWidget ref="captchaRef" v-model="captchaToken" scope="comment" />
      <div class="flex flex-wrap items-center gap-x-2.5 gap-y-1 text-xs tabular-nums text-muted-foreground">
        <span>支持 Markdown · ⌘/Ctrl+Enter 提交 · {{ contentLength }}/2000</span>
        <span v-if="isModerated" class="text-amber-700/90 dark:text-amber-400/90">· 提交后需博主审核</span>
      </div>
      <button
        type="submit"
        class="rounded-lg bg-primary px-4 py-2 text-sm font-medium text-primary-foreground shadow-xs transition-[opacity,transform] hover:opacity-90 active:scale-[0.98] disabled:cursor-not-allowed disabled:opacity-50"
        :disabled="submitting"
      >{{ submitting ? '提交中…' : '提交评论' }}</button>
    </div>

    <p v-if="errorMessage" class="m-0 mt-3 rounded-md bg-destructive/10 px-3 py-2 text-sm text-destructive">
      {{ errorMessage }}
    </p>
  </form>
</template>
