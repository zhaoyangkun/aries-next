<script setup lang="ts">
// 评论区（对标 Twikoo / Artalk / GitHub）：根评论分页列表（两级树）、总评论数、
// 最新/最早排序、站点评论策略感知、审核中会话预览、点赞状态持久化与锚点定位高亮。
import type { PublicComment, PublicCommentCreated, PublicCommentPage } from '~/composables/usePublicApi'
import {
  loadLikedCommentIds,
  loadPendingPreviews,
  parseCommentAnchorId,
  pruneApprovedPendingPreviews,
  saveLikedCommentIds,
  savePendingPreviews,
} from '~/utils/comments'

const props = defineProps<{
  targetType: 'article' | 'page' | 'journal'
  targetSlug: string
  /** 评论列表接口路径（不含 baseURL）；不传则跳过列表请求 */
  listPath?: string
}>()

const route = useRoute()
const router = useRouter()
const site = await useSite()

const commentPolicy = computed(() => site.value.comment_policy)
const commentsClosed = computed(() => commentPolicy.value === 'closed')

const page = computed(() => Math.max(1, Number(route.query.page) || 1))
const sortOrder = ref<'newest' | 'oldest'>(route.query.sort === 'oldest' ? 'oldest' : 'newest')

// 页面无列表接口时用 enabled 跳过请求（data 为 null），与普通条件请求同一语义
const listEnabled = computed(() => !!props.listPath)

const { data, status, refresh } = await usePublicApi<PublicCommentPage>(
  `comments-${props.targetType}-${props.targetSlug}`,
  () => props.listPath ?? '',
  { query: { page, sort: sortOrder }, watch: [page, sortOrder], enabled: listEnabled },
)

const totalCommentsCount = computed(() => data.value?.total_comments ?? data.value?.total ?? 0)

// 内联回复目标；-1 表示没有展开中的回复表单
const replyTargetId = ref(-1)

// 提交结果提示（待审核 / 已发布 / 垃圾 / 已拒绝），区分语义色调，可手动关闭
const notice = ref('')
const noticeTone = ref<'approved' | 'pending' | 'rejected' | 'spam'>('approved')

// 浏览器端状态：点赞集合、待审核本地预览、锚点高亮评论 ID
const likedIds = ref<Set<number>>(new Set())
const pendingPreviews = ref<PublicComment[]>([])
const highlightedId = ref<number | null>(null)
let highlightTimer: ReturnType<typeof setTimeout> | null = null

function syncPendingPreviews(approvedItems: PublicComment[]) {
  const pruned = pruneApprovedPendingPreviews(pendingPreviews.value, approvedItems)
  if (pruned.length !== pendingPreviews.value.length) {
    pendingPreviews.value = pruned
    savePendingPreviews(props.targetType, props.targetSlug, pruned)
  }
}

function focusAnchorComment(hash: string) {
  const targetId = parseCommentAnchorId(hash)
  if (!targetId) return
  highlightedId.value = targetId
  nextTick(() => {
    const el = document.getElementById(`comment-${targetId}`)
    el?.scrollIntoView({ behavior: 'smooth', block: 'center' })
  })
  if (highlightTimer) clearTimeout(highlightTimer)
  highlightTimer = setTimeout(() => {
    highlightedId.value = null
  }, 3500)
}

onMounted(() => {
  likedIds.value = loadLikedCommentIds()
  pendingPreviews.value = loadPendingPreviews(props.targetType, props.targetSlug)
  if (data.value?.items) {
    syncPendingPreviews(data.value.items)
  }
  if (window.location.hash) {
    focusAnchorComment(window.location.hash)
  }
  window.addEventListener('hashchange', onHashChange)
})

onBeforeUnmount(() => {
  if (typeof window !== 'undefined') {
    window.removeEventListener('hashchange', onHashChange)
  }
  if (highlightTimer) clearTimeout(highlightTimer)
})

function onHashChange() {
  focusAnchorComment(window.location.hash)
}

watch(() => data.value?.items, (items) => {
  if (items) syncPendingPreviews(items)
})

