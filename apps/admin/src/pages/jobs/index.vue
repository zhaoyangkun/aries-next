<script setup lang="ts">
/** 任务中心：后台任务筛选、状态轮询、日志追踪与失败治理。 */
import { ListTodoIcon, LoaderCircleIcon, RefreshCwIcon, RotateCwIcon, Trash2Icon, WaypointsIcon } from '@lucide/vue'
import { toast } from 'vue-sonner'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardFooter, CardHeader } from '@/components/ui/card'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { BasicPage } from '@/components/global-layout'
import { jobsApi, type BackgroundJob } from '@/modules/jobs/api'
import { useSessionStore } from '@/modules/auth/stores/session'
import { buildFailedJobLogsLocation, formatFailedJobFullTime } from '@/modules/dashboard/utils/failed-jobs'
import { getApiError } from '@/shared/api/client'
import AppConfirmDialog from '@/shared/components/AppConfirmDialog.vue'
import AppEmptyState from '@/shared/components/AppEmptyState.vue'

const session = useSessionStore()
const canManage = computed(() => session.hasPermission('settings:manage'))
const jobs = ref<BackgroundJob[]>([])
const loading = ref(true)
const error = ref('')
const page = ref(1)
const pageSize = ref(20)
const total = ref(0)
const kind = ref('all')
const status = ref('all')
const busyIds = ref(new Set<number>())
const pendingDismiss = ref<BackgroundJob | null>(null)
let pollTimer: ReturnType<typeof setTimeout> | undefined

const kindLabels: Record<string, string> = {
  media_cleanup: '媒体清理', import_markdown: 'Markdown 导入', metadata_probe: '图片尺寸探测',
  comment_notification: '评论通知', article_embed: '文章向量索引', link_health_check: '友链探活',
  friend_feed_sync: '朋友圈同步', webhook_delivery: 'Webhook 投递',
}
const statusLabels: Record<string, string> = { pending: '等待执行', running: '执行中', done: '已完成', failed: '失败' }
const statusVariants: Record<string, 'secondary' | 'success' | 'destructive' | 'outline'> = {
  pending: 'secondary', running: 'outline', done: 'success', failed: 'destructive',
}

async function load(silent = false) {
  if (!silent) loading.value = true
  error.value = ''
  try {
    const data = await jobsApi.list({
      page: page.value, page_size: pageSize.value,
      kind: kind.value === 'all' ? undefined : kind.value,
      status: status.value === 'all' ? undefined : status.value,
    })
    jobs.value = data.items
    total.value = data.total
  }
  catch (requestError) {
    error.value = getApiError(requestError, '任务列表加载失败')
  }
  finally {
    loading.value = false
    schedulePoll()
  }
}

function schedulePoll() {
  if (pollTimer) clearTimeout(pollTimer)
  if (!jobs.value.some(job => job.status === 'pending' || job.status === 'running')) return
  pollTimer = setTimeout(() => {
    if (document.visibilityState === 'visible') void load(true)
    else schedulePoll()
  }, 5000)
}

function applyFilter() {
  page.value = 1
  void load()
}

async function retry(job: BackgroundJob) {
  if (busyIds.value.has(job.id)) return
  busyIds.value.add(job.id)
  try {
    await jobsApi.retry(job.id)
    toast.success(`任务 #${job.id} 已重新入队`)
    await load(true)
  }
  catch (requestError) { toast.error(getApiError(requestError, '重试失败')) }
  finally { busyIds.value.delete(job.id) }
}

async function dismiss() {
  const job = pendingDismiss.value
  if (!job) return
  busyIds.value.add(job.id)
  try {
    await jobsApi.dismiss(job.id)
    pendingDismiss.value = null
    toast.success('失败记录已忽略')
    await load(true)
  }
  catch (requestError) { toast.error(getApiError(requestError, '忽略失败')) }
  finally { busyIds.value.delete(job.id) }
}

watch([page, pageSize], () => void load())
onMounted(() => void load())
onBeforeUnmount(() => { if (pollTimer) clearTimeout(pollTimer) })
</script>

