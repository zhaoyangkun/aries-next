<script setup lang="ts">
/** 仪表盘页：可跳转内容统计 KPI、待审评论快捷处理、最近更新与失败任务聚合。 */
import axios from 'axios'
import dayjs from 'dayjs'
import {
  AlertTriangleIcon,
  ArrowRightIcon,
  CheckIcon,
  FileTextIcon,
  ImageIcon,
  LoaderCircleIcon,
  MessageSquareTextIcon,
  PenLineIcon,
  RotateCwIcon,
  TagIcon,
  Trash2Icon,
  TrendingUpIcon,
  WaypointsIcon,
  XIcon,
} from '@lucide/vue'
import { toast } from 'vue-sonner'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Skeleton } from '@/components/ui/skeleton'
import { BasicPage } from '@/components/global-layout'
import { articlesApi, type AdminArticle } from '@/modules/articles/api/articles'
import { useSessionStore } from '@/modules/auth/stores/session'
import { commentsApi } from '@/modules/comments/api/comments'
import { mediaApi } from '@/modules/media/api/media'
import { dashboardApi, type FailedJob } from '@/modules/dashboard/api/dashboard'
import {
  buildFailedJobLogsLocation,
  formatFailedJobFullTime,
  formatFailedJobShortTime,
} from '@/modules/dashboard/utils/failed-jobs'
import { getApiError } from '@/shared/api/client'
import AppConfirmDialog from '@/shared/components/AppConfirmDialog.vue'
import AppEmptyState from '@/shared/components/AppEmptyState.vue'
import AnalyticsOverviewCard from '@/components/AnalyticsOverviewCard.vue'

type ServiceStatus = 'checking' | 'online' | 'offline'

const serviceStatus = ref<ServiceStatus>('checking')
const serviceLabel = computed(() => {
  if (serviceStatus.value === 'online')
    return 'Backend 正常'
  if (serviceStatus.value === 'offline')
    return 'Backend 离线'
  return '正在检查 Backend'
})

// 统计指标全部来自聚合端点 /api/admin/dashboard（一次请求，避免 N 个列表查询）。
const dashboard = ref<Awaited<ReturnType<typeof dashboardApi.get>> | null>(null)
const articleTotal = ref<number | null>(null)
const mediaTotal = ref<number | null>(null)
const tagTotal = ref<number | null>(null)
const recentArticles = ref<AdminArticle[]>([])
const loadingRecent = ref(true)
const dashboardError = ref('')

const publishedRatio = computed(() => {
  const pub = dashboard.value?.articles.published ?? 0
  const draft = dashboard.value?.articles.draft ?? 0
  const sum = pub + draft
  if (sum <= 0) return 0
  return Math.round((pub / sum) * 100)
})

const metrics = computed(() => {
  const pendingCount = dashboard.value?.comments.pending ?? null
  const hasPending = (pendingCount ?? 0) > 0
  return [
    {
      label: '文章',
      to: '/articles',
      value: articleTotal.value,
      description: dashboard.value
        ? `已发布 ${dashboard.value.articles.published} · 草稿 ${dashboard.value.articles.draft}`
        : '全部状态文章总数',
      icon: FileTextIcon,
      tone: 'primary' as const,
      showRatio: dashboard.value !== null,
    },
    {
      label: '待审核评论',
      to: '/comments?status=pending',
      value: pendingCount,
      description: dashboard.value
        ? `今日新增 ${dashboard.value.comments.today} · 累计 ${dashboard.value.comments.total}`
        : '等待人工审核的评论',
      icon: MessageSquareTextIcon,
      tone: hasPending ? ('warning' as const) : ('primary' as const),
      showRatio: false,
    },
    {
      label: '媒体文件',
      to: '/media',
      value: mediaTotal.value,
      description: '媒体库资产总数',
      icon: ImageIcon,
      tone: 'info' as const,
      showRatio: false,
    },
    {
      label: '标签',
      to: '/tags',
      value: tagTotal.value,
      description: '内容标签总数',
      icon: TagIcon,
      tone: 'success' as const,
      showRatio: false,
    },
  ]
})