function setSort(next: 'newest' | 'oldest') {
  if (sortOrder.value === next) return
  sortOrder.value = next
  // 切换排序时回到第 1 页并保留 #comments 锚点，避免清空既有 hash 触发滚回页顶
  if (page.value !== 1) {
    router.replace({ query: { ...route.query, page: undefined }, hash: '#comments' })
  }
}

function handleReply(comment: PublicComment) {
  // 再点同一条的回复按钮时收起表单，否则切换到新目标
  replyTargetId.value = replyTargetId.value === comment.id ? -1 : comment.id
}

function handleLikeChanged(payload: { id: number, liked: boolean, likeCount: number }) {
  const next = new Set(likedIds.value)
  if (payload.liked) next.add(payload.id)
  else next.delete(payload.id)
  likedIds.value = next
  saveLikedCommentIds(next)
}

function dismissPendingPreview(id: number) {
  pendingPreviews.value = pendingPreviews.value.filter(item => item.id !== id)
  savePendingPreviews(props.targetType, props.targetSlug, pendingPreviews.value)
}

// 审核制：pending 的评论在本会话展示「审核中 · 仅你可见」预览项；approved 立即刷新列表；spam / rejected 明确提示拦截
function handleSubmitted(payload: { status: 'pending' | 'approved' | 'rejected' | 'spam', comment: PublicCommentCreated }) {
  noticeTone.value = payload.status
  if (payload.status === 'pending') {
    notice.value = '评论已提交，待博主审核通过后公开展示'
    const preview: PublicComment = {
      id: payload.comment.id,
      parent_id: payload.comment.parent_id,
      reply_to_nickname: payload.comment.reply_to_nickname,
      nickname: payload.comment.nickname,
      avatar_url: payload.comment.avatar_url,
      website: payload.comment.website,
      content_html: payload.comment.content_html,
      is_admin: payload.comment.is_admin,
      is_pinned: false,
      like_count: 0,
      created_at: payload.comment.created_at,
      children: [],
    }
    pendingPreviews.value = [preview, ...pendingPreviews.value.filter(item => item.id !== preview.id)]
    savePendingPreviews(props.targetType, props.targetSlug, pendingPreviews.value)
  }
  else if (payload.status === 'rejected') {
    notice.value = '评论未通过自动审核，未公开展示'
  }
  else if (payload.status === 'spam') {
    notice.value = '评论疑似垃圾内容，已转入垃圾箱待站长复核'
  }
  else {
    notice.value = '评论已发布'
    refresh()
  }
}

function handleReplied(payload: { status: 'pending' | 'approved' | 'rejected' | 'spam', comment: PublicCommentCreated }) {
  replyTargetId.value = -1
  handleSubmitted(payload)
}
</script>

