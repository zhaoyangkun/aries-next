<script setup lang="ts">
/** 评论管理页：状态计数角标、多维筛选、批量治理、误判纠偏、置顶与带预览的管理员回复。 */
import { computed, onMounted, ref, watch } from 'vue'
import dayjs from 'dayjs'
import {
  BanIcon,
  CheckIcon,
  CornerDownRightIcon,
  EllipsisIcon,
  ExternalLinkIcon,
  EyeIcon,
  GlobeIcon,
  MessageSquareIcon,
  PinIcon,
  PinOffIcon,
  ReplyIcon,
  SearchIcon,
  ShieldAlertIcon,
  SparklesIcon,
  ThumbsUpIcon,
  Trash2Icon,
  Undo2Icon,
  XIcon,
} from '@lucide/vue'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardFooter, CardHeader } from '@/components/ui/card'
import { Checkbox } from '@/components/ui/checkbox'
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { Skeleton } from '@/components/ui/skeleton'
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { Textarea } from '@/components/ui/textarea'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { AppDataTablePagination } from '@/shared/components/data-table'
import AppConfirmDialog from '@/shared/components/AppConfirmDialog.vue'
import AppEmptyState from '@/shared/components/AppEmptyState.vue'
import { BasicPage } from '@/components/global-layout'
import {
  commentsApi,
  type Comment,
  type CommentAiRisk,
  type CommentStatus,
  type CommentStatusCounts,
  type CommentTargetType,
} from '@/modules/comments/api/comments'
import {
  actionsForComment,
  commentPublicAnchorUrl,
  commentTargetAdminRoute,
  formatCommentTarget,
  isRootComment,
} from '@/modules/comments/utils/comment-helpers'
import { usePublicSiteUrl } from '@/composables/use-public-site-url'
import { getApiError } from '@/shared/api/client'
import { toast } from 'vue-sonner'
import { useDebouncedWatch } from '@/composables/use-debounced-watch'

type StatusFilter = 'all' | CommentStatus
type TargetTypeFilter = 'all' | CommentTargetType
type AiRiskFilter = 'all' | CommentAiRisk

// 支持查询参数直达：Dashboard「去处理」按钮 → /comments?status=pending
const route = useRoute()
const publicSiteUrl = usePublicSiteUrl()
function statusFromQuery(): StatusFilter {
  const value = route.query.status
  if (value === 'pending' || value === 'approved' || value === 'rejected' || value === 'spam' || value === 'recycled')
    return value
  return 'all'
}

const status = ref<StatusFilter>(statusFromQuery())
const targetType = ref<TargetTypeFilter>('all')
const aiRisk = ref<AiRiskFilter>('all')
const keyword = ref('')
const page = ref(1)
const pageSize = ref(20)
const comments = ref<Comment[]>([])
const total = ref(0)
const counts = ref<CommentStatusCounts>({
  all: 0,
  pending: 0,
  approved: 0,
  rejected: 0,
  spam: 0,
  recycled: 0,
})
const loading = ref(true)
const error = ref('')

// 头像加载失败降级集合（避免单条头像不可达导致整页反复闪烁）
const failedAvatars = ref<Set<number>>(new Set())

// 批量勾选状态
const selectedIds = ref<Set<number>>(new Set())
const batchBusy = ref(false)

// 详情 Dialog
const detailOpen = ref(false)
const detailComment = ref<Comment | null>(null)

// 回复 Dialog（带 Markdown 预览 + 待审评论联动通过）
const replyOpen = ref(false)
const replyComment = ref<Comment | null>(null)
const replyContent = ref('')
const replyApproveParent = ref(true)
const replyTab = ref<'write' | 'preview'>('write')
const replyPreviewHtml = ref('')
const replyPreviewSource = ref('')
const replyPreviewLoading = ref(false)
const replyError = ref('')
const replying = ref(false)

// 审核备注 Dialog（单条或批量拒绝 / 标垃圾时可选填写原因）
const reasonDialogOpen = ref(false)
const reasonTargetStatus = ref<'rejected' | 'spam'>('rejected')
const reasonTargetIds = ref<number[]>([])
const reasonText = ref('')
const reasonSubmitting = ref(false)

// 删除确认（单条永久删除 / 批量永久删除 / 一键清空垃圾或回收站）
const deleteConfirmOpen = ref(false)
const pendingDelete = ref<Comment | null>(null)
const deleting = ref(false)

const batchDeleteConfirmOpen = ref(false)
const purgeConfirmOpen = ref(false)
const purgeTarget = ref<'spam' | 'recycled'>('recycled')
const purging = ref(false)

const statusMeta: Record<CommentStatus, { label: string, variant: 'default' | 'secondary' | 'destructive' | 'outline' | 'success' | 'warning' | 'info' }> = {
  pending: { label: '待审核', variant: 'warning' },
  approved: { label: '已通过', variant: 'success' },
  rejected: { label: '已拒绝', variant: 'outline' },
  spam: { label: '垃圾评论', variant: 'destructive' },
  recycled: { label: '回收站', variant: 'outline' },
}

// AI 审核风险等级展示：复用语义色变量。
const aiRiskMeta: Record<CommentAiRisk, { label: string, badgeClass: string }> = {
  safe: { label: '安全', badgeClass: 'border-transparent bg-success/15 text-success' },
  suspicious: { label: '可疑', badgeClass: 'border-transparent bg-warning/15 text-warning' },
  spam: { label: '疑似垃圾', badgeClass: 'border-transparent bg-destructive/15 text-destructive' },
}

const statusTabs: Array<{ value: StatusFilter, label: string, countKey: keyof CommentStatusCounts }> = [
  { value: 'all', label: '全部', countKey: 'all' },
  { value: 'pending', label: '待审核', countKey: 'pending' },
  { value: 'approved', label: '已通过', countKey: 'approved' },
  { value: 'rejected', label: '已拒绝', countKey: 'rejected' },
  { value: 'spam', label: '垃圾', countKey: 'spam' },
  { value: 'recycled', label: '回收站', countKey: 'recycled' },
]

