<script setup lang="ts">
/**
 * 运行日志页：联动分桶直方图、多选级别分面、快捷排障预设、结构化行内徽标、
 * 链路耗时瀑布、实时跟踪（含暂停缓冲）、导出与运行时采集设置抽屉。
 */
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import dayjs from 'dayjs'
import {
  AlertCircleIcon,
  AlignHorizontalDistributeCenterIcon,
  ArrowUpIcon,
  CalendarClockIcon,
  CheckIcon,
  ChevronDownIcon,
  ChevronLeftIcon,
  ChevronRightIcon,
  ClockIcon,
  CopyIcon,
  DownloadIcon,
  EyeOffIcon,
  FilterIcon,
  FlameIcon,
  PauseIcon,
  PlayIcon,
  PlusIcon,
  MinusIcon,
  RadioIcon,
  RefreshCwIcon,
  RotateCcwIcon,
  Rows2Icon,
  Rows3Icon,
  SearchIcon,
  SlidersHorizontalIcon,
  SquareTerminalIcon,
  WaypointsIcon,
  XIcon,
} from '@lucide/vue'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardFooter, CardHeader } from '@/components/ui/card'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import { Input } from '@/components/ui/input'
import { Skeleton } from '@/components/ui/skeleton'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import AppEmptyState from '@/shared/components/AppEmptyState.vue'
import { BasicPage } from '@/components/global-layout'
import LogCaptureSheet from '@/modules/logs/components/LogCaptureSheet.vue'
import LogHistogram from '@/modules/logs/components/LogHistogram.vue'
import {
  logsApi,
  type LogEntry,
  type LogFilterOverride,
  type LogFilterParams,
  type LogLevel,
  type LogLevelCounts,
  type LogStatsBucket,
} from '@/modules/logs/api/logs'
import { currentPage, cursorForPage, goToNextPage, goToPreviousPage } from '@/modules/logs/utils/cursor-pagination'
import { highlightJson, highlightKeyword, highlightSql } from '@/modules/logs/utils/highlight'
import { createLatestRequestGuard } from '@/modules/logs/utils/latest-request'
import { pushTailEntry } from '@/modules/logs/utils/tail'
import { JOB_TRACE_PREFIX } from '@/modules/dashboard/utils/failed-jobs'
import { getApiError } from '@/shared/api/client'
import { rfc3339ToLocalInput, toRfc3339 } from '@/utils/to-rfc3339'
import { toast } from 'vue-sonner'

type TimePreset = '15m' | '1h' | '6h' | '24h' | '7d' | 'today' | 'all' | 'custom'

const route = useRoute()
const router = useRouter()

const page = ref(1)
const pageSize = ref(30)
const cursors = ref<string[]>([])
const nextCursor = ref<string | null>(null)

// 多选精确级别（为空代表全部级别）。
const selectedLevels = ref<LogLevel[]>([])
const target = ref('')
const targetMode = ref<'exact' | 'prefix'>('exact')
const keyword = ref('')
const httpStatus = ref('')
const slowOnly = ref(false)
const hideSql = ref(false)

// 时间范围：支持相对快捷窗（每次查询按精确当前时刻计算）与自定义精确绝对时间。
const timePreset = ref<TimePreset>('24h')
const customStart = ref('')
const customEnd = ref('')
const showCustomRange = ref(false)
// 直方图点击下钻的返回栈。
interface SavedTimeState {
  preset: TimePreset
  start: string
  end: string
}
const zoomStack = ref<SavedTimeState[]>([])

const logs = ref<LogEntry[]>([])
const total = ref(0)
const facetCounts = ref<LogLevelCounts | null>(null)
const targets = ref<string[]>([])
const loading = ref(true)
const statsLoading = ref(false)
const error = ref('')
const statsError = ref('')
const logsRequestGuard = createLatestRequestGuard()
const statsRequestGuard = createLatestRequestGuard()

// 列表密度与多行展开状态。
const density = ref<'compact' | 'comfortable'>('compact')
const expandedIds = ref<Set<number>>(new Set())

// 请求链路视图 & 上下文视图（互斥）。
const traceRequestId = ref('')
const isJobTrace = computed(() => traceRequestId.value.startsWith(JOB_TRACE_PREFIX))
const contextAnchor = ref<LogEntry | null>(null)

// 联动分桶直方图。
const statsBuckets = ref<LogStatsBucket[]>([])
const statsBucketSeconds = ref(3600)
const channelDropped = ref(0)

// 实时跟踪（SSE）+ 暂停/缓冲机制。
const liveTail = ref(false)
const tailPaused = ref(false)
const tailError = ref('')
const pendingTailEntries = ref<LogEntry[]>([])
let tailSource: EventSource | undefined
const TAIL_MAX_ENTRIES = 500

// 自动刷新间隔（秒，0 表示关闭，与实时跟踪互斥）。
const autoRefreshSeconds = ref(0)
let refreshTimer: ReturnType<typeof setInterval> | undefined

// 采集设置抽屉（SQL 开关 + 运行时级别覆盖）。
const captureSheetOpen = ref(false)
const sqlLogEnabled = ref(false)
const sqlLogLoading = ref(true)
const sqlLogSaving = ref(false)
const sqlLogError = ref('')
const filterOverride = ref<LogFilterOverride | null>(null)
const filterSaving = ref(false)
const filterError = ref('')
const filterCountdown = ref<number | null>(null)
let countdownTimer: ReturnType<typeof setInterval> | undefined

const LEVELS: LogLevel[] = ['ERROR', 'WARN', 'INFO', 'DEBUG', 'TRACE']

const TIME_PRESETS: Array<{ value: Exclude<TimePreset, 'custom'>, label: string }> = [
  { value: '15m', label: '15 分钟' },
  { value: '1h', label: '1 小时' },
  { value: '6h', label: '6 小时' },
  { value: '24h', label: '24 小时' },
  { value: 'today', label: '今天' },
  { value: '7d', label: '7 天' },
  { value: 'all', label: '全部' },
]

const levelMeta: Record<LogLevel, { badgeClass: string, cardClass: string, activeRing: string }> = {
  ERROR: {
    badgeClass: 'border-transparent bg-destructive/15 text-destructive',
    cardClass: 'border-destructive/30 bg-destructive/5 text-destructive hover:bg-destructive/10',
    activeRing: 'ring-2 ring-destructive border-destructive bg-destructive/12',
  },
  WARN: {
    badgeClass: 'border-transparent bg-amber-500/15 text-amber-700 dark:text-amber-400',
    cardClass: 'border-amber-500/30 bg-amber-500/5 text-amber-700 dark:text-amber-400 hover:bg-amber-500/10',
    activeRing: 'ring-2 ring-amber-500 border-amber-500 bg-amber-500/12',
  },
  INFO: {
    badgeClass: 'border-transparent bg-blue-500/15 text-blue-700 dark:text-blue-400',
    cardClass: 'border-blue-500/30 bg-blue-500/5 text-blue-700 dark:text-blue-400 hover:bg-blue-500/10',
    activeRing: 'ring-2 ring-blue-500 border-blue-500 bg-blue-500/12',
  },
  DEBUG: {
    badgeClass: 'border-transparent bg-muted text-muted-foreground',
    cardClass: 'border-border bg-muted/35 text-muted-foreground hover:bg-muted/60',
    activeRing: 'ring-2 ring-foreground/40 border-foreground/40 bg-muted',
  },
  TRACE: {
    badgeClass: 'bg-transparent text-muted-foreground',
    cardClass: 'border-border/70 bg-muted/15 text-muted-foreground hover:bg-muted/40',
    activeRing: 'ring-2 ring-foreground/30 border-foreground/30 bg-muted/50',
  },
}

// 根据当前时间模式实时解析准确的 UTC RFC 3339 区间（相对时间不截断秒数，确保最新日志零遗漏）。
function resolveTimeWindow(): { start?: string, end?: string, statsHours: number } {
  if (timePreset.value === 'all')
    return { statsHours: 0 }
  if (timePreset.value === 'custom') {
    return {
      start: toRfc3339(customStart.value),
      end: toRfc3339(customEnd.value),
      statsHours: 24,
    }
  }
  const now = dayjs()
  const from = timePreset.value === 'today'
    ? now.startOf('day')
    : timePreset.value === '15m'
      ? now.subtract(15, 'minute')
      : timePreset.value === '1h'
        ? now.subtract(1, 'hour')
        : timePreset.value === '6h'
          ? now.subtract(6, 'hour')
          : timePreset.value === '7d'
            ? now.subtract(7, 'day')
            : now.subtract(24, 'hour')
  const statsHours = timePreset.value === '7d' ? 168 : timePreset.value === '6h' ? 6 : timePreset.value === '1h' || timePreset.value === '15m' ? 1 : 24
  return {
    start: from.toDate().toISOString().replace('.000Z', 'Z'),
    // 相对时间窗口不传固定 end（列表可直达此刻最新日志）；直方图用当前时刻作右边界便于补零。
    end: undefined,
    statsHours,
  }
}