<template>
  <!-- scroll-mt-24 避开吸顶导航栏，确保分页或锚点跳转至 #comments 时标题不被遮挡 -->
  <div id="comments" class="scroll-mt-24">
    <div class="flex flex-wrap items-center justify-between gap-3">
      <h2 class="m-0 text-lg font-semibold">
        评论<template v-if="totalCommentsCount > 0">（{{ totalCommentsCount }}）</template>
      </h2>

      <!-- 排序切换：置顶评论始终排在最前 -->
      <div
        v-if="listPath && totalCommentsCount > 1"
        class="inline-flex items-center rounded-lg border border-border/80 bg-muted/40 p-0.5 text-xs"
        role="group"
        aria-label="评论排序"
      >
        <button
          type="button"
          class="rounded-md px-2.5 py-1 font-medium transition-colors"
          :class="sortOrder === 'newest' ? 'bg-background text-foreground shadow-2xs' : 'text-muted-foreground hover:text-foreground'"
          :aria-pressed="sortOrder === 'newest'"
          @click="setSort('newest')"
        >最新</button>
        <button
          type="button"
          class="rounded-md px-2.5 py-1 font-medium transition-colors"
          :class="sortOrder === 'oldest' ? 'bg-background text-foreground shadow-2xs' : 'text-muted-foreground hover:text-foreground'"
          :aria-pressed="sortOrder === 'oldest'"
          @click="setSort('oldest')"
        >最早</button>
      </div>
    </div>

    <p
      v-if="notice"
      class="mt-4 flex items-center justify-between rounded-xl border px-4 py-2.5 text-sm"
      :class="
        noticeTone === 'approved'
          ? 'border-emerald-500/25 bg-emerald-500/10 text-emerald-700 dark:text-emerald-400'
          : noticeTone === 'pending'
            ? 'border-amber-500/25 bg-amber-500/10 text-amber-700 dark:text-amber-400'
            : 'border-destructive/30 bg-destructive/10 text-destructive'
      "
    >
      <span>{{ notice }}</span>
      <button
        type="button"
        class="ml-3 shrink-0 text-xs underline-offset-4 hover:underline"
        aria-label="关闭提示"
        @click="notice = ''"
      >知道了</button>
    </p>

    <!-- 全站关评时隐藏表单并给出明确提示，已公开的历史评论仍正常展示 -->
    <p
      v-if="commentsClosed"
      class="mt-5 mb-0 rounded-xl border border-border/80 bg-muted/35 px-4 py-3 text-sm text-muted-foreground"
    >
      全站评论当前已关闭，暂不接受新评论。
    </p>
    <CommentForm
      v-else
      class="mt-5"
      :target-type="targetType"
      :target-slug="targetSlug"
      :comment-policy="commentPolicy"
      @submitted="handleSubmitted"
    />

    <!-- 本会话提交但尚未过审的本地预览：避免访客提交后感觉「内容凭空消失」 -->
    <div v-if="pendingPreviews.length > 0" class="mt-6 space-y-3">
      <div
        v-for="preview in pendingPreviews"
        :key="`pending-${preview.id}`"
        class="relative rounded-xl border border-amber-500/30 bg-amber-500/5 p-4"
      >
        <button
          type="button"
          class="absolute right-3 top-3 text-xs text-muted-foreground transition-colors hover:text-foreground"
          aria-label="隐藏该预览"
          @click="dismissPendingPreview(preview.id)"
        >隐藏</button>
        <CommentItem
          :comment="preview"
          :reply-target-id="-1"
          :liked-ids="likedIds"
          pending-preview
        />
      </div>
    </div>

    <template v-if="listPath">
      <!-- 仅首屏无数据时展示骨架：翻页/切排序复用旧列表并降透明，防止列表高度骤缩把视口顶回页面上方 -->
      <div v-if="status === 'pending' && !data" class="mt-8 space-y-5" aria-hidden="true">
        <div v-for="i in 3" :key="i" class="flex items-start gap-3">
          <div class="h-9 w-9 shrink-0 animate-pulse rounded-full bg-muted" />
          <div class="flex-1 space-y-2">
            <div class="h-3 w-32 animate-pulse rounded bg-muted" />
            <div class="h-3 w-full animate-pulse rounded bg-muted" />
            <div class="h-3 w-2/3 animate-pulse rounded bg-muted" />
          </div>
        </div>
      </div>

      <!-- 空态用轻量行内文本：empty-articles 是页面级空态（min-h-64 居中），用于这里会在评论区与 footer 之间制造出大块空白 -->
      <p
        v-else-if="(!data || data.items.length === 0) && pendingPreviews.length === 0"
        class="mt-6 mb-0 text-sm text-muted-foreground"
      >
        还没有评论，来抢沙发～
      </p>

      <div
        v-else-if="data && data.items.length > 0"
        class="transition-opacity duration-150"
        :class="status === 'pending' ? 'pointer-events-none opacity-60' : ''"
        :aria-busy="status === 'pending'"
      >
        <ol class="mt-8 list-none divide-y divide-border border-t p-0">
          <li v-for="comment in data.items" :key="comment.id" class="py-6 first:pt-6 last:pb-0">
            <CommentItem
              :comment="comment"
              :reply-target-id="replyTargetId"
              :liked-ids="likedIds"
              :highlighted-id="highlightedId"
              :comment-policy="commentPolicy"
              @reply="handleReply"
              @replied="handleReplied"
              @cancel-reply="replyTargetId = -1"
              @like-changed="handleLikeChanged"
            />
          </li>
        </ol>
        <!-- 分页只作用于根评论（?page=N#comments）：锚定评论区顶部，避免离开评论区或回滚页顶 -->
        <AppPagination :page="data.page" :page-size="data.page_size" :total="data.total" hash="#comments" />
      </div>
    </template>
  </div>
</template>