async function loadComments() {
  loading.value = true
  error.value = ''
  selectedIds.value = new Set()
  try {
    const result = await commentsApi.list({
      page: page.value,
      page_size: pageSize.value,
      status: status.value === 'all' ? undefined : status.value,
      target_type: targetType.value === 'all' ? undefined : targetType.value,
      ai_risk: aiRisk.value === 'all' ? undefined : aiRisk.value,
      keyword: keyword.value.trim() || undefined,
    })
    comments.value = result.items
    total.value = result.total
    counts.value = result.counts
    // 若详情弹窗处于打开状态，同步更新展示中的条目
    if (detailComment.value) {
      const updated = result.items.find(item => item.id === detailComment.value?.id)
      if (updated) detailComment.value = updated
    }
  }
  catch (e) {
    error.value = getApiError(e, '加载评论失败')
  }
  finally {
    loading.value = false
  }
}

function reloadFromFirstPage() {
  const needPageReset = page.value !== 1
  page.value = 1
  if (!needPageReset)
    loadComments()
}

function handleFilterChange(next: string | number) {
  status.value = next as StatusFilter
  reloadFromFirstPage()
}

function handleTargetTypeChange(next: unknown) {
  targetType.value = (next ? String(next) : 'all') as TargetTypeFilter
  reloadFromFirstPage()
}

function handleAiRiskChange(next: unknown) {
  aiRisk.value = (next ? String(next) : 'all') as AiRiskFilter
  reloadFromFirstPage()
}

useDebouncedWatch(keyword, () => {
  reloadFromFirstPage()
}, 300)

// 翻页与每页数量变化时重新请求；pageSize 变化且不在第一页时先回到第一页（由 page 变化触发加载）。
watch([page, pageSize], ([currentPage, currentSize], [_previousPage, previousSize]) => {
  if (currentSize !== previousSize && currentPage !== 1) {
    page.value = 1
    return
  }
  loadComments()
})

onMounted(loadComments)

// 批量选择辅助
const allChecked = computed(() =>
  comments.value.length > 0 && comments.value.every(item => selectedIds.value.has(item.id)),
)
const someChecked = computed(() =>
  selectedIds.value.size > 0 && !allChecked.value,
)
const selectedComments = computed(() =>
  comments.value.filter(item => selectedIds.value.has(item.id)),
)
const hasSelectedRecycled = computed(() =>
  selectedComments.value.some(item => item.status === 'recycled'),
)
const hasSelectedNonRecycled = computed(() =>
  selectedComments.value.some(item => item.status !== 'recycled'),
)

function toggleSelectAll(checked: boolean | 'indeterminate') {
  if (checked === true) {
    selectedIds.value = new Set(comments.value.map(item => item.id))
  }
  else {
    selectedIds.value = new Set()
  }
}

function toggleRowSelect(id: number, checked: boolean | 'indeterminate') {
  const next = new Set(selectedIds.value)
  if (checked === true) next.add(id)
  else next.delete(id)
  selectedIds.value = next
}

function formatTime(value: string | null | undefined) {
  if (!value) return '-'
  const parsed = dayjs(value)
  return parsed.isValid() ? parsed.format('YYYY-MM-DD HH:mm') : '-'
}

function markAvatarFailed(id: number) {
  const next = new Set(failedAvatars.value)
  next.add(id)
  failedAvatars.value = next
}

function showAvatar(comment: Comment) {
  return Boolean(comment.avatar_url) && !failedAvatars.value.has(comment.id)
}

function openDetail(comment: Comment) {
  detailComment.value = comment
  detailOpen.value = true
}

function openReply(comment: Comment) {
  replyComment.value = comment
  replyContent.value = ''
  replyApproveParent.value = comment.status === 'pending'
  replyTab.value = 'write'
  replyPreviewHtml.value = ''
  replyPreviewSource.value = ''
  replyError.value = ''
  replyOpen.value = true
}

function handleReplyOpenChange(open: boolean) {
  if (!replying.value)
    replyOpen.value = open
}

async function switchReplyTab(next: 'write' | 'preview') {
  replyTab.value = next
  if (next !== 'preview') return
  const trimmed = replyContent.value.trim()
  if (!trimmed) {
    replyPreviewHtml.value = ''
    replyPreviewSource.value = ''
    return
  }
  if (trimmed === replyPreviewSource.value && replyPreviewHtml.value) return
  replyPreviewLoading.value = true
  try {
    const res = await commentsApi.preview(trimmed)
    replyPreviewHtml.value = res.html
    replyPreviewSource.value = trimmed
  }
  catch (e) {
    replyError.value = getApiError(e, '渲染预览失败')
  }
  finally {
    replyPreviewLoading.value = false
  }
}

async function handleReply() {
  if (!replyComment.value)
    return
  const content = replyContent.value.trim()
  if (content.length < 1 || content.length > 2000) {
    replyError.value = '回复内容需在 1–2000 字之间'
    return
  }
  replying.value = true
  replyError.value = ''
  try {
    const approveParent = replyComment.value.status === 'pending' && replyApproveParent.value
    await commentsApi.reply(replyComment.value.id, content, approveParent)
    replyOpen.value = false
    detailOpen.value = false
    toast.success(approveParent ? '已通过原评论并发布回复' : '回复已发布')
    await loadComments()
  }
  catch (e) {
    replyError.value = getApiError(e, '回复失败')
  }
  finally {
    replying.value = false
  }
}

async function handleStatusChange(comment: Comment, next: CommentStatus, reason?: string) {
  try {
    await commentsApi.changeStatus(comment.id, next, reason)
    toast.success('审核状态已更新')
    await loadComments()
  }
  catch (e) {
    toast.error(getApiError(e, '审核操作失败'))
  }
}