function buildFilterParams(includeTime = true): LogFilterParams & { statsHours: number } {
  const { start, end, statsHours } = includeTime ? resolveTimeWindow() : { start: undefined, end: undefined, statsHours: 24 }
  const levels = selectedLevels.value.length > 0 ? selectedLevels.value.join(',') : undefined
  const exactTarget = targetMode.value === 'exact' && target.value ? target.value : undefined
  const targetPrefix = targetMode.value === 'prefix' && target.value ? target.value : undefined
  // 精确选了 sqlx::query 时不可同时排除它（后端互斥校验）。
  const excludeTarget = hideSql.value && exactTarget !== 'sqlx::query' ? 'sqlx::query' : undefined
  return {
    levels,
    target: exactTarget,
    target_prefix: targetPrefix,
    exclude_target: excludeTarget,
    keyword: keyword.value.trim() || undefined,
    request_id: traceRequestId.value || undefined,
    slow_only: slowOnly.value || undefined,
    http_status: httpStatus.value || undefined,
    start,
    end,
    statsHours,
  }
}

// 同步筛选条件到 URL Query（支持刷新保留现场与从系统监控页跳转带参）。
function syncUrlQuery() {
  const query: Record<string, string> = {}
  if (selectedLevels.value.length > 0)
    query.levels = selectedLevels.value.join(',')
  if (target.value)
    query.target = target.value
  if (targetMode.value === 'prefix' && target.value)
    query.target_mode = 'prefix'
  if (keyword.value.trim())
    query.keyword = keyword.value.trim()
  if (httpStatus.value)
    query.http_status = httpStatus.value
  if (slowOnly.value)
    query.slow_only = '1'
  if (hideSql.value)
    query.hide_sql = '1'
  if (traceRequestId.value)
    query.request_id = traceRequestId.value
  if (timePreset.value !== '24h')
    query.range = timePreset.value
  if (timePreset.value === 'custom') {
    const startIso = toRfc3339(customStart.value)
    const endIso = toRfc3339(customEnd.value)
    if (startIso)
      query.start = startIso
    if (endIso)
      query.end = endIso
  }
  router.replace({ query }).catch(() => {})
}

function hydrateFromRouteQuery() {
  const q = route.query
  const str = (key: string) => (typeof q[key] === 'string' ? q[key] : '')
  const rawLevels = str('levels')
  if (rawLevels) {
    selectedLevels.value = rawLevels
      .split(',')
      .map(s => s.trim().toUpperCase())
      .filter((s): s is LogLevel => LEVELS.includes(s as LogLevel))
  }
  if (str('target'))
    target.value = str('target')
  if (str('target_mode') === 'prefix')
    targetMode.value = 'prefix'
  if (str('keyword'))
    keyword.value = str('keyword')
  if (str('http_status'))
    httpStatus.value = str('http_status')
  if (str('slow_only') === '1' || str('slow_only') === 'true')
    slowOnly.value = true
  if (str('hide_sql') === '1' || str('hide_sql') === 'true')
    hideSql.value = true
  if (str('request_id'))
    traceRequestId.value = str('request_id')

  const startParam = str('start')
  const endParam = str('end')
  const rangeParam = str('range') as TimePreset
  if (startParam || endParam) {
    timePreset.value = 'custom'
    showCustomRange.value = true
    customStart.value = startParam ? rfc3339ToLocalInput(startParam) : ''
    customEnd.value = endParam ? rfc3339ToLocalInput(endParam) : ''
  }
  else if (['15m', '1h', '6h', '24h', '7d', 'today', 'all'].includes(rangeParam)) {
    timePreset.value = rangeParam
  }
}

async function loadLogs(silent = false) {
  const requestSequence = logsRequestGuard.next()
  if (!silent) {
    loading.value = true
    error.value = ''
  }
  try {
    const { statsHours: _hours, ...filters } = buildFilterParams(true)
    const params = contextAnchor.value
      ? {
          page: 1,
          page_size: pageSize.value,
          around_id: contextAnchor.value.id,
          exclude_target: filters.exclude_target,
        }
      : {
          page: page.value,
          page_size: pageSize.value,
          ...filters,
          order: (traceRequestId.value ? 'asc' : 'desc') as 'asc' | 'desc',
          cursor: traceRequestId.value ? undefined : cursorForPage(cursors.value),
        }
    const result = await logsApi.list(params)
    if (!logsRequestGuard.isLatest(requestSequence))
      return
    logs.value = result.items
    if (result.total !== null)
      total.value = result.total
    nextCursor.value = result.next_cursor
  }
  catch (e) {
    if (!silent && logsRequestGuard.isLatest(requestSequence))
      error.value = getApiError(e, '加载运行日志失败')
  }
  finally {
    if (logsRequestGuard.isLatest(requestSequence))
      loading.value = false
  }
}

async function loadStats() {
  const requestSequence = statsRequestGuard.next()
  statsLoading.value = true
  statsError.value = ''
  try {
    const { statsHours, ...filters } = buildFilterParams(true)
    // 相对时间窗口给直方图补齐右边界为当前时刻，使连续补零时间轴精确贴合「此刻」。
    const statsParams = {
      ...filters,
      hours: statsHours,
      end: filters.end ?? (filters.start ? new Date().toISOString().replace('.000Z', 'Z') : undefined),
    }
    const result = await logsApi.stats(statsParams)
    if (!statsRequestGuard.isLatest(requestSequence))
      return
    statsBuckets.value = result.buckets
    statsBucketSeconds.value = result.bucket_seconds
    facetCounts.value = result.level_counts
    channelDropped.value = result.channel_dropped
  }
  catch (e) {
    if (statsRequestGuard.isLatest(requestSequence))
      statsError.value = getApiError(e, '加载日志趋势失败')
  }
  finally {
    if (statsRequestGuard.isLatest(requestSequence))
      statsLoading.value = false
  }
}

function resetToFirstPage() {
  cursors.value = []
  nextCursor.value = null
  page.value = 1
}

function applyFilter(options: { keepZoom?: boolean } = {}) {
  if (!options.keepZoom)
    zoomStack.value = []
  resetToFirstPage()
  expandedIds.value = new Set()
  syncUrlQuery()
  loadLogs()
  loadStats()
  rebuildTail()
}

function resetFilter() {
  selectedLevels.value = []
  target.value = ''
  targetMode.value = 'exact'
  keyword.value = ''
  httpStatus.value = ''
  slowOnly.value = false
  hideSql.value = false
  timePreset.value = '24h'
  customStart.value = ''
  customEnd.value = ''
  showCustomRange.value = false
  zoomStack.value = []
  traceRequestId.value = ''
  contextAnchor.value = null
  resetToFirstPage()
  expandedIds.value = new Set()
  syncUrlQuery()
  loadLogs()
  loadStats()
  rebuildTail()
}

function selectTimePreset(preset: Exclude<TimePreset, 'custom'>) {
  timePreset.value = preset
  showCustomRange.value = false
  applyFilter()
}

function openCustomRange() {
  if (!customStart.value && !customEnd.value) {
    const now = dayjs()
    customStart.value = now.subtract(1, 'hour').format('YYYY-MM-DDTHH:mm:ss')
    customEnd.value = now.format('YYYY-MM-DDTHH:mm:ss')
  }
  timePreset.value = 'custom'
  showCustomRange.value = true
}

function applyCustomRange() {
  timePreset.value = 'custom'
  // 历史固定区间不支持实时跟踪，自动关闭避免语义冲突。
  if (customEnd.value && liveTail.value)
    liveTail.value = false
  applyFilter()
}

