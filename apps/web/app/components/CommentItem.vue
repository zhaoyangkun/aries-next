<script setup lang="ts">
// 单条评论（含一级回复递归渲染）：支持精确时间（YYYY-MM-DD HH:mm）、锚点直达与高亮、
// 博主/置顶/审核中徽章、楼中楼「回复 @昵称」、点赞切换与长楼折叠。
import type { PublicComment, PublicCommentCreated, PublicCommentLike } from '~/composables/usePublicApi'
import { COLLAPSE_REPLY_THRESHOLD } from '~/utils/comments'

const props = defineProps<{
  comment: PublicComment
  /** 当前展开回复表单的评论 id（-1 表示无） */
  replyTargetId: number
  /** 当前浏览器已点赞的评论 ID 集合 */
  likedIds: Set<number>
  /** 通过 #comment-{id} 锚点高亮的评论 ID */
  highlightedId?: number | null
  /** 站点评论策略（透传给内联回复表单，closed 时隐藏回复按钮） */
  commentPolicy?: string
  /** 是否为本会话待审核预览项（禁用点赞/回复，展示「审核中」标记） */
  pendingPreview?: boolean
  /** 一级回复用小缩进 + 竖线，避免小屏层层缩进挤爆 */
  depth?: number
}>()

const emit = defineEmits<{
  reply: [comment: PublicComment]
  replied: [payload: { status: 'pending' | 'approved' | 'rejected' | 'spam', comment: PublicCommentCreated }]
  cancelReply: []
  likeChanged: [payload: { id: number, liked: boolean, likeCount: number }]
}>()

// 头像 URL 失效（Cravatar 不可达等）时退化为首字符占位
const avatarFailed = ref(false)
const showAvatarImage = computed(() => !!props.comment.avatar_url && !avatarFailed.value)

const isReplyTarget = computed(() => !props.pendingPreview && props.replyTargetId === props.comment.id)
const isHighlighted = computed(() => props.highlightedId === props.comment.id)
const canReply = computed(() => !props.pendingPreview && props.commentPolicy !== 'closed')

// 点赞本地状态：优先读取外部最新计数，切换走服务端去重接口
const localLikeCount = ref(props.comment.like_count)
watch(() => props.comment.like_count, (value) => {
  localLikeCount.value = value
})
const isLiked = computed(() => props.likedIds.has(props.comment.id))
const liking = ref(false)
const likePopped = ref(false)
let popTimer: ReturnType<typeof setTimeout> | null = null

async function toggleLike() {
  if (props.pendingPreview || liking.value) return
  liking.value = true
  const previous = { liked: isLiked.value, likeCount: localLikeCount.value }
  const optimistic = {
    liked: !previous.liked,
    likeCount: previous.liked ? Math.max(0, previous.likeCount - 1) : previous.likeCount + 1,
  }
  if (optimistic.liked) {
    likePopped.value = true
    if (popTimer) clearTimeout(popTimer)
    popTimer = setTimeout(() => {
      likePopped.value = false
    }, 320)
  }
  await runOptimisticUpdate({
    previous,
    optimistic,
    apply: (state) => {
      localLikeCount.value = state.likeCount
      emit('likeChanged', { id: props.comment.id, liked: state.liked, likeCount: state.likeCount })
    },
    commit: async () => {
      const res = await postPublicApi<PublicCommentLike>(`/comments/${props.comment.id}/like`)
      return { liked: res.liked, likeCount: res.like_count }
    },
  })
  liking.value = false
}

onBeforeUnmount(() => {
  if (popTimer) clearTimeout(popTimer)
})

// 复制评论直达锚点链接
const copied = ref(false)
async function copyPermalink() {
  if (typeof window === 'undefined' || props.pendingPreview) return
  const url = `${window.location.origin}${window.location.pathname}${window.location.search}#comment-${props.comment.id}`
  try {
    await navigator.clipboard.writeText(url)
    copied.value = true
    window.setTimeout(() => {
      copied.value = false
    }, 1800)
  }
  catch {
    // 剪贴板不可用时退化为仅更新 hash
    window.location.hash = `comment-${props.comment.id}`
  }
}