async function handleTogglePin(comment: Comment) {
  try {
    const nextPinned = !comment.is_pinned
    await commentsApi.pin(comment.id, nextPinned)
    toast.success(nextPinned ? '评论已置顶' : '已取消置顶')
    await loadComments()
  }
  catch (e) {
    toast.error(getApiError(e, '置顶操作失败'))
  }
}

// 拒绝 / 标记垃圾弹窗：支持单条与批量，审核备注可选
function openReasonDialog(ids: number[], nextStatus: 'rejected' | 'spam') {
  reasonTargetIds.value = ids
  reasonTargetStatus.value = nextStatus
  reasonText.value = ''
  reasonDialogOpen.value = true
}

async function submitReasonDialog() {
  if (reasonTargetIds.value.length === 0 || reasonSubmitting.value) return
  reasonSubmitting.value = true
  const reason = reasonText.value.trim() || undefined
  try {
    if (reasonTargetIds.value.length === 1) {
      await commentsApi.changeStatus(reasonTargetIds.value[0]!, reasonTargetStatus.value, reason)
      toast.success(reasonTargetStatus.value === 'spam' ? '已标记为垃圾评论' : '已拒绝该评论')
    }
    else {
      const res = await commentsApi.batchChangeStatus(reasonTargetIds.value, reasonTargetStatus.value, reason)
      toast.success(
        res.skipped > 0
          ? `已处理 ${res.affected} 条，跳过 ${res.skipped} 条不适用状态`
          : `已批量处理 ${res.affected} 条评论`,
      )
    }
    reasonDialogOpen.value = false
    await loadComments()
  }
  catch (e) {
    toast.error(getApiError(e, '操作失败'))
  }
  finally {
    reasonSubmitting.value = false
  }
}

async function handleBatchStatus(nextStatus: CommentStatus) {
  const ids = [...selectedIds.value]
  if (ids.length === 0 || batchBusy.value) return
  if (nextStatus === 'rejected' || nextStatus === 'spam') {
    openReasonDialog(ids, nextStatus)
    return
  }
  batchBusy.value = true
  try {
    const res = await commentsApi.batchChangeStatus(ids, nextStatus)
    toast.success(
      res.skipped > 0
        ? `已处理 ${res.affected} 条，跳过 ${res.skipped} 条不适用状态`
        : `已批量处理 ${res.affected} 条评论`,
    )
    await loadComments()
  }
  catch (e) {
    toast.error(getApiError(e, '批量操作失败'))
  }
  finally {
    batchBusy.value = false
  }
}

async function handleBatchDelete() {
  const ids = [...selectedIds.value]
  if (ids.length === 0 || batchBusy.value) return
  batchBusy.value = true
  try {
    const res = await commentsApi.batchDelete(ids)
    batchDeleteConfirmOpen.value = false
    toast.success(
      res.skipped > 0
        ? `已永久删除 ${res.affected} 条，跳过 ${res.skipped} 条非回收站评论`
        : `已永久删除 ${res.affected} 条评论`,
    )
    await loadComments()
  }
  catch (e) {
    toast.error(getApiError(e, '批量删除失败'))
  }
  finally {
    batchBusy.value = false
  }
}

function requestPurge(target: 'spam' | 'recycled') {
  purgeTarget.value = target
  purgeConfirmOpen.value = true
}

async function handlePurge() {
  if (purging.value) return
  purging.value = true
  try {
    const res = await commentsApi.purge(purgeTarget.value)
    purgeConfirmOpen.value = false
    toast.success(`已清空 ${res.deleted} 条${purgeTarget.value === 'spam' ? '垃圾评论' : '回收站评论'}`)
    await loadComments()
  }
  catch (e) {
    toast.error(getApiError(e, '清空失败'))
  }
  finally {
    purging.value = false
  }
}

function confirmDelete(comment: Comment) {
  pendingDelete.value = comment
  deleteConfirmOpen.value = true
}

async function handleDelete() {
  if (!pendingDelete.value)
    return
  deleting.value = true
  try {
    await commentsApi.remove(pendingDelete.value.id)
    deleteConfirmOpen.value = false
    pendingDelete.value = null
    toast.success('评论已永久删除')
    await loadComments()
  }
  catch (e) {
    toast.error(getApiError(e, '删除失败'))
  }
  finally {
    deleting.value = false
  }
}

const hasFilter = computed(
  () =>
    status.value !== 'all'
    || targetType.value !== 'all'
    || aiRisk.value !== 'all'
    || Boolean(keyword.value.trim()),
)

function authorInitial(name: string) {
  const trimmed = name.trim()
  return trimmed ? trimmed.slice(0, 1).toUpperCase() : '?'
}

function rowAccentClass(comment: Comment) {
  if (comment.is_pinned) return 'border-l-2 border-l-primary'
  if (comment.status === 'pending') return 'border-l-2 border-l-warning'
  if (comment.status === 'spam') return 'border-l-2 border-l-destructive'
  return ''
}

function formatHost(url: string) {
  try {
    return new URL(url).host
  }
  catch {
    return url
  }
}
</script>