// 直方图点击下钻：保存当前时间范围进栈并切入目标桶区间。
function handleHistogramZoom(range: { start: string, end: string }) {
  zoomStack.value.push({
    preset: timePreset.value,
    start: customStart.value,
    end: customEnd.value,
  })
  timePreset.value = 'custom'
  showCustomRange.value = true
  customStart.value = rfc3339ToLocalInput(range.start)
  customEnd.value = rfc3339ToLocalInput(range.end)
  if (liveTail.value)
    liveTail.value = false
  applyFilter({ keepZoom: true })
}

function handleHistogramZoomBack() {
  const previous = zoomStack.value.pop()
  if (!previous)
    return
  timePreset.value = previous.preset
  customStart.value = previous.start
  customEnd.value = previous.end
  showCustomRange.value = previous.preset === 'custom'
  applyFilter({ keepZoom: true })
}

// 多选精确级别切换。
function toggleLevel(level: LogLevel) {
  const idx = selectedLevels.value.indexOf(level)
  if (idx >= 0) {
    selectedLevels.value = selectedLevels.value.filter(l => l !== level)
  }
  else {
    selectedLevels.value = [...selectedLevels.value, level]
  }
  applyFilter()
}

// 快捷排障预设。
const isErrorOnlyPreset = computed(() =>
  selectedLevels.value.length === 1 && selectedLevels.value[0] === 'ERROR',
)

function toggleErrorOnlyPreset() {
  selectedLevels.value = isErrorOnlyPreset.value ? [] : ['ERROR']
  applyFilter()
}

function toggleSlowPreset() {
  slowOnly.value = !slowOnly.value
  applyFilter()
}

function toggleStatusPreset(code: '5xx' | '4xx') {
  httpStatus.value = httpStatus.value === code ? '' : code
  applyFilter()
}

function toggleHideSql() {
  hideSql.value = !hideSql.value
  if (hideSql.value && target.value === 'sqlx::query')
    target.value = ''
  applyFilter()
}

// 字段快捷筛选（+ 仅看此项 / - 排除此项）。
function quickIncludeTarget(value: string) {
  target.value = value
  targetMode.value = 'exact'
  if (value === 'sqlx::query')
    hideSql.value = false
  applyFilter()
}

function quickExcludeSql() {
  hideSql.value = true
  if (target.value === 'sqlx::query')
    target.value = ''
  applyFilter()
}

function quickFilterKeyword(value: string) {
  keyword.value = value
  applyFilter()
}

function quickFilterStatus(status: number) {
  httpStatus.value = String(status)
  applyFilter()
}

// 请求链路视图 & 上下文视图。
function enterTrace(requestId: string) {
  traceRequestId.value = requestId
  contextAnchor.value = null
  resetToFirstPage()
  expandedIds.value = new Set()
  syncUrlQuery()
  loadLogs()
  loadStats()
  rebuildTail()
}

function exitTrace() {
  traceRequestId.value = ''
  resetToFirstPage()
  syncUrlQuery()
  loadLogs()
  loadStats()
  rebuildTail()
}

function enterContext(entry: LogEntry) {
  contextAnchor.value = entry
  traceRequestId.value = ''
  if (liveTail.value)
    liveTail.value = false
  resetToFirstPage()
  expandedIds.value = new Set()
  loadLogs()
}

function exitContext() {
  contextAnchor.value = null
  resetToFirstPage()
  loadLogs()
}

// 导出当前筛选结果（浏览器直下）。
function exportLogs(format: 'jsonl' | 'csv' | 'text') {
  const { statsHours: _hours, ...filters } = buildFilterParams(true)
  const url = logsApi.buildExportUrl({
    ...filters,
    format,
    limit: 2000,
    order: traceRequestId.value ? 'asc' : 'desc',
  })
  const link = document.createElement('a')
  link.href = url
  link.download = ''
  document.body.appendChild(link)
  link.click()
  link.remove()
  toast.success(`正在导出 ${format.toUpperCase()} 日志…`)
}

// 分页导航。
const isFirstPage = computed(() =>
  traceRequestId.value ? page.value <= 1 : cursors.value.length === 0,
)
const displayPage = computed(() =>
  traceRequestId.value ? page.value : currentPage(cursors.value),
)
const canGoPrevious = computed(() =>
  traceRequestId.value ? page.value > 1 : cursors.value.length > 0,
)
const canGoNext = computed(() =>
  traceRequestId.value
    ? page.value * pageSize.value < total.value
    : nextCursor.value != null,
)

function previousPage() {
  if (loading.value || !canGoPrevious.value)
    return
  if (traceRequestId.value)
    page.value -= 1
  else
    goToPreviousPage(cursors.value)
  expandedIds.value = new Set()
  loadLogs()
}

function nextPage() {
  if (loading.value || !canGoNext.value)
    return
  if (traceRequestId.value)
    page.value += 1
  else
    goToNextPage(cursors.value, nextCursor.value)
  expandedIds.value = new Set()
  loadLogs()
}

watch(pageSize, () => {
  resetToFirstPage()
  loadLogs()
})

// 实时跟踪是否可用：固定历史区间或上下文视图下禁用。
const canLiveTail = computed(() =>
  !contextAnchor.value && !(timePreset.value === 'custom' && Boolean(customEnd.value)),
)

function closeTail() {
  tailSource?.close()
  tailSource = undefined
}

function flushPendingTail() {
  if (pendingTailEntries.value.length === 0)
    return
  // 按原始顺序依次前插，确保最新的在最上面。
  for (const entry of pendingTailEntries.value) {
    if (pushTailEntry(logs.value, entry, TAIL_MAX_ENTRIES))
      total.value += 1
  }
  pendingTailEntries.value = []
}

function openTail() {
  closeTail()
  tailError.value = ''
  pendingTailEntries.value = []
  const { statsHours: _hours, start: _s, end: _e, ...tailFilters } = buildFilterParams(false)
  const source = new EventSource(logsApi.buildTailUrl(tailFilters))
  tailSource = source
  source.addEventListener('log', (event) => {
    try {
      const entry = JSON.parse((event as MessageEvent).data) as LogEntry
      // 暂停中、不在第 1 页或用户正在展开查看详情时先缓冲，不粗暴顶走当前阅读位置。
      if (tailPaused.value || !isFirstPage.value || expandedIds.value.size > 0) {
        if (!pendingTailEntries.value.some(item => item.id === entry.id))
          pendingTailEntries.value.push(entry)
        return
      }
      if (!pushTailEntry(logs.value, entry, TAIL_MAX_ENTRIES))
        return
      total.value += 1
    }
    catch {
      // 单条解析失败忽略。
    }
  })
  source.addEventListener('error', (event) => {
    if (event instanceof MessageEvent) {
      tailError.value = (event as MessageEvent).data || '实时跟踪出现异常'
      return
    }
    if (source.readyState === EventSource.CLOSED) {
      tailError.value = '实时跟踪连接已断开，请重新登录后重试'
      liveTail.value = false
    }
    else {
      tailError.value = '实时跟踪连接中断，正在自动重连并补齐断开窗口…'
    }
  })
}

function rebuildTail() {
  if (liveTail.value)
    openTail()
}

watch(liveTail, (enabled) => {
  if (enabled) {
    if (!canLiveTail.value) {
      liveTail.value = false
      return
    }
    autoRefreshSeconds.value = 0
    tailPaused.value = false
    openTail()
  }
  else {
    closeTail()
    pendingTailEntries.value = []
    tailError.value = ''
  }
})

watch(tailPaused, (paused) => {
  if (!paused && isFirstPage.value && expandedIds.value.size === 0)
    flushPendingTail()
})

watch(autoRefreshSeconds, (seconds) => {
  if (refreshTimer) {
    clearInterval(refreshTimer)
    refreshTimer = undefined
  }
  if (seconds > 0) {
    if (liveTail.value)
      liveTail.value = false
    refreshTimer = setInterval(() => {
      if (isFirstPage.value && !contextAnchor.value && expandedIds.value.size === 0) {
        loadLogs(true)
        loadStats()
      }
    }, seconds * 1000)
  }
})

// 采集设置加载与保存。
async function loadTargets() {
  try {
    const result = await logsApi.targets()
    targets.value = result.items
  }
  catch {}
}

async function loadSqlLog() {
  sqlLogLoading.value = true
  sqlLogError.value = ''
  try {
    const result = await logsApi.getSqlLog()
    sqlLogEnabled.value = result.enabled
  }
  catch (e) {
    sqlLogError.value = getApiError(e, 'SQL 日志状态加载失败')
  }
  finally {
    sqlLogLoading.value = false
  }
}