<template>
  <BasicPage title="任务中心" description="查看内容导入、索引、通知与系统维护任务的执行状态。">
    <template #actions>
      <Button variant="outline" :disabled="loading" @click="load()">
        <RefreshCwIcon :class="{ 'animate-spin': loading }" /> 刷新
      </Button>
    </template>
    <Card>
      <CardHeader class="flex flex-col gap-3 sm:flex-row">
        <Select v-model="kind" @update:model-value="applyFilter">
          <SelectTrigger class="w-full sm:w-48"><SelectValue placeholder="全部任务类型" /></SelectTrigger>
          <SelectContent>
            <SelectItem value="all">全部任务类型</SelectItem>
            <SelectItem v-for="(label, value) in kindLabels" :key="value" :value="value">{{ label }}</SelectItem>
          </SelectContent>
        </Select>
        <Select v-model="status" @update:model-value="applyFilter">
          <SelectTrigger class="w-full sm:w-40"><SelectValue placeholder="全部状态" /></SelectTrigger>
          <SelectContent>
            <SelectItem value="all">全部状态</SelectItem>
            <SelectItem v-for="(label, value) in statusLabels" :key="value" :value="value">{{ label }}</SelectItem>
          </SelectContent>
        </Select>
      </CardHeader>
      <CardContent class="p-0">
        <div v-if="error" class="p-6 text-sm text-destructive">{{ error }}</div>
        <div v-else-if="loading && jobs.length === 0" class="p-6 text-sm text-muted-foreground">正在加载任务…</div>
        <AppEmptyState v-else-if="jobs.length === 0" :icon="ListTodoIcon" title="没有匹配任务" description="调整筛选条件，或稍后刷新查看新任务。" />
        <div v-else class="divide-y">
          <div v-for="job in jobs" :key="job.id" class="flex flex-col gap-3 p-4 lg:flex-row lg:items-center">
            <div class="min-w-0 flex-1">
              <div class="flex flex-wrap items-center gap-2">
                <span class="font-medium">{{ kindLabels[job.kind] ?? job.kind }}</span>
                <span class="text-xs text-muted-foreground">#{{ job.id }}</span>
                <Badge :variant="statusVariants[job.status] ?? 'secondary'">{{ statusLabels[job.status] ?? job.status }}</Badge>
                <span v-if="job.status === 'running'" class="text-xs text-muted-foreground">{{ job.progress }}%</span>
              </div>
              <p class="mt-1 text-xs text-muted-foreground">
                尝试 {{ job.attempts }}/{{ job.max_attempts }} · 更新于 {{ formatFailedJobFullTime(job.updated_at) }}
              </p>
              <p v-if="job.error_message" class="mt-2 text-sm text-destructive">{{ job.error_message }}</p>
              <pre v-if="job.result" class="mt-2 max-h-32 overflow-auto rounded-md bg-muted p-2 text-xs">{{ JSON.stringify(job.result, null, 2) }}</pre>
            </div>
            <div class="flex shrink-0 flex-wrap gap-2">
              <Button v-if="job.status === 'failed'" variant="outline" size="sm" as-child>
                <RouterLink :to="buildFailedJobLogsLocation(job)"><WaypointsIcon /> 追踪日志</RouterLink>
              </Button>
              <template v-if="canManage && job.status === 'failed'">
                <Button variant="outline" size="sm" :disabled="busyIds.has(job.id)" @click="retry(job)">
                  <LoaderCircleIcon v-if="busyIds.has(job.id)" class="animate-spin" /><RotateCwIcon v-else /> 重试
                </Button>
                <Button variant="ghost" size="sm" :disabled="busyIds.has(job.id)" @click="pendingDismiss = job">
                  <Trash2Icon /> 忽略
                </Button>
              </template>
            </div>
          </div>
        </div>
      </CardContent>
      <CardFooter v-if="total > 0" class="border-t p-4">
        <AppDataTablePagination v-model:page="page" v-model:page-size="pageSize" :total="total" />
      </CardFooter>
    </Card>
    <AppConfirmDialog
      :open="pendingDismiss !== null"
      title="忽略失败任务"
      :description="pendingDismiss ? `确定移除任务 #${pendingDismiss.id} 的失败记录吗？` : ''"
      confirm-label="确认忽略"
      destructive
      @update:open="(open) => { if (!open) pendingDismiss = null }"
      @confirm="dismiss"
    />
  </BasicPage>
</template>

<route lang="yaml">
meta:
  title: 任务中心
  permission: dashboard:view
</route>