<template>
  <BasicPage title="评论管理" description="审核访客评论、置顶精选、批量治理与管理员回复。" sticky>
    <template #actions>
      <Button
        v-if="status === 'spam' && counts.spam > 0"
        variant="destructive"
        size="sm"
        @click="requestPurge('spam')"
      >
        <Trash2Icon class="size-3.5" />
        清空垃圾评论（{{ counts.spam }}）
      </Button>
      <Button
        v-else-if="status === 'recycled' && counts.recycled > 0"
        variant="destructive"
        size="sm"
        @click="requestPurge('recycled')"
      >
        <Trash2Icon class="size-3.5" />
        清空回收站（{{ counts.recycled }}）
      </Button>
    </template>

    <Card class="gap-0 overflow-hidden py-0 shadow-2xs">
      <CardHeader class="flex flex-col gap-3 border-b p-3 sm:p-4">
        <!-- 状态 Tabs + 实时数量角标 -->
        <Tabs :model-value="status" class="w-full overflow-x-auto" @update:model-value="handleFilterChange">
          <TabsList class="w-full justify-start sm:w-auto">
            <TabsTrigger
              v-for="tab in statusTabs"
              :key="tab.value"
              :value="tab.value"
              class="gap-1.5"
            >
              <span>{{ tab.label }}</span>
              <span
                class="rounded-full px-1.5 py-0.25 text-[11px] leading-4 tabular-nums"
                :class="tab.value === 'pending' && counts.pending > 0
                  ? 'bg-warning/20 text-warning font-semibold'
                  : 'bg-muted-foreground/15 text-muted-foreground'"
              >
                {{ counts[tab.countKey] }}
              </span>
            </TabsTrigger>
          </TabsList>
        </Tabs>

        <!-- 搜索 + 多维筛选 -->
        <div class="flex flex-wrap items-center gap-2.5">
          <div class="relative min-w-52 flex-1 sm:max-w-xs">
            <SearchIcon class="absolute left-2.5 top-1/2 size-4 -translate-y-1/2 text-muted-foreground" />
            <Input
              v-model="keyword"
              placeholder="搜索内容、评论者或邮箱"
              class="h-9 pl-8 text-sm"
              @keyup.enter="reloadFromFirstPage"
            />
          </div>

          <Select :model-value="targetType" @update:model-value="handleTargetTypeChange">
            <SelectTrigger class="h-9 w-32 text-xs">
              <SelectValue placeholder="目标类型" />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="all">全部类型</SelectItem>
              <SelectItem value="article">文章评论</SelectItem>
              <SelectItem value="page">页面评论</SelectItem>
            </SelectContent>
          </Select>

          <Select :model-value="aiRisk" @update:model-value="handleAiRiskChange">
            <SelectTrigger class="h-9 w-32 text-xs">
              <SelectValue placeholder="AI 风险" />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="all">全部风险</SelectItem>
              <SelectItem value="safe">AI · 安全</SelectItem>
              <SelectItem value="suspicious">AI · 可疑</SelectItem>
              <SelectItem value="spam">AI · 疑似垃圾</SelectItem>
            </SelectContent>
          </Select>

          <div v-if="comments.length > 0" class="ml-auto flex items-center gap-2 text-xs text-muted-foreground">
            <Checkbox
              id="select-all-comments"
              :model-value="allChecked ? true : someChecked ? 'indeterminate' : false"
              @update:model-value="toggleSelectAll"
            />
            <Label for="select-all-comments" class="cursor-pointer text-xs font-normal text-muted-foreground">
              全选本页
            </Label>
          </div>
        </div>

        <!-- 批量操作工具条 -->
        <div
          v-if="selectedIds.size > 0"
          class="flex flex-wrap items-center gap-2 rounded-lg border border-primary/25 bg-primary/5 px-3 py-2 text-xs"
        >
          <span class="font-medium text-foreground">已选 {{ selectedIds.size }} 条</span>
          <div class="flex flex-wrap items-center gap-1.5">
            <Button size="sm" variant="outline" class="h-7 text-xs" :disabled="batchBusy" @click="handleBatchStatus('approved')">
              <CheckIcon class="size-3.5 text-success" />
              批量通过
            </Button>
            <Button
              v-if="hasSelectedNonRecycled"
              size="sm"
              variant="outline"
              class="h-7 text-xs"
              :disabled="batchBusy"
              @click="handleBatchStatus('rejected')"
            >
              <BanIcon class="size-3.5" />
              批量拒绝
            </Button>
            <Button
              v-if="hasSelectedNonRecycled"
              size="sm"
              variant="outline"
              class="h-7 text-xs"
              :disabled="batchBusy"
              @click="handleBatchStatus('spam')"
            >
              <ShieldAlertIcon class="size-3.5 text-destructive" />
              批量标垃圾
            </Button>
            <Button
              v-if="hasSelectedNonRecycled"
              size="sm"
              variant="outline"
              class="h-7 text-xs"
              :disabled="batchBusy"
              @click="handleBatchStatus('recycled')"
            >
              <Trash2Icon class="size-3.5" />
              移入回收站
            </Button>
            <Button
              v-if="hasSelectedRecycled"
              size="sm"
              variant="destructive"
              class="h-7 text-xs"
              :disabled="batchBusy"
              @click="batchDeleteConfirmOpen = true"
            >
              <Trash2Icon class="size-3.5" />
              永久删除
            </Button>
          </div>
          <Button
            size="sm"
            variant="ghost"
            class="ml-auto h-7 px-2 text-xs text-muted-foreground"
            @click="selectedIds = new Set()"
          >
            <XIcon class="size-3.5" />
            取消选择
          </Button>
        </div>
      </CardHeader>

      <CardContent class="p-0">
        <p v-if="error" class="border-b px-4 py-3 text-sm text-destructive">{{ error }}</p>

        <div v-if="loading" class="space-y-2.5 p-4">
          <Skeleton v-for="index in 5" :key="index" class="h-20 w-full rounded-lg" />
        </div>

        <AppEmptyState
          v-else-if="comments.length === 0"
          :icon="MessageSquareIcon"
          :title="hasFilter ? '没有匹配的评论' : '还没有评论'"
          :description="hasFilter ? '尝试修改关键词、目标类型或状态筛选。' : '访客在文章或页面下提交评论后会出现在这里。'"
        />

        <ul v-else class="divide-y divide-border/70">
          <li
            v-for="comment in comments"
            :key="comment.id"
            class="flex items-start gap-3 px-4 py-3.5 transition-colors hover:bg-muted/40"
            :class="[
              rowAccentClass(comment),
              selectedIds.has(comment.id) ? 'bg-primary/5' : '',
            ]"
          >
            <Checkbox
              class="mt-2"
              :model-value="selectedIds.has(comment.id)"
              :aria-label="`选择评论 #${comment.id}`"
              @update:model-value="toggleRowSelect(comment.id, $event)"
            />

            <img
              v-if="showAvatar(comment)"
              :src="comment.avatar_url!"
              :alt="comment.author_name"
              width="34"
              height="34"
              loading="lazy"
              class="mt-0.5 size-8.5 shrink-0 rounded-full border border-border object-cover"
              @error="markAvatarFailed(comment.id)"
            >
            <span
              v-else
              class="mt-0.5 flex size-8.5 shrink-0 items-center justify-center rounded-full border text-xs font-semibold"
              :class="comment.is_admin_reply
                ? 'border-primary/25 bg-primary/10 text-primary'
                : comment.status === 'pending'
                  ? 'border-warning/25 bg-warning/10 text-warning'
                  : 'border-border bg-muted text-muted-foreground'"
            >
              {{ authorInitial(comment.author_name) }}
            </span>

            <div class="min-w-0 flex-1">
              <div class="flex flex-wrap items-center gap-1.5">
                <a
                  v-if="comment.author_url"
                  :href="comment.author_url"
                  target="_blank"
                  rel="noopener noreferrer"
                  class="inline-flex items-center gap-1 text-sm font-medium text-foreground hover:text-primary hover:underline"
                >
                  {{ comment.author_name }}
                  <ExternalLinkIcon class="size-3 text-muted-foreground" />
                </a>
                <span v-else class="text-sm font-medium">{{ comment.author_name }}</span>

                <Badge :variant="statusMeta[comment.status as CommentStatus].variant">
                  <span v-if="comment.status === 'approved'" class="mr-1 size-1.5 rounded-full bg-current" />
                  {{ statusMeta[comment.status as CommentStatus].label }}
                </Badge>

                <Badge v-if="comment.is_pinned" variant="outline" class="gap-1 border-primary/35 bg-primary/10 text-primary">
                  <PinIcon class="size-3" />
                  置顶
                </Badge>

                <Badge v-if="comment.is_admin_reply" variant="outline">管理员回复</Badge>

                <Tooltip v-if="comment.ai_risk">
                  <TooltipTrigger as-child>
                    <Badge :class="aiRiskMeta[comment.ai_risk as CommentAiRisk].badgeClass" class="cursor-help gap-1">
                      <SparklesIcon class="size-3" />
                      {{ aiRiskMeta[comment.ai_risk as CommentAiRisk].label }}
                    </Badge>
                  </TooltipTrigger>
                  <TooltipContent class="max-w-xs">
                    <p class="font-medium">
                      AI 审核：{{ aiRiskMeta[comment.ai_risk as CommentAiRisk].label }}
                      <template v-if="comment.ai_confidence != null">
                        （{{ Math.round(comment.ai_confidence * 100) }}%）
                      </template>
                    </p>
                    <p v-if="comment.ai_reason" class="mt-1 text-xs opacity-90">{{ comment.ai_reason }}</p>
                  </TooltipContent>
                </Tooltip>

                <span
                  v-if="comment.like_count > 0"
                  class="inline-flex items-center gap-1 rounded-full bg-muted px-1.5 py-0.5 text-[11px] tabular-nums text-muted-foreground"
                >
                  <ThumbsUpIcon class="size-2.5" />
                  {{ comment.like_count }}
                </span>

                <span class="text-xs tabular-nums text-muted-foreground">{{ formatTime(comment.created_at) }}</span>
              </div>

              <!-- 父评论上下文引用条：审核回复时无需翻找上下文 -->
              <div
                v-if="comment.parent_author_name"
                class="mt-1.5 flex items-start gap-1.5 rounded-md border-l-2 border-border bg-muted/40 px-2.5 py-1 text-xs text-muted-foreground"
              >
                <CornerDownRightIcon class="mt-0.5 size-3 shrink-0" />
                <span class="line-clamp-1">
                  回复 <strong class="font-medium text-foreground/85">@{{ comment.parent_author_name }}</strong>
                  <template v-if="comment.parent_content_snippet">：{{ comment.parent_content_snippet }}</template>
                </span>
              </div>

              <p class="mt-1.5 line-clamp-2 text-sm text-foreground/85">
                {{ comment.content_markdown }}
              </p>

              <div class="mt-1.5 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted-foreground">
                <span v-if="comment.author_email" class="font-mono">{{ comment.author_email }}</span>

                <a
                  v-if="comment.author_url"
                  :href="comment.author_url"
                  target="_blank"
                  rel="noopener noreferrer"
                  class="inline-flex items-center gap-1 hover:text-primary hover:underline"
                >
                  <GlobeIcon class="size-3" />
                  {{ formatHost(comment.author_url) }}
                </a>

                <RouterLink
                  v-if="commentTargetAdminRoute(comment)"
                  :to="commentTargetAdminRoute(comment)!"
                  class="inline-flex max-w-64 items-center truncate hover:text-primary hover:underline"
                >
                  {{ formatCommentTarget(comment) }}
                </RouterLink>
                <span v-else>{{ formatCommentTarget(comment) }}</span>

                <a
                  v-if="commentPublicAnchorUrl(comment, publicSiteUrl) && comment.status === 'approved'"
                  :href="commentPublicAnchorUrl(comment, publicSiteUrl)!"
                  target="_blank"
                  rel="noopener noreferrer"
                  class="inline-flex items-center gap-0.5 text-primary/85 hover:text-primary hover:underline"
                >
                  前台定位
                  <ExternalLinkIcon class="size-3" />
                </a>

                <span v-if="comment.moderation_reason" class="text-amber-700 dark:text-amber-400">
                  备注：{{ comment.moderation_reason }}
                </span>
              </div>
            </div>

            <div class="flex shrink-0 items-center gap-0.5">
              <!-- 待审、已拒绝或误判垃圾：一键通过 -->
              <Tooltip v-if="comment.status === 'pending' || comment.status === 'spam' || comment.status === 'rejected'">
                <TooltipTrigger as-child>
                  <Button
                    variant="ghost"
                    size="icon-sm"
                    class="text-success hover:bg-success/10 hover:text-success"
                    :aria-label="`通过评论：${comment.author_name}`"
                    @click="handleStatusChange(comment, 'approved')"
                  >
                    <CheckIcon :stroke-width="1.75" />
                  </Button>
                </TooltipTrigger>
                <TooltipContent>{{ comment.status === 'pending' ? '通过' : '恢复为已通过' }}</TooltipContent>
              </Tooltip>

              <Tooltip v-if="comment.status === 'pending'">
                <TooltipTrigger as-child>
                  <Button
                    variant="ghost"
                    size="icon-sm"
                    class="text-muted-foreground hover:bg-destructive/10 hover:text-destructive"
                    :aria-label="`拒绝评论：${comment.author_name}`"
                    @click="openReasonDialog([comment.id], 'rejected')"
                  >
                    <BanIcon :stroke-width="1.75" />
                  </Button>
                </TooltipTrigger>
                <TooltipContent>拒绝</TooltipContent>
              </Tooltip>

              <!-- 根评论置顶切换 -->
              <Tooltip v-if="isRootComment(comment) && comment.status === 'approved'">
                <TooltipTrigger as-child>
                  <Button
                    variant="ghost"
                    size="icon-sm"
                    :class="comment.is_pinned ? 'text-primary' : 'text-muted-foreground'"
                    :aria-label="comment.is_pinned ? '取消置顶' : '置顶评论'"
                    @click="handleTogglePin(comment)"
                  >
                    <PinOffIcon v-if="comment.is_pinned" :stroke-width="1.75" />
                    <PinIcon v-else :stroke-width="1.75" />
                  </Button>
                </TooltipTrigger>
                <TooltipContent>{{ comment.is_pinned ? '取消置顶' : '置顶评论' }}</TooltipContent>
              </Tooltip>

              <Tooltip>
                <TooltipTrigger as-child>
                  <Button
                    variant="ghost"
                    size="icon-sm"
                    :aria-label="`回复评论：${comment.author_name}`"
                    @click="openReply(comment)"
                  >
                    <ReplyIcon :stroke-width="1.75" />
                  </Button>
                </TooltipTrigger>
                <TooltipContent>回复</TooltipContent>
              </Tooltip>

              <Tooltip>
                <TooltipTrigger as-child>
                  <Button
                    variant="ghost"
                    size="icon-sm"
                    :aria-label="`查看评论详情：${comment.author_name}`"
                    @click="openDetail(comment)"
                  >
                    <EyeIcon :stroke-width="1.75" />
                  </Button>
                </TooltipTrigger>
                <TooltipContent>查看详情</TooltipContent>
              </Tooltip>

              <DropdownMenu>
                <DropdownMenuTrigger as-child>
                  <Button variant="ghost" size="icon-sm" :aria-label="`更多操作：${comment.author_name}`">
                    <EllipsisIcon :stroke-width="1.75" />
                  </Button>
                </DropdownMenuTrigger>
                <DropdownMenuContent align="end" class="w-40">
                  <DropdownMenuItem @click="openReply(comment)">
                    <ReplyIcon />
                    回复
                  </DropdownMenuItem>
                  <DropdownMenuItem
                    v-if="isRootComment(comment) && comment.status === 'approved'"
                    @click="handleTogglePin(comment)"
                  >
                    <PinOffIcon v-if="comment.is_pinned" />
                    <PinIcon v-else />
                    {{ comment.is_pinned ? '取消置顶' : '置顶评论' }}
                  </DropdownMenuItem>
                  <DropdownMenuSeparator />
                  <template v-for="action in actionsForComment(comment.status)" :key="action">
                    <DropdownMenuItem
                      v-if="action === 'approve'"
                      @click="handleStatusChange(comment, 'approved')"
                    >
                      <CheckIcon />
                      通过
                    </DropdownMenuItem>
                    <DropdownMenuItem
                      v-else-if="action === 'reject'"
                      @click="openReasonDialog([comment.id], 'rejected')"
                    >
                      <BanIcon />
                      拒绝…
                    </DropdownMenuItem>
                    <DropdownMenuItem
                      v-else-if="action === 'spam'"
                      @click="openReasonDialog([comment.id], 'spam')"
                    >
                      <ShieldAlertIcon />
                      标记垃圾…
                    </DropdownMenuItem>
                    <DropdownMenuItem
                      v-else-if="action === 'recycle'"
                      class="text-destructive focus:text-destructive"
                      @click="handleStatusChange(comment, 'recycled')"
                    >
                      <Trash2Icon />
                      移入回收站
                    </DropdownMenuItem>
                    <DropdownMenuItem
                      v-else-if="action === 'recover'"
                      @click="handleStatusChange(comment, 'approved')"
                    >
                      <Undo2Icon />
                      恢复并公开
                    </DropdownMenuItem>
                    <DropdownMenuItem
                      v-else
                      class="text-destructive focus:text-destructive"
                      @click="confirmDelete(comment)"
                    >
                      <Trash2Icon />
                      永久删除
                    </DropdownMenuItem>
                  </template>
                </DropdownMenuContent>
              </DropdownMenu>
            </div>
          </li>
        </ul>
      </CardContent>

      <CardFooter class="justify-end border-t px-4 py-3">
        <AppDataTablePagination
          v-model:page="page"
          v-model:page-size="pageSize"
          :total="total"
          :loading="loading"
          unit="条评论"
        />
      </CardFooter>
    </Card>

    <!-- 评论详情：content_html 已由服务端 Sanitize，可安全渲染。 -->
    <Dialog :open="detailOpen" @update:open="detailOpen = $event">
      <DialogContent class="max-w-lg">
        <DialogHeader>
          <DialogTitle>评论详情 #{{ detailComment?.id }}</DialogTitle>
          <DialogDescription>
            {{ detailComment?.author_name }} · {{ formatTime(detailComment?.created_at) }}
          </DialogDescription>
        </DialogHeader>
        <div v-if="detailComment" class="grid gap-3.5 py-2 text-sm">
          <div class="flex flex-wrap items-center gap-2">
            <Badge :variant="statusMeta[detailComment.status as CommentStatus].variant">
              {{ statusMeta[detailComment.status as CommentStatus].label }}
            </Badge>
            <Badge v-if="detailComment.is_pinned" variant="outline" class="gap-1 border-primary/35 bg-primary/10 text-primary">
              <PinIcon class="size-3" />
              置顶
            </Badge>
            <Badge v-if="detailComment.is_admin_reply" variant="outline">管理员回复</Badge>
            <span v-if="detailComment.like_count > 0" class="inline-flex items-center gap-1 text-xs text-muted-foreground">
              <ThumbsUpIcon class="size-3" />
              {{ detailComment.like_count }} 赞
            </span>
          </div>

          <div class="grid gap-1 rounded-md border bg-muted/25 px-3 py-2 text-xs text-muted-foreground">
            <div v-if="detailComment.author_email">
              邮箱：<span class="font-mono text-foreground">{{ detailComment.author_email }}</span>
            </div>
            <div v-if="detailComment.author_url">
              主页：
              <a
                :href="detailComment.author_url"
                target="_blank"
                rel="noopener noreferrer"
                class="break-all text-primary hover:underline"
              >{{ detailComment.author_url }}</a>
            </div>
            <div>
              归属：
              <RouterLink
                v-if="commentTargetAdminRoute(detailComment)"
                :to="commentTargetAdminRoute(detailComment)!"
                class="text-foreground hover:text-primary hover:underline"
                @click="detailOpen = false"
              >{{ formatCommentTarget(detailComment) }}</RouterLink>
              <span v-else class="text-foreground">{{ formatCommentTarget(detailComment) }}</span>
              <a
                v-if="commentPublicAnchorUrl(detailComment, publicSiteUrl) && detailComment.status === 'approved'"
                :href="commentPublicAnchorUrl(detailComment, publicSiteUrl)!"
                target="_blank"
                rel="noopener noreferrer"
                class="ml-2 inline-flex items-center gap-0.5 text-primary hover:underline"
              >
                前台直达
                <ExternalLinkIcon class="size-3" />
              </a>
            </div>
            <div v-if="detailComment.moderated_at">
              审核时间：<span class="tabular-nums text-foreground">{{ formatTime(detailComment.moderated_at) }}</span>
            </div>
          </div>

          <!-- 父评论上下文 -->
          <div
            v-if="detailComment.parent_author_name"
            class="rounded-md border-l-2 border-primary/50 bg-muted/35 px-3 py-2 text-xs text-muted-foreground"
          >
            <p class="font-medium text-foreground">回复 @{{ detailComment.parent_author_name }}</p>
            <p v-if="detailComment.parent_content_snippet" class="mt-0.5 leading-5">
              {{ detailComment.parent_content_snippet }}
            </p>
          </div>

          <div
            class="prose prose-sm max-w-none rounded-md border bg-muted/30 p-4 text-sm dark:prose-invert"
            v-html="detailComment.content_html || detailComment.content_markdown"
          />

          <!-- AI 审核结论（开启「评论自动审核」后由 Backend 写入）；未评估的评论不显示该区块。 -->
          <div v-if="detailComment.ai_risk" class="space-y-1.5 rounded-md border bg-muted/30 p-3 text-xs">
            <div class="flex flex-wrap items-center gap-2">
              <span class="flex items-center gap-1 font-medium">
                <SparklesIcon class="size-3.5 text-primary" />
                AI 审核
              </span>
              <Badge :class="aiRiskMeta[detailComment.ai_risk as CommentAiRisk].badgeClass">
                {{ aiRiskMeta[detailComment.ai_risk as CommentAiRisk].label }}
              </Badge>
              <span v-if="detailComment.ai_confidence != null" class="tabular-nums text-muted-foreground">
                置信度 {{ Math.round(detailComment.ai_confidence * 100) }}%
              </span>
            </div>
            <p v-if="detailComment.ai_reason" class="leading-5 text-muted-foreground">
              {{ detailComment.ai_reason }}
            </p>
          </div>

          <p v-if="detailComment.moderation_reason" class="text-xs text-muted-foreground">
            审核备注：{{ detailComment.moderation_reason }}
          </p>
        </div>

        <DialogFooter class="gap-2 sm:justify-between">
          <div class="flex items-center gap-2">
            <Button
              v-if="detailComment && (detailComment.status === 'pending' || detailComment.status === 'spam' || detailComment.status === 'rejected')"
              variant="outline"
              size="sm"
              class="text-success hover:text-success"
              @click="handleStatusChange(detailComment, 'approved')"
            >
              <CheckIcon class="size-3.5" />
              通过
            </Button>
            <Button
              v-if="detailComment && isRootComment(detailComment) && detailComment.status === 'approved'"
              variant="outline"
              size="sm"
              @click="handleTogglePin(detailComment)"
            >
              <PinOffIcon v-if="detailComment.is_pinned" class="size-3.5" />
              <PinIcon v-else class="size-3.5" />
              {{ detailComment.is_pinned ? '取消置顶' : '置顶' }}
            </Button>
          </div>
          <Button variant="default" size="sm" :disabled="replying" @click="detailComment && openReply(detailComment)">
            <ReplyIcon class="size-3.5" />
            回复
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>

    <!-- 回复 Dialog：带原评论引用、Markdown 预览与待审评论联动通过 -->
    <Dialog :open="replyOpen" @update:open="handleReplyOpenChange">
      <DialogContent class="max-w-lg">
        <DialogHeader>
          <DialogTitle>回复评论</DialogTitle>
          <DialogDescription>
            回复将立即公开，署名使用当前账号名，并自动发送邮件通知被回复访客。
          </DialogDescription>
        </DialogHeader>
        <div class="grid gap-3.5 py-2">
          <div v-if="replyComment" class="rounded-md border-l-2 border-primary/50 bg-muted/40 px-3 py-2 text-xs text-muted-foreground">
            <p class="font-medium text-foreground">
              {{ replyComment.author_name }}
              <span class="ml-1 font-normal text-muted-foreground">{{ formatTime(replyComment.created_at) }}</span>
            </p>
            <p class="mt-1 line-clamp-3 leading-5">{{ replyComment.content_markdown }}</p>
          </div>

          <div class="grid gap-2">
            <div class="flex items-center justify-between">
              <Label for="reply-content">回复内容</Label>
              <div class="inline-flex items-center rounded-md border bg-muted/40 p-0.5 text-xs">
                <button
                  type="button"
                  class="rounded px-2 py-0.5 font-medium transition-colors"
                  :class="replyTab === 'write' ? 'bg-background text-foreground shadow-2xs' : 'text-muted-foreground hover:text-foreground'"
                  @click="switchReplyTab('write')"
                >编辑</button>
                <button
                  type="button"
                  class="rounded px-2 py-0.5 font-medium transition-colors"
                  :class="replyTab === 'preview' ? 'bg-background text-foreground shadow-2xs' : 'text-muted-foreground hover:text-foreground'"
                  @click="switchReplyTab('preview')"
                >预览</button>
              </div>
            </div>

            <Textarea
              v-if="replyTab === 'write'"
              id="reply-content"
              v-model="replyContent"
              rows="5"
              maxlength="2000"
              placeholder="输入回复内容… 支持 Markdown"
            />
            <div
              v-else
              class="min-h-28 rounded-md border bg-muted/25 p-3 text-sm"
            >
              <p v-if="replyPreviewLoading" class="text-xs text-muted-foreground">正在渲染预览…</p>
              <div
                v-else-if="replyPreviewHtml"
                class="prose prose-sm max-w-none dark:prose-invert"
                v-html="replyPreviewHtml"
              />
              <p v-else class="text-xs text-muted-foreground">暂无预览内容</p>
            </div>
            <p class="text-xs tabular-nums text-muted-foreground">{{ replyContent.length }} / 2000</p>
          </div>

          <div v-if="replyComment?.status === 'pending'" class="flex items-center gap-2">
            <Checkbox
              id="reply-approve-parent"
              :model-value="replyApproveParent"
              @update:model-value="replyApproveParent = $event === true"
            />
            <Label for="reply-approve-parent" class="cursor-pointer text-xs font-normal text-foreground">
              回复并同时审核通过该条待审评论
            </Label>
          </div>

          <p v-if="replyError" class="text-sm text-destructive">{{ replyError }}</p>
        </div>
        <DialogFooter>
          <Button variant="outline" :disabled="replying" @click="replyOpen = false">取消</Button>
          <Button :disabled="replying" @click="handleReply">
            {{ replying ? '发送中…' : '发送回复' }}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>

    <!-- 审核备注 Dialog（拒绝 / 标记垃圾） -->
    <Dialog :open="reasonDialogOpen" @update:open="reasonDialogOpen = $event">
      <DialogContent class="max-w-md">
        <DialogHeader>
          <DialogTitle>
            {{ reasonTargetStatus === 'spam' ? '标记为垃圾评论' : '拒绝评论' }}
            <template v-if="reasonTargetIds.length > 1">（共 {{ reasonTargetIds.length }} 条）</template>
          </DialogTitle>
          <DialogDescription>
            审核备注为可选项，仅管理员可见，便于后续回溯审核依据。
          </DialogDescription>
        </DialogHeader>
        <div class="grid gap-2 py-2">
          <Label for="moderation-reason-input">审核备注（可选）</Label>
          <Input
            id="moderation-reason-input"
            v-model="reasonText"
            maxlength="500"
            placeholder="例如：广告外链、灌水内容…"
            @keyup.enter="submitReasonDialog"
          />
        </div>
        <DialogFooter>
          <Button variant="outline" :disabled="reasonSubmitting" @click="reasonDialogOpen = false">取消</Button>
          <Button
            :variant="reasonTargetStatus === 'spam' ? 'destructive' : 'default'"
            :disabled="reasonSubmitting"
            @click="submitReasonDialog"
          >
            {{ reasonSubmitting ? '提交中…' : '确认' }}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>

    <!-- 单条永久删除确认 -->
    <AppConfirmDialog
      v-model:open="deleteConfirmOpen"
      title="永久删除评论"
      :description="`确定要永久删除「${pendingDelete?.author_name}」的评论吗？该操作不可恢复。`"
      confirm-label="永久删除"
      destructive
      :busy="deleting"
      @confirm="handleDelete"
    />

    <!-- 批量永久删除确认 -->
    <AppConfirmDialog
      v-model:open="batchDeleteConfirmOpen"
      title="批量永久删除评论"
      :description="`确定要永久删除所选的回收站评论吗？仅回收站状态会生效，操作不可恢复。`"
      confirm-label="确认永久删除"
      destructive
      :busy="batchBusy"
      @confirm="handleBatchDelete"
    />

    <!-- 一键清空垃圾箱 / 回收站确认 -->
    <AppConfirmDialog
      v-model:open="purgeConfirmOpen"
      :title="purgeTarget === 'spam' ? '清空全部垃圾评论' : '清空回收站'"
      :description="`确定要永久清除全部${purgeTarget === 'spam' ? '垃圾评论' : '回收站评论'}吗？该操作不可恢复。`"
      confirm-label="确认清空"
      destructive
      :busy="purging"
      @confirm="handlePurge"
    />
  </BasicPage>
</template>