async function toggleSqlLog(enabled: boolean) {
  if (sqlLogSaving.value)
    return
  sqlLogSaving.value = true
  sqlLogError.value = ''
  try {
    const result = await logsApi.setSqlLog(enabled)
    sqlLogEnabled.value = result.enabled
    toast.success(result.enabled ? 'SQL 日志已开启' : 'SQL 日志已关闭')
  }
  catch (e) {
    toast.error(getApiError(e, 'SQL 日志开关保存失败'))
  }
  finally {
    sqlLogSaving.value = false
  }
}

function syncOverrideState(override: LogFilterOverride) {
  filterOverride.value = override.directives ? override : null
  filterCountdown.value = override.directives ? override.restore_seconds_remaining : null
  if (countdownTimer) {
    clearInterval(countdownTimer)
    countdownTimer = undefined
  }
  if (filterCountdown.value != null) {
    countdownTimer = setInterval(() => {
      const current = filterCountdown.value
      if (current == null) {
        if (countdownTimer) {
          clearInterval(countdownTimer)
          countdownTimer = undefined
        }
        return
      }
      const next = current - 1
      filterCountdown.value = next > 0 ? next : 0
      if (next <= 0) {
        if (countdownTimer) {
          clearInterval(countdownTimer)
          countdownTimer = undefined
        }
        loadFilterOverride()
      }
    }, 1000)
  }
}

async function loadFilterOverride() {
  try {
    syncOverrideState(await logsApi.getFilterOverride())
  }
  catch {}
}

async function applyFilterOverride(payload: { directives: string, restoreMinutes: string }) {
  if (filterSaving.value)
    return
  filterSaving.value = true
  filterError.value = ''
  try {
    const input: { directives: string, restore_minutes?: number } = {
      directives: payload.directives.trim(),
    }
    if (payload.restoreMinutes)
      input.restore_minutes = Number(payload.restoreMinutes)
    syncOverrideState(await logsApi.setFilterOverride(input))
    toast.success('级别覆盖已应用')
  }
  catch (e) {
    filterError.value = getApiError(e, '级别覆盖保存失败')
  }
  finally {
    filterSaving.value = false
  }
}

async function clearFilterOverride() {
  if (filterSaving.value)
    return
  filterSaving.value = true
  filterError.value = ''
  try {
    syncOverrideState(await logsApi.setFilterOverride({ directives: '' }))
    toast.success('级别覆盖已清除')
  }
  catch (e) {
    filterError.value = getApiError(e, '级别覆盖清除失败')
  }
  finally {
    filterSaving.value = false
  }
}

const hasActiveCaptureConfig = computed(() =>
  sqlLogEnabled.value || Boolean(filterOverride.value) || channelDropped.value > 0,
)

// 行格式化与结构化字段提炼。
function formatTimeMs(value: string) {
  const parsed = dayjs(value)
  return parsed.isValid() ? parsed.format('HH:mm:ss.SSS') : '-'
}

function formatFullTime(value: string) {
  const parsed = dayjs(value)
  return parsed.isValid() ? parsed.format('YYYY-MM-DD HH:mm:ss.SSS') : '-'
}

function toggleExpand(entry: LogEntry) {
  const next = new Set(expandedIds.value)
  if (next.has(entry.id))
    next.delete(entry.id)
  else
    next.add(entry.id)
  expandedIds.value = next
}

function extractHttpStatus(entry: LogEntry): number | null {
  const raw = entry.fields.status
  if (typeof raw === 'number' && Number.isFinite(raw))
    return raw
  if (typeof raw === 'string' && /^\d{3}$/.test(raw))
    return Number(raw)
  return null
}

function statusBadgeClass(status: number): string {
  if (status >= 500)
    return 'bg-destructive/15 text-destructive border-transparent'
  if (status >= 400)
    return 'bg-amber-500/15 text-amber-700 dark:text-amber-400 border-transparent'
  if (status >= 300)
    return 'bg-blue-500/15 text-blue-700 dark:text-blue-400 border-transparent'
  return 'bg-emerald-500/15 text-emerald-700 dark:text-emerald-400 border-transparent'
}

function extractLatencyMs(entry: LogEntry): number | null {
  const raw = entry.fields.latency_ms
  if (typeof raw === 'number' && Number.isFinite(raw))
    return raw
  if (typeof raw === 'string' && /^\d+(?:\.\d+)?$/.test(raw))
    return Number(raw)
  return null
}

function latencyBadgeClass(ms: number): string {
  if (ms >= 1000)
    return 'bg-destructive/15 text-destructive'
  if (ms >= 500)
    return 'bg-amber-500/15 text-amber-700 dark:text-amber-400'
  return 'bg-muted text-muted-foreground'
}

function extractSqlElapsed(entry: LogEntry): string {
  if (entry.target !== 'sqlx::query')
    return ''
  const raw = entry.fields.elapsed
  return typeof raw === 'string' ? raw : ''
}

function extractSqlRows(entry: LogEntry): number | null {
  if (entry.target !== 'sqlx::query')
    return null
  const raw = entry.fields.rows_affected ?? entry.fields.rows_returned
  return typeof raw === 'number' ? raw : null
}

function httpRequestParts(entry: LogEntry): { method: string, path: string, query: string } | null {
  const method = entry.fields['http.method']
  const path = entry.fields['http.path']
  if (typeof method !== 'string' || typeof path !== 'string')
    return null
  const query = typeof entry.fields['http.query'] === 'string' ? entry.fields['http.query'] : ''
  return { method, path, query }
}

function backgroundJobParts(entry: LogEntry): { kind: string, id: number | null } | null {
  const kind = entry.fields['job.kind']
  if (typeof kind !== 'string' || !kind)
    return null
  const rawId = entry.fields['job.id']
  const id = typeof rawId === 'number' && Number.isFinite(rawId) ? rawId : null
  return { kind, id }
}

function rowMessage(entry: LogEntry) {
  if (entry.message)
    return entry.message
  const summary = entry.fields.summary
  return typeof summary === 'string' ? summary : ''
}

function sqlStatement(entry: LogEntry) {
  if (entry.target !== 'sqlx::query')
    return ''
  const statement = entry.fields['db.statement']
  if (typeof statement === 'string' && statement.trim())
    return statement.trim()
  const summary = entry.fields.summary
  return typeof summary === 'string' ? summary.trim() : ''
}

function sqlParameters(entry: LogEntry) {
  if (entry.target !== 'sqlx::query')
    return ''
  const params = entry.fields['db.parameters']
  return typeof params === 'string' && params.trim() ? params.trim() : ''
}

function displayFields(entry: LogEntry, hasSql: boolean) {
  if (!hasSql)
    return entry.fields
  const {
    'db.statement': _statement,
    'db.parameters': _parameters,
    summary: _summary,
    ...rest
  } = entry.fields
  return rest
}

// 请求链路视图下计算每条日志相对起点的时间偏移（+Δms）与耗时瀑布占比。
const traceTiming = computed(() => {
  if (!traceRequestId.value || logs.value.length === 0)
    return null
  const times = logs.value.map(e => dayjs(e.ts).valueOf())
  const startMs = Math.min(...times)
  const endMs = Math.max(...times)
  const spanMs = Math.max(1, endMs - startMs)
  return { startMs, spanMs }
})

const logRows = computed(() => {
  const kw = keyword.value.trim()
  const timing = traceTiming.value
  return logs.value.map((entry) => {
    const sql = sqlStatement(entry)
    const fields = displayFields(entry, Boolean(sql))
    const message = rowMessage(entry)
    const http = httpRequestParts(entry)
    const job = backgroundJobParts(entry)
    const status = extractHttpStatus(entry)
    const latencyMs = extractLatencyMs(entry)
    const entryMs = dayjs(entry.ts).valueOf()
    const traceOffsetMs = timing ? Math.max(0, entryMs - timing.startMs) : null
    const traceOffsetPct = timing && traceOffsetMs !== null
      ? Math.min(100, (traceOffsetMs / timing.spanMs) * 100)
      : 0
    return {
      entry,
      timeText: formatTimeMs(entry.ts),
      fullTimeText: formatFullTime(entry.ts),
      message,
      highlightedMessage: highlightKeyword(message, kw),
      http,
      job,
      status,
      latencyMs,
      sql,
      sqlParams: sqlParameters(entry),
      sqlElapsed: extractSqlElapsed(entry),
      sqlRows: extractSqlRows(entry),
      fields,
      hasFields: Object.keys(fields).length > 0,
      traceOffsetMs,
      traceOffsetPct,
    }
  })
})