const session = useSessionStore()
const canManageJobs = computed(() => session.hasPermission('settings:manage'))
const canModerateComments = computed(() => session.hasPermission('comments:moderate'))

const moderatingCommentActions = ref<Record<number, 'approved' | 'rejected'>>({})

async function handleModerateComment(commentId: number, status: 'approved' | 'rejected') {
  if (moderatingCommentActions.value[commentId])
    return
  moderatingCommentActions.value = { ...moderatingCommentActions.value, [commentId]: status }
  try {
    await commentsApi.changeStatus(commentId, status)
    if (dashboard.value) {
      dashboard.value = {
        ...dashboard.value,
        comments: {
          ...dashboard.value.comments,
          pending: Math.max(0, dashboard.value.comments.pending - 1),
        },
        recent_pending_comments: dashboard.value.recent_pending_comments.filter(item => item.id !== commentId),
      }
    }
    toast.success(status === 'approved' ? '评论已审核通过' : '评论已驳回')
  }
  catch (e) {
    toast.error(getApiError(e, status === 'approved' ? '通过评论失败' : '驳回评论失败'))
  }
  finally {
    const { [commentId]: _, ...rest } = moderatingCommentActions.value
    moderatingCommentActions.value = rest
  }
}

const retryingJobIds = ref<Set<number>>(new Set())
const pendingDismissJob = ref<FailedJob | null>(null)
const dismissingJob = ref(false)

function removeFailedJobLocally(jobId: number) {
  if (!dashboard.value)
    return
  dashboard.value = {
    ...dashboard.value,
    recent_failed_jobs: dashboard.value.recent_failed_jobs.filter(item => item.id !== jobId),
  }
}

async function handleRetryJob(job: FailedJob) {
  if (retryingJobIds.value.has(job.id))
    return
  const next = new Set(retryingJobIds.value)
  next.add(job.id)
  retryingJobIds.value = next
  try {
    await dashboardApi.retryFailedJob(job.id)
    removeFailedJobLocally(job.id)
    toast.success(`任务 ${job.kind} #${job.id} 已重新入队，后台将尽快执行`)
  }
  catch (e) {
    toast.error(getApiError(e, '重试后台任务失败'))
  }
  finally {
    const done = new Set(retryingJobIds.value)
    done.delete(job.id)
    retryingJobIds.value = done
  }
}

function requestDismissJob(job: FailedJob) {
  pendingDismissJob.value = job
}

async function confirmDismissJob() {
  const job = pendingDismissJob.value
  if (!job || dismissingJob.value)
    return
  dismissingJob.value = true
  try {
    await dashboardApi.dismissFailedJob(job.id)
    removeFailedJobLocally(job.id)
    pendingDismissJob.value = null
    toast.success(`已忽略失败任务 ${job.kind} #${job.id}`)
  }
  catch (e) {
    toast.error(getApiError(e, '忽略失败任务失败'))
  }
  finally {
    dismissingJob.value = false
  }
}

function failedJobTimeTitle(job: FailedJob) {
  const created = formatFailedJobFullTime(job.created_at)
  const updated = formatFailedJobFullTime(job.updated_at)
  return `入队：${created}\n最后失败：${updated}`
}

function formatTime(value: string) {
  const parsed = dayjs(value)
  return parsed.isValid() ? parsed.format('MM-DD HH:mm') : '-'
}

function statusText(article: AdminArticle) {
  if (article.status === 'published')
    return '已发布'
  if (article.status === 'recycled')
    return '回收站'
  return '草稿'
}

function authorInitial(name: string) {
  const trimmed = name.trim()
  return trimmed ? trimmed.slice(0, 1).toUpperCase() : '?'
}

