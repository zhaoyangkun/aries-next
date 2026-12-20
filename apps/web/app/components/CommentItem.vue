<script setup lang="ts">
// 单条评论（含一级回复递归渲染）：头像加载失败退化为昵称首字符圆块；
// 回复表单内联展开在该评论下方，事件透传给 CommentSection 统一处理。
// 有 website 的访客昵称渲染为 nofollow ugc 外链（对齐 Twikoo 行为）
import type { PublicComment } from '~/composables/usePublicApi'

const props = defineProps<{
  comment: PublicComment
  /** 当前展开回复表单的评论 id（-1 表示无） */
  replyTargetId: number
  /** 一级回复用小缩进 + 竖线，避免小屏层层缩进挤爆 */
  depth?: number
}>()

const emit = defineEmits<{
  reply: [comment: PublicComment]
  replied: [status: 'pending' | 'approved']
  cancelReply: []
}>()

// 头像 URL 失效（Cravatar 不可达等）时退化为首字符占位
const avatarFailed = ref(false)
const showAvatarImage = computed(() => !!props.comment.avatar_url && !avatarFailed.value)

const isReplyTarget = computed(() => props.replyTargetId === props.comment.id)
</script>

<template>
  <div :class="depth ? 'mt-4 border-l-2 pl-3 sm:pl-4' : ''">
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
        <div class="flex flex-wrap items-baseline gap-x-2 gap-y-1">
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
          <!-- 用确定性日期而非相对时间，避免 SSR 与客户端渲染时刻不同导致 hydration 不一致 -->
          <time :datetime="comment.created_at" class="text-xs tabular-nums text-muted-foreground">
            {{ formatDate(comment.created_at) }}
          </time>
        </div>

        <!-- 后端已渲染并消毒的 Markdown HTML；复用 HighlightedContent 获得公式/图表/代码高亮增强 -->
        <HighlightedContent class="comment-content" :html="comment.content_html" />

        <button
          type="button"
          class="mt-1.5 inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-xs text-muted-foreground transition-colors hover:bg-muted hover:text-primary"
          @click="emit('reply', comment)"
        >
          <svg xmlns="http://www.w3.org/2000/svg" width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <polyline points="9 17 4 12 9 7" />
            <path d="M20 18v-2a4 4 0 0 0-4-4H4" />
          </svg>
          回复
        </button>

        <CommentForm
          v-if="isReplyTarget"
          :reply-to="{ id: comment.id, nickname: comment.nickname }"
          class="mt-3"
          @submitted="emit('replied', $event)"
          @cancel="emit('cancelReply')"
        />
      </div>
    </div>

    <!-- 回复的回复已由后端平铺到同一根下，这里最多递归一级 -->
    <CommentItem
      v-for="child in comment.children"
      :key="child.id"
      :comment="child"
      :reply-target-id="replyTargetId"
      :depth="(depth ?? 0) + 1"
      @reply="emit('reply', $event)"
      @replied="emit('replied', $event)"
      @cancel-reply="emit('cancelReply')"
    />
  </div>
</template>