// 长楼回复默认折叠：若目标回复处于高亮或展开回复态，则自动展开整楼
const expandedReplies = ref(false)
const hasHiddenTarget = computed(() => {
  if (props.comment.children.length <= COLLAPSE_REPLY_THRESHOLD) return false
  return props.comment.children.slice(COLLAPSE_REPLY_THRESHOLD).some(
    child => child.id === props.highlightedId || child.id === props.replyTargetId,
  )
})
const showAllReplies = computed(() => expandedReplies.value || hasHiddenTarget.value)
const visibleChildren = computed(() =>
  showAllReplies.value
    ? props.comment.children
    : props.comment.children.slice(0, COLLAPSE_REPLY_THRESHOLD),
)
const hiddenRepliesCount = computed(() =>
  Math.max(0, props.comment.children.length - visibleChildren.value.length),
)
</script>

<template>
  <div
    :id="pendingPreview ? undefined : `comment-${comment.id}`"
    class="scroll-mt-24 rounded-xl transition-colors duration-500"
    :class="[
      depth ? 'mt-4 border-l-2 border-border/80 pl-3 sm:pl-4' : '',
      isHighlighted ? 'bg-primary/5 px-2.5 py-2 -mx-2.5 ring-2 ring-primary/30' : '',
    ]"
  >
    <div class="flex items-start gap-3">
      <img
        v-if="showAvatarImage"
        :src="comment.avatar_url!"
        :alt="`${comment.nickname} 的头像`"
        width="36"
        height="36"
        loading="lazy"
        class="h-9 w-9 shrink-0 rounded-full object-cover ring-1 ring-border/70"
        @error="avatarFailed = true"
      >
      <span
        v-else
        class="grid h-9 w-9 shrink-0 place-items-center rounded-full bg-muted text-sm font-semibold text-muted-foreground ring-1 ring-border/70"
        aria-hidden="true"
      >{{ comment.nickname.charAt(0) }}</span>

      <div class="min-w-0 flex-1">
        <div class="flex flex-wrap items-center gap-x-2 gap-y-1">
          <!-- 有 website 的访客昵称渲染为外链（Twikoo 行为）；nofollow ugc 声明用户生成内容，不传递权重 -->
          <a
            v-if="comment.website"
            :href="comment.website"
            target="_blank"
            rel="nofollow ugc noopener"
            class="text-sm font-medium text-foreground no-underline transition-colors hover:text-primary"
          >{{ comment.nickname }}</a>
          <span v-else class="text-sm font-medium">{{ comment.nickname }}</span>

          <span
            v-if="comment.is_admin"
            class="rounded-full bg-primary/10 px-2 py-0.5 text-[11px] font-medium text-primary"
          >博主</span>

          <span
            v-if="comment.is_pinned && !depth"
            class="inline-flex items-center gap-1 rounded-full bg-amber-500/15 px-2 py-0.5 text-[11px] font-medium text-amber-700 dark:text-amber-400"
          >
            <svg xmlns="http://www.w3.org/2000/svg" width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <path d="M12 17v5" /><path d="M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z" />
            </svg>
            置顶
          </span>

          <span
            v-if="pendingPreview"
            class="rounded-full bg-amber-500/15 px-2 py-0.5 text-[11px] font-medium text-amber-700 dark:text-amber-400"
          >审核中 · 仅你可见</span>

          <span
            v-if="comment.reply_to_nickname"
            class="text-xs text-muted-foreground"
          >
            回复 <span class="font-medium text-foreground/85">@{{ comment.reply_to_nickname }}</span>
          </span>

          <!-- 用确定性日期时间避免 SSR 与客户端渲染时刻不同导致 Hydration 不一致 -->
          <a
            v-if="!pendingPreview"
            :href="`#comment-${comment.id}`"
            class="text-xs tabular-nums text-muted-foreground no-underline transition-colors hover:text-primary"
            title="点击复制该评论链接"
            @click.prevent="copyPermalink"
          >
            <time :datetime="comment.created_at">{{ formatDateTime(comment.created_at) }}</time>
            <span v-if="copied" class="ml-1 text-primary">已复制</span>
          </a>
          <time
            v-else
            :datetime="comment.created_at"
            class="text-xs tabular-nums text-muted-foreground"
          >{{ formatDateTime(comment.created_at) }}</time>
        </div>

        <!-- 后端已渲染并消毒的 Markdown HTML；复用 HighlightedContent 获得公式/图表/代码高亮增强 -->
        <HighlightedContent class="comment-content" :html="comment.content_html" />

        <div v-if="!pendingPreview" class="mt-1.5 flex items-center gap-2">
          <button
            type="button"
            class="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-xs tabular-nums transition-colors disabled:opacity-60"
            :class="isLiked
              ? 'bg-primary/10 text-primary'
              : 'text-muted-foreground hover:bg-muted hover:text-primary'"
            :aria-pressed="isLiked"
            :aria-label="isLiked ? '取消点赞' : '点赞'"
            :disabled="liking"
            @click="toggleLike"
          >
            <svg
              xmlns="http://www.w3.org/2000/svg"
              width="12"
              height="12"
              viewBox="0 0 24 24"
              :fill="isLiked ? 'currentColor' : 'none'"
              stroke="currentColor"
              stroke-width="2"
              stroke-linecap="round"
              stroke-linejoin="round"
              :class="likePopped ? 'micro-pop' : ''"
              aria-hidden="true"
            >
              <path d="M7 10v12" /><path d="M15 5.88 14 10h5.83a2 2 0 0 1 1.92 2.56l-2.33 8A2 2 0 0 1 17.5 22H4a2 2 0 0 1-2-2v-8a2 2 0 0 1 2-2h2.76a2 2 0 0 0 1.79-1.11L12 2a3.13 3.13 0 0 1 3 3.88Z" />
            </svg>
            <span>{{ localLikeCount > 0 ? localLikeCount : '赞' }}</span>
          </button>

          <button
            v-if="canReply"
            type="button"
            class="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-xs text-muted-foreground transition-colors hover:bg-muted hover:text-primary"
            @click="emit('reply', comment)"
          >
            <svg xmlns="http://www.w3.org/2000/svg" width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <polyline points="9 17 4 12 9 7" />
              <path d="M20 18v-2a4 4 0 0 0-4-4H4" />
            </svg>
            {{ isReplyTarget ? '收起回复' : '回复' }}
          </button>
        </div>

        <CommentForm
          v-if="isReplyTarget"
          :reply-to="{ id: comment.id, nickname: comment.nickname }"
          :comment-policy="commentPolicy"
          class="mt-3"
          @submitted="emit('replied', $event)"
          @cancel="emit('cancelReply')"
        />
      </div>
    </div>

    <!-- 回复的回复已由后端平铺到同一根下，这里最多递归一级；超出阈值时支持展开 -->
    <CommentItem
      v-for="child in visibleChildren"
      :key="child.id"
      :comment="child"
      :reply-target-id="replyTargetId"
      :liked-ids="likedIds"
      :highlighted-id="highlightedId"
      :comment-policy="commentPolicy"
      :depth="(depth ?? 0) + 1"
      @reply="emit('reply', $event)"
      @replied="emit('replied', $event)"
      @cancel-reply="emit('cancelReply')"
      @like-changed="emit('likeChanged', $event)"
    />

    <button
      v-if="hiddenRepliesCount > 0"
      type="button"
      class="mt-3 ml-12 inline-flex items-center gap-1 text-xs font-medium text-primary/90 transition-colors hover:text-primary"
      @click="expandedReplies = true"
    >
      展开其余 {{ hiddenRepliesCount }} 条回复
    </button>
  </div>
</template>