onMounted(async () => {
  try {
    await axios.get('/api/health/ready')
    serviceStatus.value = 'online'
  }
  catch {
    serviceStatus.value = 'offline'
  }

  try {
    const [articlesPage, mediaPage, tagsPage, dash] = await Promise.all([
      articlesApi.list({ page: 1, page_size: 5, sort: 'updated_at', order: 'desc' }),
      mediaApi.list({ page: 1, page_size: 1 }),
      articlesApi.listTags({ page: 1, page_size: 1 }),
      dashboardApi.get(),
    ])
    articleTotal.value = articlesPage.total
    mediaTotal.value = mediaPage.total
    tagTotal.value = tagsPage.total
    recentArticles.value = articlesPage.items
    dashboard.value = dash
  }
  catch (e) {
    // 指标加载失败不阻塞页面，保持占位并提示。
    dashboardError.value = getApiError(e, 'Dashboard 数据加载失败')
  }
  finally {
    loadingRecent.value = false
  }
})
</script>

<template>
  <BasicPage title="概览" description="查看内容状态、待处理评论和最近更新。" sticky>
    <template #actions>
      <Badge variant="outline" class="h-8 gap-2 border-border/80 bg-card px-3 font-normal text-foreground">
        <span class="relative flex size-2">
          <span
            v-if="serviceStatus === 'online'"
            class="absolute inline-flex h-full w-full animate-ping rounded-full bg-success opacity-70"
          />
          <span
            class="relative inline-flex size-2 rounded-full"
            :class="[
              serviceStatus === 'online'
                ? 'bg-success'
                : serviceStatus === 'offline'
                  ? 'bg-destructive'
                  : 'animate-pulse bg-muted-foreground',
            ]"
          />
        </span>
        {{ serviceLabel }}
      </Badge>
      <Button size="sm" as-child>
        <RouterLink to="/articles/new">
          <PenLineIcon :stroke-width="1.75" class="size-4" />
          写文章
        </RouterLink>
      </Button>
    </template>

    <section class="grid gap-4 sm:grid-cols-2 lg:grid-cols-4" aria-label="内容统计">
      <div
        v-for="(metric, index) in metrics"
        :key="metric.label"
        class="aries-kpi-rise"
        :style="{ animationDelay: `${index * 40}ms` }"
      >
        <RouterLink
          :to="metric.to"
          class="group block h-full rounded-xl outline-none focus-visible:ring-2 focus-visible:ring-ring/40"
        >
        <Card class="h-full gap-4 py-5 shadow-2xs transition-[border-color,box-shadow] duration-200 hover:border-primary/40 hover:shadow-sm">
          <CardHeader class="flex flex-row items-start justify-between gap-3 px-5 pb-0">
            <div class="space-y-1">
              <CardDescription class="flex items-center gap-1.5 text-xs font-medium">
                {{ metric.label }}
              </CardDescription>
              <CardTitle
                class="text-3xl font-semibold tracking-tight tabular-nums"
                :class="metric.tone === 'warning' ? 'text-warning' : ''"
              >
                <Skeleton v-if="metric.value === null" class="mt-1 h-8 w-14" />
                <template v-else>{{ metric.value }}</template>
              </CardTitle>
            </div>
            <span
              class="flex size-9 shrink-0 items-center justify-center rounded-lg border transition-colors"
              :class="{
                'border-primary/20 bg-primary/10 text-primary': metric.tone === 'primary',
                'border-warning/25 bg-warning/15 text-warning': metric.tone === 'warning',
                'border-info/20 bg-info/10 text-info': metric.tone === 'info',
                'border-success/20 bg-success/10 text-success': metric.tone === 'success',
              }"
            >
              <component :is="metric.icon" :stroke-width="1.75" class="size-4" />
            </span>
          </CardHeader>
          <CardContent class="px-5 pt-0">
            <div class="flex items-center justify-between gap-2">
              <p class="truncate text-xs text-muted-foreground">{{ metric.description }}</p>
              <ArrowRightIcon
                :stroke-width="1.75"
                class="size-3.5 shrink-0 text-muted-foreground/50 transition-transform duration-200 group-hover:translate-x-0.5 group-hover:text-primary"
              />
            </div>
            <!-- 文章发布占比极细进度条 -->
            <div v-if="metric.showRatio" class="mt-2.5 h-1 w-full overflow-hidden rounded-full bg-muted">
              <div
                class="h-full rounded-full bg-primary/75 transition-[width] duration-500"
                :style="{ width: `${publishedRatio}%` }"
              />
            </div>
          </CardContent>
        </Card>
        </RouterLink>
      </div>
    </section>

    <p v-if="dashboardError" class="mt-4 rounded-lg border border-destructive/40 bg-destructive/10 px-4 py-3 text-sm text-destructive">
      {{ dashboardError }}
    </p>

    <div class="mt-4 grid gap-4 lg:grid-cols-2">
      <!-- 待审核评论：直接进入评论管理页处理 -->
      <Card class="gap-0 overflow-hidden py-0 shadow-2xs" aria-labelledby="pending-comments-heading">
        <CardHeader class="flex flex-row items-center justify-between gap-3 border-b px-5 py-4">
          <div class="min-w-0">
            <CardTitle id="pending-comments-heading" class="flex items-center gap-2 text-base">
              <MessageSquareTextIcon :stroke-width="1.75" class="size-4 text-primary" />
              待审核评论
            </CardTitle>
            <CardDescription class="mt-0.5 text-xs">最新等待处理的访客评论。</CardDescription>
          </div>
          <Button variant="ghost" size="sm" class="h-7 shrink-0 text-xs text-muted-foreground hover:text-foreground" as-child>
            <RouterLink to="/comments?status=pending">
              查看全部
              <ArrowRightIcon :stroke-width="1.75" class="size-3.5" />
            </RouterLink>
          </Button>
        </CardHeader>
        <CardContent class="p-0">
          <div v-if="loadingRecent" class="space-y-2.5 p-4">
            <Skeleton v-for="index in 3" :key="index" class="h-12 w-full rounded-lg" />
          </div>
          <AppEmptyState
            v-else-if="(dashboard?.recent_pending_comments ?? []).length === 0"
            :icon="MessageSquareTextIcon"
            title="暂无待审核评论"
            description="访客提交的新评论会汇总到这里。"
            class="py-10"
          />
          <ul v-else class="divide-y divide-border/70">
            <li
              v-for="comment in dashboard?.recent_pending_comments"
              :key="comment.id"
              class="flex items-center justify-between gap-3 px-5 py-3 transition-colors hover:bg-muted/45"
            >
              <div class="flex min-w-0 items-center gap-3">
                <span class="flex size-8 shrink-0 items-center justify-center rounded-full border border-warning/25 bg-warning/10 text-xs font-semibold text-warning">
                  {{ authorInitial(comment.author_name) }}
                </span>
                <div class="min-w-0">
                  <div class="flex items-center gap-1.5">
                    <p class="truncate text-sm font-medium">{{ comment.author_name }}</p>
                    <span
                      v-if="comment.target_title"
                      class="hidden truncate text-[11px] text-muted-foreground sm:inline"
                    >· {{ comment.target_title }}</span>
                  </div>
                  <p class="mt-0.5 truncate text-xs text-muted-foreground">{{ comment.content_markdown }}</p>
                </div>
              </div>
              <div class="flex shrink-0 items-center gap-1.5">
                <span class="hidden text-xs tabular-nums text-muted-foreground sm:inline">{{ formatTime(comment.created_at) }}</span>
                <template v-if="canModerateComments">
                  <Button
                    variant="outline"
                    size="icon-sm"
                    class="size-7 text-success hover:border-success/40 hover:bg-success/10 hover:text-success"
                    title="通过评论"
                    :aria-label="`通过 ${comment.author_name} 的评论`"
                    :disabled="Boolean(moderatingCommentActions[comment.id])"
                    @click="handleModerateComment(comment.id, 'approved')"
                  >
                    <LoaderCircleIcon v-if="moderatingCommentActions[comment.id] === 'approved'" class="size-3.5 animate-spin" />
                    <CheckIcon v-else :stroke-width="2" class="size-3.5" />
                  </Button>
                  <Button
                    variant="outline"
                    size="icon-sm"
                    class="size-7 text-muted-foreground hover:border-destructive/40 hover:bg-destructive/10 hover:text-destructive"
                    title="驳回评论"
                    :aria-label="`驳回 ${comment.author_name} 的评论`"
                    :disabled="Boolean(moderatingCommentActions[comment.id])"
                    @click="handleModerateComment(comment.id, 'rejected')"
                  >
                    <LoaderCircleIcon v-if="moderatingCommentActions[comment.id] === 'rejected'" class="size-3.5 animate-spin" />
                    <XIcon v-else :stroke-width="2" class="size-3.5" />
                  </Button>
                </template>
                <Button variant="outline" size="sm" class="h-7 px-2.5 text-xs" as-child>
                  <RouterLink to="/comments?status=pending">去处理</RouterLink>
                </Button>
              </div>
            </li>
          </ul>
        </CardContent>
      </Card>

      <!-- 最近更新文章 -->
      <Card class="gap-0 overflow-hidden py-0 shadow-2xs" aria-labelledby="recent-heading">
        <CardHeader class="flex flex-row items-center justify-between gap-3 border-b px-5 py-4">
          <div class="min-w-0">
            <CardTitle id="recent-heading" class="flex items-center gap-2 text-base">
              <TrendingUpIcon :stroke-width="1.75" class="size-4 text-primary" />
              最近更新
            </CardTitle>
            <CardDescription class="mt-0.5 text-xs">最近编辑或发布的文章。</CardDescription>
          </div>
          <Button variant="ghost" size="sm" class="h-7 shrink-0 text-xs text-muted-foreground hover:text-foreground" as-child>
            <RouterLink to="/articles">
              查看全部
              <ArrowRightIcon :stroke-width="1.75" class="size-3.5" />
            </RouterLink>
          </Button>
        </CardHeader>
        <CardContent class="p-0">
          <div v-if="loadingRecent" class="space-y-2.5 p-4">
            <Skeleton v-for="index in 3" :key="index" class="h-12 w-full rounded-lg" />
          </div>
          <AppEmptyState
            v-else-if="recentArticles.length === 0"
            :icon="FileTextIcon"
            title="还没有文章"
            description="点击下方按钮开始创作第一篇内容。"
            class="py-10"
          >
            <Button size="sm" as-child>
              <RouterLink to="/articles/new">写第一篇</RouterLink>
            </Button>
          </AppEmptyState>
          <ul v-else class="divide-y divide-border/70">
            <li v-for="article in recentArticles" :key="article.id">
              <RouterLink
                :to="`/articles/${article.id}`"
                class="flex items-center justify-between gap-3 px-5 py-3 transition-colors hover:bg-muted/45"
              >
                <div class="min-w-0">
                  <p class="truncate text-sm font-medium">{{ article.title }}</p>
                  <p class="mt-0.5 truncate font-mono text-xs text-muted-foreground">/{{ article.slug }}</p>
                </div>
                <div class="flex shrink-0 items-center gap-3">
                  <Badge :variant="article.status === 'published' ? 'success' : article.status === 'recycled' ? 'outline' : 'secondary'">
                    <span
                      v-if="article.status === 'published'"
                      class="mr-1 size-1.5 rounded-full bg-current"
                    />
                    {{ statusText(article) }}
                  </Badge>
                  <span class="text-xs tabular-nums text-muted-foreground">{{ formatTime(article.updated_at) }}</span>
                </div>
              </RouterLink>
            </li>
          </ul>
        </CardContent>
      </Card>
    </div>

    <!-- 失败 Job：需要人工关注时才展示 -->
    <Card
      v-if="dashboard && dashboard.recent_failed_jobs.length > 0"
      class="mt-4 gap-0 overflow-hidden border-destructive/40 py-0 shadow-2xs"
      aria-labelledby="failed-jobs-heading"
    >
      <CardHeader class="border-b border-destructive/20 bg-destructive/[0.04] px-5 py-4">
        <CardTitle id="failed-jobs-heading" class="flex items-center gap-2 text-base text-destructive">
          <AlertTriangleIcon :stroke-width="1.75" class="size-4" />
          失败的后台任务
        </CardTitle>
        <CardDescription class="mt-0.5 text-xs">
          以下任务重试次数已达上限，可跳转运行日志排查根因，修复后重试或忽略移除。
        </CardDescription>
      </CardHeader>
      <CardContent class="p-0">
        <ul class="divide-y divide-border/70">
          <li
            v-for="job in dashboard.recent_failed_jobs"
            :key="job.id"
            class="flex flex-col gap-3 px-5 py-3.5 transition-colors hover:bg-muted/40 sm:flex-row sm:items-center sm:justify-between"
          >
            <div class="min-w-0 space-y-1">
              <div class="flex flex-wrap items-center gap-2">
                <p class="font-mono text-sm font-medium">{{ job.kind }}</p>
                <Badge variant="outline" class="h-5 px-1.5 font-mono text-[11px] tabular-nums text-muted-foreground">
                  #{{ job.id }}
                </Badge>
                <span class="text-xs tabular-nums text-muted-foreground">
                  重试 {{ job.attempts }}/{{ job.max_attempts }} 次
                </span>
                <span
                  class="text-xs tabular-nums text-muted-foreground"
                  :title="failedJobTimeTitle(job)"
                >
                  · 失败于 {{ formatFailedJobShortTime(job.updated_at) }}
                </span>
              </div>
              <p
                class="truncate text-xs text-destructive/90"
                :title="job.last_error ?? '未知错误'"
              >
                {{ job.last_error ?? '未知错误' }}
              </p>
            </div>
            <div
              v-if="canManageJobs"
              class="flex shrink-0 flex-wrap items-center gap-1.5"
            >
              <Button variant="outline" size="sm" class="h-7 gap-1 px-2.5 text-xs" as-child>
                <RouterLink :to="buildFailedJobLogsLocation(job)">
                  <WaypointsIcon :stroke-width="1.75" class="size-3.5" />
                  追踪日志
                </RouterLink>
              </Button>
              <Button
                variant="outline"
                size="sm"
                class="h-7 gap-1 px-2.5 text-xs"
                :disabled="retryingJobIds.has(job.id)"
                @click="handleRetryJob(job)"
              >
                <LoaderCircleIcon
                  v-if="retryingJobIds.has(job.id)"
                  class="size-3.5 animate-spin"
                />
                <RotateCwIcon v-else :stroke-width="1.75" class="size-3.5" />
                重试
              </Button>
              <Button
                variant="ghost"
                size="sm"
                class="h-7 gap-1 px-2 text-xs text-muted-foreground hover:text-destructive"
                @click="requestDismissJob(job)"
              >
                <Trash2Icon :stroke-width="1.75" class="size-3.5" />
                忽略
              </Button>
            </div>
          </li>
        </ul>
      </CardContent>
    </Card>

    <AnalyticsOverviewCard />

    <AppConfirmDialog
      :open="pendingDismissJob !== null"
      title="忽略失败任务"
      :description="pendingDismissJob
        ? `确定要移除失败任务 ${pendingDismissJob.kind} #${pendingDismissJob.id} 吗？该操作仅删除失败记录，不会回滚任务已产生的变更。`
        : ''"
      confirm-label="确认忽略"
      destructive
      :busy="dismissingJob"
      @update:open="(open) => { if (!open) pendingDismissJob = null }"
      @confirm="confirmDismissJob"
    />
  </BasicPage>
</template>