const copiedKey = ref('')
let copiedTimer: ReturnType<typeof setTimeout> | undefined

async function copyText(key: string, text: string) {
  try {
    await navigator.clipboard.writeText(text)
    copiedKey.value = key
    if (copiedTimer)
      clearTimeout(copiedTimer)
    copiedTimer = setTimeout(() => (copiedKey.value = ''), 2000)
  }
  catch {
    copiedKey.value = ''
  }
}

onMounted(() => {
  hydrateFromRouteQuery()
  loadLogs()
  loadStats()
  loadTargets()
  loadSqlLog()
  loadFilterOverride()
})

onBeforeUnmount(() => {
  logsRequestGuard.invalidate()
  statsRequestGuard.invalidate()
  if (refreshTimer)
    clearInterval(refreshTimer)
  if (copiedTimer)
    clearTimeout(copiedTimer)
  if (countdownTimer)
    clearInterval(countdownTimer)
  closeTail()
})
</script>

<template>
  <BasicPage title="运行日志" description="结构化检索、联动趋势下钻、请求链路耗时与实时流式跟踪。">
    <template #actions>
      <div class="flex flex-wrap items-center gap-2">
        <!-- 实时跟踪开关按钮 -->
        <Button
          :variant="liveTail ? 'default' : 'outline'"
          size="sm"
          class="h-8 gap-1.5 text-xs"
          :disabled="!canLiveTail"
          :title="canLiveTail ? '通过 SSE 实时推送匹配筛选条件的新日志' : '固定历史时间段或上下文模式下不支持实时跟踪'"
          @click="liveTail = !liveTail"
        >
          <span v-if="liveTail" class="relative flex size-2">
            <span class="absolute inline-flex size-full animate-ping rounded-full bg-emerald-300 opacity-75" />
            <span class="relative inline-flex size-2 rounded-full bg-emerald-400" />
          </span>
          <RadioIcon v-else class="size-3.5" />
          {{ liveTail ? '实时跟踪中' : '实时跟踪' }}
        </Button>

        <!-- 自动刷新选择器 -->
        <Select
          :model-value="String(autoRefreshSeconds)"
          :disabled="liveTail"
          @update:model-value="(val) => { autoRefreshSeconds = Number(val ?? 0) }"
        >
          <SelectTrigger size="sm" class="h-8 w-28 text-xs" aria-label="自动刷新间隔">
            <RefreshCwIcon class="mr-1 size-3 text-muted-foreground" :class="autoRefreshSeconds > 0 ? 'animate-spin' : ''" />
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="0">手动刷新</SelectItem>
            <SelectItem value="5">每 5 秒</SelectItem>
            <SelectItem value="15">每 15 秒</SelectItem>
            <SelectItem value="30">每 30 秒</SelectItem>
          </SelectContent>
        </Select>

        <!-- 导出菜单 -->
        <DropdownMenu>
          <DropdownMenuTrigger as-child>
            <Button variant="outline" size="sm" class="h-8 gap-1.5 text-xs">
              <DownloadIcon class="size-3.5" />
              导出
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end">
            <DropdownMenuItem @click="exportLogs('jsonl')">
              导出 JSONL（结构化，适合 jq 分析）
            </DropdownMenuItem>
            <DropdownMenuItem @click="exportLogs('csv')">
              导出 CSV（表格分析）
            </DropdownMenuItem>
            <DropdownMenuItem @click="exportLogs('text')">
              导出纯文本（.log）
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>

        <!-- 采集设置抽屉入口 -->
        <Button
          variant="outline"
          size="sm"
          class="relative h-8 gap-1.5 text-xs"
          @click="captureSheetOpen = true"
        >
          <SlidersHorizontalIcon class="size-3.5" />
          采集设置
          <span
            v-if="hasActiveCaptureConfig"
            class="size-1.5 rounded-full bg-emerald-500"
            title="已开启 SQL 日志或运行时级别覆盖"
          />
        </Button>
      </div>
    </template>

    <!-- 时间选择条 + 联动直方图 -->
    <div class="space-y-3">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex flex-wrap items-center gap-1.5">
          <ClockIcon class="size-3.5 text-muted-foreground" />
          <Button
            v-for="item in TIME_PRESETS"
            :key="item.value"
            :variant="timePreset === item.value ? 'default' : 'outline'"
            size="sm"
            class="h-7 px-2.5 text-xs"
            @click="selectTimePreset(item.value)"
          >
            {{ item.label }}
          </Button>
          <Button
            :variant="timePreset === 'custom' ? 'default' : 'outline'"
            size="sm"
            class="h-7 gap-1 px-2.5 text-xs"
            @click="openCustomRange"
          >
            <CalendarClockIcon class="size-3" />
            自定义
          </Button>
        </div>

        <Button
          variant="ghost"
          size="sm"
          class="h-7 gap-1.5 text-xs text-muted-foreground"
          :disabled="loading"
          @click="() => { loadLogs(); loadStats() }"
        >
          <RefreshCwIcon class="size-3.5" :class="loading ? 'animate-spin' : ''" />
          刷新
        </Button>
      </div>

      <!-- 自定义精确绝对时间（支持到秒，本地时区准确转 UTC） -->
      <div
        v-if="showCustomRange"
        class="flex flex-wrap items-center gap-2 rounded-lg border bg-card px-3 py-2.5 text-xs"
      >
        <span class="text-muted-foreground">开始（本地时间）</span>
        <Input v-model="customStart" type="datetime-local" step="1" class="h-8 w-52 text-xs tabular-nums" />
        <span class="text-muted-foreground">结束</span>
        <Input v-model="customEnd" type="datetime-local" step="1" class="h-8 w-52 text-xs tabular-nums" />
        <Button size="sm" class="h-8 text-xs" @click="applyCustomRange">
          应用时间范围
        </Button>
      </div>

      <!-- 连续补零联动直方图（点击柱条下钻） -->
      <LogHistogram
        :buckets="statsBuckets"
        :bucket-seconds="statsBucketSeconds"
        :loading="statsLoading"
        :can-zoom-back="zoomStack.length > 0"
        @zoom="handleHistogramZoom"
        @zoom-back="handleHistogramZoomBack"
      />

      <div
        v-if="statsError"
        class="flex flex-wrap items-center gap-2 rounded-lg border border-destructive/30 bg-destructive/5 px-3 py-2 text-xs"
        role="alert"
      >
        <AlertCircleIcon class="size-3.5 shrink-0 text-destructive" />
        <span class="min-w-0 flex-1 text-destructive">
          {{ statsError }}<template v-if="statsBuckets.length > 0">，当前显示上一次成功的趋势结果。</template>
        </span>
        <Button
          variant="outline"
          size="sm"
          class="h-7 gap-1.5 px-2.5 text-xs"
          :disabled="statsLoading"
          @click="loadStats()"
        >
          <RefreshCwIcon class="size-3.5" :class="statsLoading ? 'animate-spin' : ''" />
          重试趋势查询
        </Button>
      </div>

      <!-- 5 级可点击分面计数芯片（支持精确多选） -->
      <div v-if="facetCounts" class="grid grid-cols-2 gap-2.5 sm:grid-cols-5">
        <button
          v-for="item in LEVELS"
          :key="item"
          type="button"
          class="flex cursor-pointer items-center justify-between rounded-lg border px-3 py-2 text-left transition-all"
          :class="selectedLevels.includes(item) ? levelMeta[item].activeRing : levelMeta[item].cardClass"
          @click="toggleLevel(item)"
        >
          <div>
            <p class="flex items-center gap-1.5 text-xs font-medium">
              {{ item }}
              <CheckIcon v-if="selectedLevels.includes(item)" class="size-3.5" />
            </p>
            <p class="mt-0.5 text-lg font-semibold leading-tight tabular-nums">
              {{ facetCounts[item].toLocaleString() }}
            </p>
          </div>
          <span class="text-[10px] opacity-60">
            {{ selectedLevels.includes(item) ? '已选' : '点击筛选' }}
          </span>
        </button>
      </div>
    </div>

    <Card class="gap-0 overflow-hidden py-0 shadow-none">
      <CardHeader class="gap-3 border-b p-4">
        <!-- 主筛选行 -->
        <div class="flex flex-wrap items-center gap-2">
          <div class="relative min-w-56 flex-1">
            <SearchIcon class="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" />
            <Input
              id="log-keyword"
              v-model="keyword"
              placeholder="搜索日志内容、SQL 语句、路径或字段值（回车查询）"
              class="h-8 pl-8 pr-7 text-xs"
              @keyup.enter="applyFilter()"
            />
            <button
              v-if="keyword"
              type="button"
              class="absolute right-2 top-1/2 -translate-y-1/2 text-muted-foreground hover:text-foreground"
              aria-label="清空关键词"
              @click="keyword = ''; applyFilter()"
            >
              <XIcon class="size-3.5" />
            </button>
          </div>

          <!-- 来源模块 + 精确/前缀切换 -->
          <div class="flex items-center gap-1">
            <Select
              :model-value="target || '__all__'"
              @update:model-value="(val) => { target = val === '__all__' ? '' : String(val ?? ''); applyFilter() }"
            >
              <SelectTrigger id="log-target" size="sm" class="h-8 w-44 text-xs">
                <SelectValue placeholder="来源模块：全部" />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="__all__">全部模块</SelectItem>
                <SelectItem v-for="item in targets" :key="item" :value="item">
                  {{ item }}
                </SelectItem>
              </SelectContent>
            </Select>
            <Button
              v-if="target"
              variant="outline"
              size="sm"
              class="h-8 px-2 text-[11px]"
              :title="targetMode === 'prefix' ? '当前按模块前缀匹配（含子模块），点击切为精确匹配' : '当前精确匹配该模块，点击切为前缀匹配'"
              @click="targetMode = targetMode === 'exact' ? 'prefix' : 'exact'; applyFilter()"
            >
              {{ targetMode === 'prefix' ? '前缀' : '精确' }}
            </Button>
          </div>

          <!-- HTTP 状态码快捷筛选 -->
          <Select
            :model-value="httpStatus || '__all__'"
            @update:model-value="(val) => { httpStatus = val === '__all__' ? '' : String(val ?? ''); applyFilter() }"
          >
            <SelectTrigger size="sm" class="h-8 w-28 text-xs" aria-label="HTTP 状态码">
              <SelectValue placeholder="状态码" />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="__all__">全部状态</SelectItem>
              <SelectItem value="5xx">5xx 服务端错</SelectItem>
              <SelectItem value="4xx">4xx 客户端错</SelectItem>
              <SelectItem value="3xx">3xx 重定向</SelectItem>
              <SelectItem value="2xx">2xx 成功</SelectItem>
            </SelectContent>
          </Select>

          <Button size="sm" class="h-8 gap-1 text-xs" @click="applyFilter()">
            <SearchIcon class="size-3.5" />
            查询
          </Button>
          <Button variant="ghost" size="sm" class="h-8 gap-1 text-xs" @click="resetFilter">
            <RotateCcwIcon class="size-3.5" />
            重置
          </Button>
        </div>

        <!-- 快捷排障预设条 + 密度切换 -->
        <div class="flex flex-wrap items-center justify-between gap-2 text-xs">
          <div class="flex flex-wrap items-center gap-1.5">
            <span class="flex items-center gap-1 text-muted-foreground">
              <FilterIcon class="size-3" />
              排障预设：
            </span>
            <Button
              :variant="isErrorOnlyPreset ? 'destructive' : 'outline'"
              size="sm"
              class="h-6 px-2 text-[11px]"
              @click="toggleErrorOnlyPreset"
            >
              仅 ERROR
            </Button>
            <Button
              :variant="slowOnly ? 'default' : 'outline'"
              size="sm"
              class="h-6 gap-1 px-2 text-[11px]"
              @click="toggleSlowPreset"
            >
              <FlameIcon class="size-3" />
              慢请求 / 慢 SQL
            </Button>
            <Button
              :variant="httpStatus === '5xx' ? 'destructive' : 'outline'"
              size="sm"
              class="h-6 px-2 text-[11px]"
              @click="toggleStatusPreset('5xx')"
            >
              5xx 异常
            </Button>
            <Button
              :variant="httpStatus === '4xx' ? 'default' : 'outline'"
              size="sm"
              class="h-6 px-2 text-[11px]"
              @click="toggleStatusPreset('4xx')"
            >
              4xx 错误
            </Button>
            <Button
              :variant="hideSql ? 'secondary' : 'outline'"
              size="sm"
              class="h-6 gap-1 px-2 text-[11px]"
              @click="toggleHideSql"
            >
              <EyeOffIcon class="size-3" />
              {{ hideSql ? '已隐藏 SQL' : '隐藏 SQL' }}
            </Button>
            <Button
              v-if="selectedLevels.length > 0"
              variant="ghost"
              size="sm"
              class="h-6 px-2 text-[11px] text-muted-foreground"
              @click="selectedLevels = []; applyFilter()"
            >
              清除级别筛选（{{ selectedLevels.join(' / ') }}）
            </Button>
          </div>

          <div class="flex items-center gap-1">
            <Button
              variant="ghost"
              size="sm"
              class="h-6 gap-1 px-2 text-[11px] text-muted-foreground"
              :title="density === 'compact' ? '切换为舒适行高' : '切换为紧凑行高'"
              @click="density = density === 'compact' ? 'comfortable' : 'compact'"
            >
              <Rows3Icon v-if="density === 'compact'" class="size-3.5" />
              <Rows2Icon v-else class="size-3.5" />
              {{ density === 'compact' ? '紧凑视图' : '舒适视图' }}
            </Button>
          </div>
        </div>
      </CardHeader>

      <CardContent class="p-0">
        <!-- 实时跟踪横幅（含暂停/恢复与新日志缓冲提示） -->
        <div
          v-if="liveTail"
          class="flex flex-wrap items-center justify-between gap-2 border-b bg-emerald-500/5 px-4 py-2 text-xs"
        >
          <div class="flex flex-wrap items-center gap-2">
            <span class="font-medium text-emerald-700 dark:text-emerald-400">
              实时跟踪已连接（SSE 唤醒驱动）
            </span>
            <span v-if="tailError" role="alert" class="font-medium text-amber-600 dark:text-amber-400">
              {{ tailError }}
            </span>
            <span v-else-if="!isFirstPage" class="text-amber-600 dark:text-amber-400">
              当前不在第 1 页，新日志已自动缓冲
            </span>
            <span v-else-if="expandedIds.size > 0" class="text-muted-foreground">
              展开详情阅读期间新日志暂存缓冲区，不打断浏览
            </span>
          </div>
          <div class="flex items-center gap-2">
            <Button
              v-if="pendingTailEntries.length > 0"
              size="sm"
              class="h-6 gap-1 px-2.5 text-[11px]"
              @click="() => { if (!isFirstPage) { resetToFirstPage(); loadLogs() } tailPaused = false; flushPendingTail() }"
            >
              <ArrowUpIcon class="size-3" />
              收到 {{ pendingTailEntries.length }} 条新日志 · 置顶查看
            </Button>
            <Button
              variant="outline"
              size="sm"
              class="h-6 gap-1 px-2.5 text-[11px]"
              @click="tailPaused = !tailPaused"
            >
              <PlayIcon v-if="tailPaused" class="size-3" />
              <PauseIcon v-else class="size-3" />
              {{ tailPaused ? '继续滚动' : '暂停滚动' }}
            </Button>
          </div>
        </div>

        <!-- 请求 / 后台任务链路追踪横幅 -->
        <div
          v-if="traceRequestId"
          class="flex flex-wrap items-center gap-x-3 gap-y-2 border-b bg-blue-500/5 px-4 py-2.5 text-xs"
        >
          <span class="flex items-center gap-1.5 font-medium text-blue-700 dark:text-blue-400">
            <WaypointsIcon class="size-3.5" />
            {{ isJobTrace ? '正在追踪后台任务链路' : '正在追踪请求链路' }}
            <code class="rounded bg-background px-1.5 py-0.5 font-mono">{{ traceRequestId }}</code>
            （共 {{ total }} 条，按时间正序 · 含相对起点 +Δms 瀑布）
          </span>
          <Button variant="outline" size="sm" class="ml-auto h-7 text-xs" @click="exitTrace">
            退出链路视图
          </Button>
        </div>

        <!-- 上下文视图横幅 -->
        <div
          v-if="contextAnchor"
          class="flex flex-wrap items-center gap-x-3 gap-y-2 border-b bg-violet-500/5 px-4 py-2.5 text-xs"
        >
          <span class="flex items-center gap-1.5 font-medium text-violet-700 dark:text-violet-400">
            <AlignHorizontalDistributeCenterIcon class="size-3.5" />
            正在查看 {{ formatFullTime(contextAnchor.ts) }} 前后的日志现场（共 {{ total }} 条，正序）
          </span>
          <Button variant="outline" size="sm" class="ml-auto h-7 text-xs" @click="exitContext">
            退出上下文视图
          </Button>
        </div>

        <div class="relative">
          <div
            v-if="loading && logs.length > 0"
            aria-hidden="true"
            class="pointer-events-none absolute inset-x-0 top-0 z-20 h-0.5 overflow-hidden bg-primary/15"
          >
            <div class="h-full w-1/3 animate-pulse rounded-full bg-primary/70" />
          </div>

          <Table>
            <TableHeader>
              <TableRow class="hover:bg-transparent">
                <TableHead class="w-32">时间（毫秒）</TableHead>
                <TableHead v-if="traceRequestId" class="w-28">链路偏移</TableHead>
                <TableHead class="w-20">级别</TableHead>
                <TableHead class="w-44">来源模块</TableHead>
                <TableHead>日志摘要与关键指标</TableHead>
                <TableHead class="w-9" />
              </TableRow>
            </TableHeader>
            <TableBody>
              <template v-if="loading && logs.length === 0">
                <TableRow v-for="index in 8" :key="index" aria-hidden="true" class="hover:bg-transparent">
                  <TableCell class="py-2"><Skeleton class="h-4 w-24" /></TableCell>
                  <TableCell v-if="traceRequestId" class="py-2"><Skeleton class="h-4 w-16" /></TableCell>
                  <TableCell class="py-2"><Skeleton class="h-5 w-12 rounded-full" /></TableCell>
                  <TableCell class="py-2"><Skeleton class="h-4 w-32" /></TableCell>
                  <TableCell class="py-2"><Skeleton class="h-4 w-3/4 max-w-96" /></TableCell>
                  <TableCell class="py-2"><Skeleton class="ml-auto size-4 rounded" /></TableCell>
                </TableRow>
              </template>

              <TableRow v-else-if="error" class="hover:bg-transparent">
                <TableCell :colspan="traceRequestId ? 6 : 5" class="h-52 text-center">
                  <div class="mx-auto flex max-w-sm flex-col items-center gap-2.5">
                    <div class="flex size-10 items-center justify-center rounded-full bg-destructive/10 text-destructive">
                      <AlertCircleIcon class="size-5" />
                    </div>
                    <p class="text-sm font-medium text-foreground">{{ error }}</p>
                    <Button variant="outline" size="sm" @click="loadLogs()">
                      <RefreshCwIcon class="size-3.5" />
                      重试
                    </Button>
                  </div>
                </TableCell>
              </TableRow>

              <template v-else-if="logRows.length">
                <template v-for="row in logRows" :key="row.entry.id">
                  <TableRow
                    class="cursor-pointer"
                    :class="[
                      loading ? 'pointer-events-none opacity-60 transition-opacity duration-150' : '',
                      contextAnchor?.id === row.entry.id ? 'bg-violet-500/10 hover:bg-violet-500/15' : '',
                      expandedIds.has(row.entry.id) ? 'bg-muted/40' : '',
                    ]"
                    @click="toggleExpand(row.entry)"
                  >
                    <TableCell
                      class="whitespace-nowrap font-mono text-[11px] tabular-nums text-muted-foreground"
                      :class="density === 'compact' ? 'py-1.5' : 'py-2.5'"
                      :title="row.fullTimeText"
                    >
                      {{ row.timeText }}
                    </TableCell>

                    <!-- 请求链路相对耗时瀑布列 -->
                    <TableCell
                      v-if="traceRequestId"
                      class="whitespace-nowrap"
                      :class="density === 'compact' ? 'py-1.5' : 'py-2.5'"
                    >
                      <div class="space-y-1">
                        <span class="font-mono text-[11px] tabular-nums text-blue-700 dark:text-blue-400">
                          +{{ row.traceOffsetMs ?? 0 }}ms
                        </span>
                        <div class="h-1 w-20 overflow-hidden rounded-full bg-muted">
                          <div
                            class="h-full rounded-full bg-blue-500/75"
                            :style="{ width: `${Math.max(4, row.traceOffsetPct)}%` }"
                          />
                        </div>
                      </div>
                    </TableCell>

                    <TableCell :class="density === 'compact' ? 'py-1.5' : 'py-2.5'">
                      <Badge :class="levelMeta[row.entry.level].badgeClass" class="px-1.5 py-0 text-[11px]">
                        {{ row.entry.level }}
                      </Badge>
                    </TableCell>

                    <TableCell
                      class="max-w-44 truncate font-mono text-[11px] text-muted-foreground"
                      :class="density === 'compact' ? 'py-1.5' : 'py-2.5'"
                      :title="row.entry.target"
                    >
                      {{ row.entry.target }}
                    </TableCell>

                    <TableCell class="max-w-xl" :class="density === 'compact' ? 'py-1.5' : 'py-2.5'">
                      <div class="flex flex-wrap items-center gap-1.5">
                        <!-- HTTP 状态码 + 耗时 + 方法路径内联徽标 -->
                        <Badge
                          v-if="row.status !== null"
                          :class="statusBadgeClass(row.status)"
                          class="h-4.5 px-1.5 font-mono text-[10px] tabular-nums"
                        >
                          {{ row.status }}
                        </Badge>
                        <span
                          v-if="row.latencyMs !== null"
                          class="rounded px-1.5 py-0.5 font-mono text-[10px] font-medium tabular-nums"
                          :class="latencyBadgeClass(row.latencyMs)"
                        >
                          {{ row.latencyMs }}ms
                        </span>
                        <span
                          v-if="row.sqlElapsed"
                          class="rounded bg-muted px-1.5 py-0.5 font-mono text-[10px] tabular-nums text-muted-foreground"
                        >
                          SQL {{ row.sqlElapsed }}
                        </span>
                        <span
                          v-if="row.sqlRows !== null"
                          class="rounded bg-muted px-1.5 py-0.5 font-mono text-[10px] tabular-nums text-muted-foreground"
                        >
                          {{ row.sqlRows }} 行
                        </span>
                        <span
                          v-if="row.http"
                          class="max-w-72 truncate font-mono text-[11px] font-medium text-foreground/90"
                          :title="`${row.http.method} ${row.http.path}${row.http.query ? `?${row.http.query}` : ''}`"
                        >
                          {{ row.http.method }} {{ row.http.path }}
                        </span>
                        <span
                          v-if="row.job"
                          class="rounded bg-blue-500/10 px-1.5 py-0.5 font-mono text-[10px] font-medium text-blue-700 dark:text-blue-300"
                        >
                          {{ row.job.kind }}<template v-if="row.job.id !== null"> #{{ row.job.id }}</template>
                        </span>
                        <span
                          class="min-w-0 flex-1 truncate text-xs"
                          :class="row.entry.message ? 'text-foreground' : 'font-mono text-muted-foreground'"
                          :title="row.message"
                          v-html="row.highlightedMessage"
                        />
                      </div>
                    </TableCell>

                    <TableCell :class="density === 'compact' ? 'py-1.5' : 'py-2.5'">
                      <ChevronDownIcon
                        class="size-4 text-muted-foreground transition-transform"
                        :class="expandedIds.has(row.entry.id) ? 'rotate-180' : ''"
                      />
                    </TableCell>
                  </TableRow>

                  <!-- 展开详情面板（支持多行同时展开对比） -->
                  <TableRow v-if="expandedIds.has(row.entry.id)" class="bg-muted/30 hover:bg-muted/30">
                    <TableCell :colspan="traceRequestId ? 6 : 5" class="p-4">
                      <div class="mb-3 flex flex-wrap items-center justify-between gap-2 border-b pb-2.5 text-xs">
                        <div class="flex flex-wrap items-center gap-x-4 gap-y-1">
                          <span class="font-mono text-[11px] text-muted-foreground">{{ row.fullTimeText }}</span>
                          <span v-if="row.entry.span_name" class="text-muted-foreground">
                            Span: <code class="font-mono text-foreground">{{ row.entry.span_name }}</code>
                          </span>
                          <span v-if="row.entry.request_id" class="inline-flex items-center gap-1 text-muted-foreground">
                            Req: <code class="font-mono text-foreground">{{ row.entry.request_id }}</code>
                            <button
                              type="button"
                              class="rounded p-0.5 hover:bg-muted hover:text-foreground"
                              :title="copiedKey === `req-${row.entry.id}` ? '已复制' : '复制 Request ID'"
                              @click.stop="copyText(`req-${row.entry.id}`, row.entry.request_id!)"
                            >
                              <CheckIcon v-if="copiedKey === `req-${row.entry.id}`" class="size-3 text-emerald-600" />
                              <CopyIcon v-else class="size-3" />
                            </button>
                          </span>
                        </div>

                        <!-- 快捷操作：链路 / 上下文 / 字段快速筛选 -->
                        <div class="flex flex-wrap items-center gap-1.5">
                          <Button
                            v-if="row.entry.request_id && traceRequestId !== row.entry.request_id"
                            variant="outline"
                            size="sm"
                            class="h-6 gap-1 px-2 text-[11px]"
                            @click.stop="enterTrace(row.entry.request_id!)"
                          >
                            <WaypointsIcon class="size-3" />
                            请求链路
                          </Button>
                          <Button
                            v-if="!contextAnchor"
                            variant="outline"
                            size="sm"
                            class="h-6 gap-1 px-2 text-[11px]"
                            @click.stop="enterContext(row.entry)"
                          >
                            <AlignHorizontalDistributeCenterIcon class="size-3" />
                            前后上下文
                          </Button>
                          <Button
                            variant="ghost"
                            size="sm"
                            class="h-6 gap-1 px-2 text-[11px]"
                            title="只看该来源模块的日志"
                            @click.stop="quickIncludeTarget(row.entry.target)"
                          >
                            <PlusIcon class="size-3" />
                            仅看模块
                          </Button>
                          <Button
                            v-if="row.entry.target === 'sqlx::query' && !hideSql"
                            variant="ghost"
                            size="sm"
                            class="h-6 gap-1 px-2 text-[11px]"
                            @click.stop="quickExcludeSql"
                          >
                            <MinusIcon class="size-3" />
                            隐藏 SQL
                          </Button>
                          <Button
                            v-if="row.http?.path"
                            variant="ghost"
                            size="sm"
                            class="h-6 gap-1 px-2 text-[11px]"
                            @click.stop="quickFilterKeyword(row.http!.path)"
                          >
                            <PlusIcon class="size-3" />
                            筛选此路径
                          </Button>
                          <Button
                            v-if="row.status !== null"
                            variant="ghost"
                            size="sm"
                            class="h-6 gap-1 px-2 text-[11px]"
                            @click.stop="quickFilterStatus(row.status!)"
                          >
                            <PlusIcon class="size-3" />
                            状态 {{ row.status }}
                          </Button>
                        </div>
                      </div>

                      <p
                        v-if="row.message"
                        class="mb-3 whitespace-pre-wrap break-all text-xs leading-5"
                        v-html="row.highlightedMessage"
                      />

                      <!-- SQL 高亮块 -->
                      <div v-if="row.sql" class="relative mb-3">
                        <pre
                          class="max-h-56 overflow-auto whitespace-pre-wrap break-all rounded-md border bg-background p-3 pr-10 font-mono text-[11px] leading-5"
                          v-html="highlightSql(row.sql)"
                        />
                        <button
                          type="button"
                          class="absolute right-2 top-2 rounded-md p-1 text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
                          :title="copiedKey === `sql-${row.entry.id}` ? '已复制' : '复制 SQL'"
                          @click.stop="copyText(`sql-${row.entry.id}`, row.sql)"
                        >
                          <CheckIcon v-if="copiedKey === `sql-${row.entry.id}`" class="size-3.5 text-emerald-600" />
                          <CopyIcon v-else class="size-3.5" />
                        </button>
                        <p
                          v-if="row.sqlParams"
                          class="mt-1.5 break-all font-mono text-[11px] text-muted-foreground"
                          :title="row.sqlParams"
                        >
                          绑定参数：{{ row.sqlParams }}
                        </p>
                      </div>

                      <!-- 结构化 JSON 字段 -->
                      <div v-if="row.hasFields" class="relative">
                        <pre
                          class="max-h-56 overflow-auto whitespace-pre-wrap break-all rounded-md border bg-background p-3 pr-10 font-mono text-[11px] leading-5"
                          v-html="highlightJson(row.fields)"
                        />
                        <button
                          type="button"
                          class="absolute right-2 top-2 rounded-md p-1 text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
                          :title="copiedKey === `json-${row.entry.id}` ? '已复制' : '复制字段 JSON'"
                          @click.stop="copyText(`json-${row.entry.id}`, JSON.stringify(row.fields, null, 2))"
                        >
                          <CheckIcon v-if="copiedKey === `json-${row.entry.id}`" class="size-3.5 text-emerald-600" />
                          <CopyIcon v-else class="size-3.5" />
                        </button>
                      </div>
                    </TableCell>
                  </TableRow>
                </template>
              </template>

              <TableRow v-else class="hover:bg-transparent">
                <TableCell :colspan="traceRequestId ? 6 : 5" class="p-0">
                  <AppEmptyState
                    :icon="SquareTerminalIcon"
                    title="没有匹配的日志"
                    :description="isJobTrace
                      ? '未找到该任务的链路日志（可能已超日志保留期，或任务运行于链路追踪上线前）。'
                      : '尝试放宽时间范围或调整筛选条件后重试。'"
                    class="min-h-56"
                  >
                    <Button
                      v-if="isJobTrace && (customStart || customEnd)"
                      variant="outline"
                      size="sm"
                      @click="exitTrace"
                    >
                      退出链路，按当前时间窗查看
                    </Button>
                  </AppEmptyState>
                </TableCell>
              </TableRow>
            </TableBody>
          </Table>
        </div>
      </CardContent>

      <CardFooter v-if="!contextAnchor" class="h-auto flex-wrap items-center justify-between gap-x-4 gap-y-2 border-t px-4 py-3">
        <p class="text-xs text-muted-foreground tabular-nums">
          共 {{ total.toLocaleString() }} 条日志
          <template v-if="expandedIds.size > 0">
            · 已展开 {{ expandedIds.size }} 条
            <button
              type="button"
              class="ml-1 text-primary underline underline-offset-2"
              @click="expandedIds = new Set()"
            >
              全部收起
            </button>
          </template>
        </p>
        <div class="flex items-center gap-3">
          <Select
            :model-value="String(pageSize)"
            :disabled="loading"
            @update:model-value="(val) => { if (val != null) pageSize = Number(val) }"
          >
            <SelectTrigger size="sm" aria-label="每页数量" class="w-24 text-xs">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem v-for="option in [20, 30, 50, 100]" :key="option" :value="String(option)">
                {{ option }} / 页
              </SelectItem>
            </SelectContent>
          </Select>
          <div class="flex items-center gap-1">
            <Button
              variant="outline"
              size="sm"
              class="h-8"
              aria-label="上一页"
              :disabled="!canGoPrevious || loading"
              @click="previousPage"
            >
              <ChevronLeftIcon />
              上一页
            </Button>
            <span class="px-1.5 text-xs tabular-nums text-muted-foreground">第 {{ displayPage }} 页</span>
            <Button
              variant="outline"
              size="sm"
              class="h-8"
              aria-label="下一页"
              :disabled="!canGoNext || loading"
              @click="nextPage"
            >
              下一页
              <ChevronRightIcon />
            </Button>
          </div>
        </div>
      </CardFooter>
    </Card>

    <!-- 采集与运行时级别设置抽屉 -->
    <LogCaptureSheet
      v-model:open="captureSheetOpen"
      :targets="targets"
      :sql-log-enabled="sqlLogEnabled"
      :sql-log-loading="sqlLogLoading"
      :sql-log-saving="sqlLogSaving"
      :sql-log-error="sqlLogError"
      :filter-override="filterOverride"
      :filter-saving="filterSaving"
      :filter-error="filterError"
      :filter-countdown="filterCountdown"
      :channel-dropped="channelDropped"
      @toggle-sql="toggleSqlLog"
      @apply-override="applyFilterOverride"
      @clear-override="clearFilterOverride"
    />
  </BasicPage>
</template>

<route lang="yaml">
meta:
  permission: settings:manage
</route>
