<script setup lang="ts">
/**
 * 系统监控页：
 * - 单一权威采样源推送（可暂停、可调 2s/5s/10s 频率、首屏用近 10m 历史预填实时曲线）；
 * - 统一网络速率单位（MB/s ↔ Mbps）、物理/虚拟网卡区分；
 * - 主机 + aries-server HTTP 实时指标（QPS/错率/P95）+ PostgreSQL 连接池/缓存命中率；
 * - 服务端全量聚合进程表（支持搜索、单核/总核 CPU 口径切换、展开查看子 PID 与命令行）；
 * - 历史趋势图点击任意时间点一键跳转对应时段运行日志。
 */
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import dayjs from 'dayjs'
import {
  ActivityIcon,
  AlertCircleIcon,
  ArrowDownIcon,
  ArrowUpDownIcon,
  ArrowUpIcon,
  ChevronDownIcon,
  ClockIcon,
  CpuIcon,
  DatabaseIcon,
  ExternalLinkIcon,
  GaugeIcon,
  HardDriveIcon,
  LayersIcon,
  MemoryStickIcon,
  NetworkIcon,
  PauseIcon,
  PlayIcon,
  RefreshCwIcon,
  SearchIcon,
  ServerIcon,
  ThermometerIcon,
  XIcon,
} from '@lucide/vue'

import { systemApi } from '@/modules/system/api/system'
import type { HistoryBucket, ProcessGroupMetrics, SystemMetrics } from '@/modules/system/api/system'
import GaugeRing from '@/modules/system/components/GaugeRing.vue'
import Sparkline from '@/modules/system/components/Sparkline.vue'
import {
  formatBitrate,
  formatBytes,
  formatCpuPercent,
  formatDuration,
  formatPercent,
  formatRate,
  toneSolidClass,
  toneTextClass,
  usageTone,
} from '@/modules/system/utils/format'
import { AppDataTablePagination } from '@/shared/components/data-table'
import { BasicPage } from '@/components/global-layout'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardFooter, CardHeader, CardTitle } from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import { Skeleton } from '@/components/ui/skeleton'
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs'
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
import { getApiError } from '@/shared/api/client'

const router = useRouter()

// 实时序列保留点数：按 2s 推送留最近 10 分钟（300 点）。
const LIVE_POINTS = 300

type ConnectionState = 'connecting' | 'open' | 'closed' | 'paused'
const connectionState = ref<ConnectionState>('connecting')
const streamPaused = ref(false)
const streamInterval = ref<2 | 5 | 10>(2)

// 统一网络单位：字节速率（B/s, KB/s, MB/s）或比特率（Kbps, Mbps, Gbps）。
const networkUnit = ref<'bytes' | 'bits'>('bytes')
const showVirtualInterfaces = ref(false)

function formatNetworkSpeed(bytesPerSec: number): string {
  return networkUnit.value === 'bits' ? formatBitrate(bytesPerSec) : formatRate(bytesPerSec)
}

const connectionLabel = computed(() => {
  if (streamPaused.value)
    return '已暂停推送'
  if (connectionState.value === 'open')
    return `实时推送（${streamInterval.value}s）`
  if (connectionState.value === 'closed')
    return '连接已断开'
  return '连接中…'
})

const metrics = ref<SystemMetrics | null>(null)
const error = ref('')

const lastUpdated = computed(() => {
  const ts = metrics.value?.ts
  return ts ? dayjs(ts).format('HH:mm:ss') : ''
})

// 实时曲线序列（首屏用近 10 分钟历史预填，随后由 SSE 持续追加）。
const cpuSeries = ref<number[]>([])
const memorySeries = ref<number[]>([])
const netRxSeries = ref<number[]>([])
const netTxSeries = ref<number[]>([])
const liveLabels = ref<string[]>([])
let lastRecordedTs = ''

function pushBounded<T>(series: T[], value: T) {
  series.push(value)
  if (series.length > LIVE_POINTS)
    series.shift()
}

function recordSnapshot(snapshot: SystemMetrics) {
  metrics.value = snapshot
  if (snapshot.ts && snapshot.ts === lastRecordedTs)
    return
  lastRecordedTs = snapshot.ts
  pushBounded(cpuSeries.value, snapshot.cpu.percent)
  pushBounded(memorySeries.value, snapshot.memory.percent)
  pushBounded(netRxSeries.value, snapshot.network.rx_bytes_per_sec)
  pushBounded(netTxSeries.value, snapshot.network.tx_bytes_per_sec)
  pushBounded(liveLabels.value, snapshot.ts ? dayjs(snapshot.ts).format('HH:mm:ss') : '')
}

// 首屏预填近 10 分钟实时曲线，避免用户看到空白的「采样中…」。
async function seedLiveSeriesFromHistory() {
  try {
    const recent = await systemApi.history({ minutes: 10 })
    if (recent.buckets.length === 0)
      return
    cpuSeries.value = []
    memorySeries.value = []
    netRxSeries.value = []
    netTxSeries.value = []
    liveLabels.value = []
    for (const b of recent.buckets) {
      pushBounded(cpuSeries.value, b.cpu_percent)
      pushBounded(
        memorySeries.value,
        b.memory_total_bytes > 0 ? (b.memory_used_bytes / b.memory_total_bytes) * 100 : 0,
      )
      pushBounded(netRxSeries.value, b.network_rx_bytes_per_sec)
      pushBounded(netTxSeries.value, b.network_tx_bytes_per_sec)
      pushBounded(liveLabels.value, dayjs(b.bucket).format('HH:mm:ss'))
      lastRecordedTs = b.bucket
    }
  }
  catch {
    // 预填失败不阻塞实时推送。
  }
}

let source: EventSource | undefined

function closeStream() {
  source?.close()
  source = undefined
}

function openStream() {
  closeStream()
  if (streamPaused.value) {
    connectionState.value = 'paused'
    return
  }
  connectionState.value = 'connecting'
  const stream = new EventSource(systemApi.buildStreamUrl(streamInterval.value))
  source = stream
  stream.addEventListener('metrics', (event) => {
    try {
      const snapshot = JSON.parse((event as MessageEvent).data) as SystemMetrics
      recordSnapshot(snapshot)
      error.value = ''
    }
    catch {}
  })
  stream.addEventListener('error', () => {
    if (stream.readyState === EventSource.OPEN)
      connectionState.value = 'open'
    else if (stream.readyState === EventSource.CONNECTING)
      connectionState.value = 'connecting'
    else
      connectionState.value = 'closed'
  })
  stream.addEventListener('open', () => {
    connectionState.value = 'open'
  })
}

function togglePause() {
  streamPaused.value = !streamPaused.value
  if (streamPaused.value) {
    closeStream()
    connectionState.value = 'paused'
  }
  else {
    openStream()
  }
}

watch(streamInterval, () => {
  if (!streamPaused.value)
    openStream()
})

// 序列基础统计（峰值 / 均值 / 最新）。
interface SeriesSummary {
  min: number
  max: number
  avg: number
  latest: number
}

function summarizeSeries(values: number[]): SeriesSummary | null {
  if (values.length === 0)
    return null
  let min = values[0]!
  let max = values[0]!
  let sum = 0
  for (const v of values) {
    if (v < min)
      min = v
    if (v > max)
      max = v
    sum += v
  }
  return {
    min,
    max,
    avg: sum / values.length,
    latest: values[values.length - 1]!,
  }
}

const liveCpuPeak = computed(() => cpuSeries.value.length >= 2 ? Math.max(...cpuSeries.value) : null)
const liveMemoryPeak = computed(() => memorySeries.value.length >= 2 ? Math.max(...memorySeries.value) : null)

// 物理与虚拟网卡过滤。
const physicalInterfaceCount = computed(() =>
  metrics.value?.network.interfaces.filter(i => !i.is_virtual).length ?? 0,
)
const virtualInterfaceCount = computed(() =>
  metrics.value?.network.interfaces.filter(i => i.is_virtual).length ?? 0,
)
const visibleInterfaces = computed(() => {
  const all = metrics.value?.network.interfaces ?? []
  if (showVirtualInterfaces.value || physicalInterfaceCount.value === 0)
    return all
  return all.filter(i => !i.is_virtual)
})

// 历史趋势：支持 15m / 1h / 6h / 24h。
type HistoryWindowKey = '15m' | '1h' | '6h' | '24h'
const historyWindow = ref<HistoryWindowKey>('1h')
const historyBuckets = ref<HistoryBucket[]>([])
const historyLoading = ref(false)

async function loadHistory() {
  historyLoading.value = true
  try {
    const query = historyWindow.value === '15m'
      ? { minutes: 15 }
      : historyWindow.value === '1h'
        ? { hours: 1 }
        : historyWindow.value === '6h'
          ? { hours: 6 }
          : { hours: 24 }
    const history = await systemApi.history(query)
    historyBuckets.value = history.buckets
  }
  catch (e) {
    error.value = getApiError(e, '历史趋势加载失败')
  }
  finally {
    historyLoading.value = false
  }
}

function switchHistory(value: string | number) {
  historyWindow.value = String(value) as HistoryWindowKey
  loadHistory()
}

const historyCpu = computed(() => historyBuckets.value.map(b => b.cpu_percent))
const historyMemory = computed(() => historyBuckets.value.map(b => b.memory_total_bytes > 0
  ? (b.memory_used_bytes / b.memory_total_bytes) * 100
  : 0,
))
const historyNetRx = computed(() => historyBuckets.value.map(b => b.network_rx_bytes_per_sec))
const historyNetTx = computed(() => historyBuckets.value.map(b => b.network_tx_bytes_per_sec))
const historyRps = computed(() => historyBuckets.value.map(b => b.http_rps))
const historyLabels = computed(() => historyBuckets.value.map(b => dayjs(b.bucket).format('MM-DD HH:mm:ss')))
const historyNetMax = computed(() => Math.max(...historyNetRx.value, ...historyNetTx.value, 1))

const historyCpuStats = computed(() => summarizeSeries(historyCpu.value))
const historyMemoryStats = computed(() => summarizeSeries(historyMemory.value))
const historyNetRxStats = computed(() => summarizeSeries(historyNetRx.value))
const historyNetTxStats = computed(() => summarizeSeries(historyNetTx.value))
const historyRpsStats = computed(() => summarizeSeries(historyRps.value))

const historyRange = computed(() => {
  const first = historyBuckets.value[0]?.bucket
  const last = historyBuckets.value[historyBuckets.value.length - 1]?.bucket
  if (!first || !last)
    return ''
  return `${dayjs(first).format('MM-DD HH:mm')} — ${dayjs(last).format('MM-DD HH:mm')}`
})

// 监控 → 运行日志联动：点击历史趋势曲线某时刻，跳转到该点前后 5 分钟的运行日志。
function jumpToLogsAtBucket(index: number) {
  const bucket = historyBuckets.value[index]
  if (!bucket)
    return
  const center = dayjs(bucket.bucket)
  if (!center.isValid())
    return
  const start = center.subtract(5, 'minute').toDate().toISOString().replace('.000Z', 'Z')
  const end = center.add(5, 'minute').toDate().toISOString().replace('.000Z', 'Z')
  router.push({ path: '/logs', query: { start, end } })
}

function jumpToLogsForHistoryWindow() {
  const first = historyBuckets.value[0]?.bucket
  const last = historyBuckets.value[historyBuckets.value.length - 1]?.bucket
  if (first && last) {
    router.push({ path: '/logs', query: { start: first, end: last } })
    return
  }
  router.push({ path: '/logs', query: { range: historyWindow.value } })
}

function jumpToLogsWithStatus(status: '5xx' | '4xx') {
  router.push({ path: '/logs', query: { http_status: status, range: '15m' } })
}

// 磁盘使用率。
function diskPercent(disk: { used_bytes: number, total_bytes: number }) {
  if (disk.total_bytes === 0)
    return 0
  return Math.min(100, (disk.used_bytes / disk.total_bytes) * 100)
}

const diskSummaryLabel = computed(() => {
  if (!metrics.value)
    return '正在读取挂载信息'
  const count = metrics.value.disks.length
  if (count === 0)
    return '未检测到可用物理磁盘挂载点'
  const used = metrics.value.disks.reduce((acc, d) => acc + d.used_bytes, 0)
  const total = metrics.value.disks.reduce((acc, d) => acc + d.total_bytes, 0)
  return `${count} 个已去重挂载点 · 合计 ${formatBytes(used)} / ${formatBytes(total)} · 每 30 秒刷新`
})

// CPU 标签与逻辑核数。
const logicalCores = computed(() => Math.max(1, metrics.value?.cpu.per_core.length ?? 1))

const cpuCountLabel = computed(() => {
  const logical = metrics.value?.cpu.per_core.length
  if (!logical)
    return ''
  const physical = metrics.value?.cpu.physical_cores
  return physical ? `${physical} 核 · ${logical} 线程` : `${logical} 线程`
})

function formatFrequency(mhz: number | null): string {
  if (mhz == null || mhz <= 0)
    return ''
  if (mhz >= 1000)
    return `${(mhz / 1000).toFixed(2)} GHz`
  return `${mhz} MHz`
}

function tempClass(celsius: number): string {
  if (celsius >= 90)
    return 'text-destructive'
  if (celsius >= 75)
    return 'text-amber-600 dark:text-amber-400'
  return ''
}

// PostgreSQL 连接占比。
const pgConnPercent = computed(() => {
  const pg = metrics.value?.pg
  if (!pg || pg.max_connections <= 0)
    return 0
  return Math.min(100, (pg.total_connections / pg.max_connections) * 100)
})

// 进程表（服务端全量聚合，支持关键词搜索、单核/总核 CPU 切换与子 PID 展开）。
const processGroups = ref<ProcessGroupMetrics[]>([])
const totalProcessesCount = ref(0)
const totalGroupsCount = ref(0)
const processesLoading = ref(false)
const processKeyword = ref('')
const sortKey = ref<'cpu' | 'memory'>('cpu')
const sortDesc = ref(true)
// normalized = 任务管理器风格（除以逻辑核数，0–100%）；single_core = htop 风格（100% = 打满单核，可超 100%）。
const processCpuMode = ref<'normalized' | 'single_core'>('normalized')
const expandedGroups = ref<Set<string>>(new Set())

const processPage = ref(1)
const processPageSize = ref(15)

async function loadProcesses() {
  processesLoading.value = true
  try {
    const res = await systemApi.processes({
      limit: 200,
      sort: sortKey.value,
      order: sortDesc.value ? 'desc' : 'asc',
      keyword: processKeyword.value,
      grouped: true,
    })
    processGroups.value = res.groups
    totalProcessesCount.value = res.total_processes
    totalGroupsCount.value = res.total_groups
  }
  catch {
    // 进程列表加载失败保留当前数据。
  }
  finally {
    processesLoading.value = false
  }
}

function toggleSort(key: 'cpu' | 'memory') {
  if (sortKey.value === key) {
    sortDesc.value = !sortDesc.value
  }
  else {
    sortKey.value = key
    sortDesc.value = true
  }
  processPage.value = 1
  loadProcesses()
}

function applyProcessSearch() {
  processPage.value = 1
  loadProcesses()
}

function toggleExpandGroup(name: string) {
  const next = new Set(expandedGroups.value)
  if (next.has(name))
    next.delete(name)
  else
    next.add(name)
  expandedGroups.value = next
}

function displayProcessCpu(rawCpu: number): number {
  return processCpuMode.value === 'normalized' ? rawCpu / logicalCores.value : rawCpu
}

const pagedProcessGroups = computed(() => {
  const start = (processPage.value - 1) * processPageSize.value
  return processGroups.value.slice(start, start + processPageSize.value)
})

function processMemoryPercent(bytes: number): number {
  const total = metrics.value?.memory.total_bytes ?? 0
  if (total <= 0)
    return 0
  return Math.min(100, (bytes / total) * 100)
}

let processesTimer: ReturnType<typeof setInterval> | undefined

const loadStatus = computed(() => {
  if (!metrics.value)
    return null
  const { one } = metrics.value.load
  if (one === 0)
    return null
  const cores = logicalCores.value
  return {
    ratio: one / cores,
    label: one >= cores ? '偏高' : '正常',
  }
})

function formatRpsValue(val: number): string {
  if (!Number.isFinite(val))
    return '-'
  return val >= 10 ? val.toFixed(1) : val.toFixed(2)
}

function formatRps(val: number): string {
  if (!Number.isFinite(val))
    return '-'
  return `${formatRpsValue(val)}/s`
}

onMounted(async () => {
  // 先用近 10 分钟历史预填实时曲线，再拉取首帧快照并建立 SSE 流。
  await seedLiveSeriesFromHistory()
  try {
    const initial = await systemApi.get()
    recordSnapshot(initial)
  }
  catch (e) {
    error.value = getApiError(e, '系统指标加载失败')
  }
  openStream()
  loadHistory()
  loadProcesses()
  processesTimer = setInterval(() => {
    if (!streamPaused.value)
      loadProcesses()
  }, 10_000)
})

onBeforeUnmount(() => {
  closeStream()
  if (processesTimer) {
    clearInterval(processesTimer)
    processesTimer = undefined
  }
})
</script>

<template>
  <BasicPage title="系统监控" description="服务器主机、服务运行态与数据库实时指标，支持进程钻取与日志联动。" sticky>
    <template #actions>
      <div class="flex flex-wrap items-center gap-2">
        <Badge
          variant="outline"
          class="h-8 gap-2 rounded-full border-border/80 bg-card px-3 text-xs font-medium shadow-2xs"
        >
          <span class="relative flex size-2">
            <span
              v-if="connectionState === 'open' && !streamPaused"
              class="absolute inline-flex size-full animate-ping rounded-full bg-success opacity-60"
            />
            <span
              class="relative inline-flex size-2 rounded-full"
              :class="[
                streamPaused
                  ? 'bg-muted-foreground'
                  : connectionState === 'open'
                    ? 'bg-success'
                    : connectionState === 'connecting'
                      ? 'animate-pulse bg-warning'
                      : 'bg-destructive',
              ]"
            />
          </span>
          <span>{{ connectionLabel }}</span>
        </Badge>

        <!-- 网络速率单位分段切换（全页同步生效） -->
        <div
          class="inline-flex h-8 items-center rounded-lg border bg-muted/40 p-0.5"
          role="group"
          aria-label="网络速率单位"
          title="切换全页网络速率单位（字节/秒 vs 比特/秒）"
        >
          <button
            type="button"
            class="h-full rounded-md px-2.5 text-xs font-medium transition-all"
            :class="networkUnit === 'bytes' ? 'bg-background text-foreground shadow-2xs' : 'text-muted-foreground hover:text-foreground'"
            :aria-pressed="networkUnit === 'bytes'"
            @click="networkUnit = 'bytes'"
          >
            B/s
          </button>
          <button
            type="button"
            class="h-full rounded-md px-2.5 text-xs font-medium transition-all"
            :class="networkUnit === 'bits' ? 'bg-background text-foreground shadow-2xs' : 'text-muted-foreground hover:text-foreground'"
            :aria-pressed="networkUnit === 'bits'"
            @click="networkUnit = 'bits'"
          >
            bps
          </button>
        </div>

        <Select
          :model-value="String(streamInterval)"
          :disabled="streamPaused"
          @update:model-value="(val) => { streamInterval = Number(val ?? 2) as 2 | 5 | 10 }"
        >
          <SelectTrigger size="sm" class="h-8 w-28 rounded-lg bg-card text-xs shadow-2xs" aria-label="推送频率">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="2">2 秒/帧</SelectItem>
            <SelectItem value="5">5 秒/帧</SelectItem>
            <SelectItem value="10">10 秒/帧</SelectItem>
          </SelectContent>
        </Select>

        <Button
          variant="outline"
          size="sm"
          class="h-8 gap-1.5 rounded-lg bg-card px-3 text-xs shadow-2xs"
          @click="togglePause"
        >
          <PlayIcon v-if="streamPaused" :stroke-width="1.75" class="size-3.5" />
          <PauseIcon v-else :stroke-width="1.75" class="size-3.5" />
          {{ streamPaused ? '继续推送' : '暂停推送' }}
        </Button>

        <Button
          v-if="connectionState === 'closed' && !streamPaused"
          variant="outline"
          size="sm"
          class="h-8 gap-1.5 rounded-lg bg-card px-3 text-xs shadow-2xs"
          @click="openStream"
        >
          <RefreshCwIcon :stroke-width="1.75" class="size-3.5" />
          重连
        </Button>
      </div>
    </template>

    <div
      v-if="error"
      class="mb-4 flex items-center gap-2 rounded-xl border border-destructive/30 bg-destructive/10 px-4 py-3 text-sm text-destructive"
      role="alert"
    >
      <AlertCircleIcon class="size-4 shrink-0" />
      <span>{{ error }}</span>
    </div>

    <div class="space-y-8">
      <!-- 实时资源 -->
      <section class="space-y-4">
        <div class="flex flex-wrap items-end justify-between gap-3 px-0.5">
          <div class="space-y-1">
            <h2 class="text-sm font-semibold tracking-tight text-foreground">实时资源</h2>
            <p class="text-xs text-muted-foreground">物理硬件核心指标与最近 10 分钟实时走势</p>
          </div>
          <span class="text-xs tabular-nums text-muted-foreground">
            统一采样广播<template v-if="lastUpdated"> · 更新于 {{ lastUpdated }}</template>
          </span>
        </div>

        <div class="grid items-stretch gap-4 lg:grid-cols-3">
          <!-- CPU -->
          <Card class="flex h-full flex-col gap-0 overflow-hidden py-0 shadow-2xs transition-shadow duration-200 hover:shadow-sm">
            <CardHeader class="flex flex-row items-center gap-3 space-y-0 px-5 pt-5 pb-4">
              <div class="flex size-9 shrink-0 items-center justify-center rounded-xl bg-primary/10 text-primary">
                <CpuIcon :stroke-width="1.75" class="size-4" />
              </div>
              <div class="min-w-0 flex-1 space-y-1">
                <CardTitle class="text-sm font-semibold tracking-tight">处理器</CardTitle>
                <p class="truncate text-xs leading-normal text-muted-foreground" :title="metrics?.cpu.brand ?? undefined">
                  {{ metrics ? (metrics.cpu.brand || '型号未知') : '正在读取硬件信息' }}
                </p>
              </div>
              <Badge v-if="cpuCountLabel" variant="secondary" class="h-5 shrink-0 px-2 text-[11px] font-normal tabular-nums">
                {{ cpuCountLabel }}
              </Badge>
            </CardHeader>

            <CardContent class="flex flex-1 flex-col justify-between gap-5 px-5 pb-5">
              <div class="flex items-center gap-5">
                <GaugeRing
                  :percent="metrics?.cpu.percent ?? 0"
                  :tone="metrics ? usageTone(metrics.cpu.percent) : 'ok'"
                  :loading="!metrics"
                  :size="112"
                  :stroke="10"
                >
                  <Skeleton v-if="!metrics" class="h-6 w-12" />
                  <template v-else>
                    <span
                      class="text-xl font-semibold tracking-tight tabular-nums"
                      :class="toneTextClass[usageTone(metrics.cpu.percent)]"
                    >
                      {{ formatPercent(metrics.cpu.percent) }}
                    </span>
                    <span class="mt-0.5 text-[11px] text-muted-foreground">总占用</span>
                  </template>
                </GaugeRing>

                <div class="min-w-0 flex-1 space-y-2.5">
                  <div class="flex items-center justify-between gap-2 text-xs">
                    <span class="text-muted-foreground">各逻辑核</span>
                    <span
                      v-if="metrics && formatFrequency(metrics.cpu.frequency_mhz)"
                      class="font-mono text-[11px] tabular-nums text-muted-foreground"
                    >
                      {{ formatFrequency(metrics.cpu.frequency_mhz) }}
                    </span>
                  </div>
                  <div v-if="!metrics" class="flex h-14 items-end gap-1.5">
                    <Skeleton v-for="idx in 8" :key="idx" class="h-full flex-1 rounded-full" />
                  </div>
                  <div v-else class="flex h-14 items-end gap-1.5">
                    <div
                      v-for="(usage, index) in metrics.cpu.per_core"
                      :key="index"
                      class="flex h-full min-w-1 flex-1 items-end overflow-hidden rounded-full bg-muted/70 dark:bg-muted/40"
                      :title="`逻辑核 #${index + 1}：${formatPercent(usage)}`"
                    >
                      <div
                        class="w-full rounded-full transition-[height] duration-300 ease-out"
                        :class="toneSolidClass[usageTone(usage)]"
                        :style="{ height: `${Math.min(100, Math.max(usage > 0 ? 6 : 2, usage))}%` }"
                      />
                    </div>
                  </div>
                </div>
              </div>

              <div class="space-y-2 border-t border-border/60 pt-4">
                <div class="flex items-center justify-between text-xs">
                  <span class="font-medium text-foreground">最近 10 分钟</span>
                  <span class="text-[11px] tabular-nums text-muted-foreground">
                    {{ liveCpuPeak !== null ? `峰值 ${formatPercent(liveCpuPeak)}` : '等待连续采样' }}
                  </span>
                </div>
                <Sparkline
                  :points="cpuSeries"
                  :labels="liveLabels"
                  :max="100"
                  :height="52"
                  stroke="var(--primary)"
                  :format-value="formatPercent"
                />
                <div class="flex justify-between text-[10px] tabular-nums text-muted-foreground/80">
                  <span>-10 分钟</span>
                  <span>现在</span>
                </div>
              </div>
            </CardContent>
          </Card>

          <!-- 内存 -->
          <Card class="flex h-full flex-col gap-0 overflow-hidden py-0 shadow-2xs transition-shadow duration-200 hover:shadow-sm">
            <CardHeader class="flex flex-row items-center gap-3 space-y-0 px-5 pt-5 pb-4">
              <div class="flex size-9 shrink-0 items-center justify-center rounded-xl bg-info/10 text-info">
                <MemoryStickIcon :stroke-width="1.75" class="size-4" />
              </div>
              <div class="min-w-0 flex-1 space-y-1">
                <CardTitle class="text-sm font-semibold tracking-tight">内存</CardTitle>
                <p class="truncate text-xs leading-normal text-muted-foreground">
                  {{ metrics && metrics.swap.total_bytes > 0 ? '物理内存 · 含 Swap' : '物理内存' }}
                </p>
              </div>
              <Badge v-if="metrics" variant="secondary" class="h-5 shrink-0 px-2 text-[11px] font-normal tabular-nums">
                {{ formatBytes(metrics.memory.total_bytes) }}
              </Badge>
            </CardHeader>

            <CardContent class="flex flex-1 flex-col justify-between gap-5 px-5 pb-5">
              <div class="flex items-center gap-5">
                <GaugeRing
                  :percent="metrics?.memory.percent ?? 0"
                  :tone="metrics ? usageTone(metrics.memory.percent) : 'ok'"
                  :loading="!metrics"
                  :size="112"
                  :stroke="10"
                >
                  <Skeleton v-if="!metrics" class="h-6 w-12" />
                  <template v-else>
                    <span
                      class="text-xl font-semibold tracking-tight tabular-nums"
                      :class="toneTextClass[usageTone(metrics.memory.percent)]"
                    >
                      {{ formatPercent(metrics.memory.percent) }}
                    </span>
                    <span class="mt-0.5 text-[11px] text-muted-foreground">已使用</span>
                  </template>
                </GaugeRing>

                <div class="min-w-0 flex-1 space-y-2.5 text-xs">
                  <div class="flex items-baseline justify-between gap-2">
                    <span class="text-muted-foreground">已用</span>
                    <Skeleton v-if="!metrics" class="h-4 w-16" />
                    <span v-else class="text-sm font-semibold tabular-nums">{{ formatBytes(metrics.memory.used_bytes) }}</span>
                  </div>
                  <div class="flex items-baseline justify-between gap-2">
                    <span class="text-muted-foreground">可用</span>
                    <Skeleton v-if="!metrics" class="h-4 w-16" />
                    <span v-else class="font-medium tabular-nums">{{ formatBytes(metrics.memory.available_bytes) }}</span>
                  </div>
                  <div class="flex items-baseline justify-between gap-2 border-t border-dashed border-border/70 pt-2.5">
                    <span class="text-muted-foreground">Swap</span>
                    <Skeleton v-if="!metrics" class="h-4 w-20" />
                    <span v-else-if="metrics.swap.total_bytes > 0" class="font-medium tabular-nums">
                      {{ formatBytes(metrics.swap.used_bytes) }}
                      <span class="font-normal text-muted-foreground">/ {{ formatBytes(metrics.swap.total_bytes) }}</span>
                    </span>
                    <span v-else class="text-muted-foreground">未启用</span>
                  </div>
                </div>
              </div>

              <div class="space-y-2 border-t border-border/60 pt-4">
                <div class="flex items-center justify-between text-xs">
                  <span class="font-medium text-foreground">最近 10 分钟</span>
                  <span class="text-[11px] tabular-nums text-muted-foreground">
                    {{ liveMemoryPeak !== null ? `峰值 ${formatPercent(liveMemoryPeak)}` : '等待连续采样' }}
                  </span>
                </div>
                <Sparkline
                  :points="memorySeries"
                  :labels="liveLabels"
                  :max="100"
                  :height="52"
                  stroke="var(--chart-2)"
                  :format-value="formatPercent"
                />
                <div class="flex justify-between text-[10px] tabular-nums text-muted-foreground/80">
                  <span>-10 分钟</span>
                  <span>现在</span>
                </div>
              </div>
            </CardContent>
          </Card>

          <!-- 网络 IO（统一单位 + 过滤虚拟网卡重复计数） -->
          <Card class="flex h-full flex-col gap-0 overflow-hidden py-0 shadow-2xs transition-shadow duration-200 hover:shadow-sm">
            <CardHeader class="flex flex-row items-center gap-3 space-y-0 px-5 pt-5 pb-4">
              <div class="flex size-9 shrink-0 items-center justify-center rounded-xl bg-success/10 text-success">
                <NetworkIcon :stroke-width="1.75" class="size-4" />
              </div>
              <div class="min-w-0 flex-1 space-y-1">
                <CardTitle class="text-sm font-semibold tracking-tight">网络 IO</CardTitle>
                <p class="truncate text-xs leading-normal text-muted-foreground">
                  {{ physicalInterfaceCount > 0 ? '物理网卡合计（排除回环与容器网桥）' : '全部网卡实时吞吐' }}
                </p>
              </div>
              <button
                v-if="virtualInterfaceCount > 0 && physicalInterfaceCount > 0"
                type="button"
                class="shrink-0 rounded-full border px-2 py-0.5 text-[10px] text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
                @click="showVirtualInterfaces = !showVirtualInterfaces"
              >
                {{ showVirtualInterfaces ? '隐藏虚拟' : `+${virtualInterfaceCount} 虚拟` }}
              </button>
            </CardHeader>

            <CardContent class="flex flex-1 flex-col justify-between gap-4 px-5 pb-5">
              <div class="space-y-3">
                <div class="grid grid-cols-2 gap-3">
                  <div class="rounded-xl border border-border/60 bg-muted/20 p-3.5 transition-colors hover:bg-muted/35">
                    <div class="flex items-center gap-1.5 text-[11px] font-medium text-muted-foreground">
                      <span class="size-2 rounded-full" style="background-color: var(--primary)" />
                      <span>接收 RX</span>
                    </div>
                    <Skeleton v-if="!metrics" class="mt-2 h-6 w-20" />
                    <template v-else>
                      <p class="mt-2 text-lg font-semibold tracking-tight tabular-nums">
                        {{ formatNetworkSpeed(metrics.network.rx_bytes_per_sec) }}
                      </p>
                      <p class="mt-1 text-[11px] tabular-nums text-muted-foreground">
                        累计 {{ formatBytes(metrics.network.total_received_bytes) }}
                      </p>
                    </template>
                  </div>

                  <div class="rounded-xl border border-border/60 bg-muted/20 p-3.5 transition-colors hover:bg-muted/35">
                    <div class="flex items-center gap-1.5 text-[11px] font-medium text-muted-foreground">
                      <span class="size-2 rounded-full" style="background-color: var(--chart-2)" />
                      <span>发送 TX</span>
                    </div>
                    <Skeleton v-if="!metrics" class="mt-2 h-6 w-20" />
                    <template v-else>
                      <p class="mt-2 text-lg font-semibold tracking-tight tabular-nums">
                        {{ formatNetworkSpeed(metrics.network.tx_bytes_per_sec) }}
                      </p>
                      <p class="mt-1 text-[11px] tabular-nums text-muted-foreground">
                        累计 {{ formatBytes(metrics.network.total_transmitted_bytes) }}
                      </p>
                    </template>
                  </div>
                </div>

                <!-- 网卡明细：与上方汇总保持完全一致的速率单位 -->
                <div
                  v-if="visibleInterfaces.length > 0"
                  class="max-h-[68px] space-y-1 overflow-y-auto pr-1 text-xs"
                >
                  <div
                    v-for="iface in visibleInterfaces"
                    :key="iface.name"
                    class="flex items-center justify-between gap-2 rounded-md px-2 py-1 transition-colors hover:bg-muted/50"
                  >
                    <div class="flex min-w-0 items-center gap-1.5">
                      <span class="truncate font-mono text-[11px] text-muted-foreground" :title="iface.name">
                        {{ iface.name }}
                      </span>
                      <Badge v-if="iface.is_virtual" variant="outline" class="h-4 px-1 text-[9px] font-normal">
                        虚拟
                      </Badge>
                    </div>
                    <span class="shrink-0 text-[11px] tabular-nums text-foreground/80">
                      ↓ {{ formatNetworkSpeed(iface.rx_bytes_per_sec) }}
                      <span class="mx-1 text-muted-foreground/50">·</span>
                      ↑ {{ formatNetworkSpeed(iface.tx_bytes_per_sec) }}
                    </span>
                  </div>
                </div>
              </div>

              <div class="mt-auto space-y-2 border-t border-border/60 pt-4">
                <div class="flex items-center justify-between text-xs">
                  <span class="font-medium text-foreground">最近 10 分钟</span>
                  <div class="flex items-center gap-3 text-[11px] text-muted-foreground">
                    <span class="inline-flex items-center gap-1.5">
                      <span class="size-1.5 rounded-full" style="background-color: var(--primary)" />RX
                    </span>
                    <span class="inline-flex items-center gap-1.5">
                      <span class="size-1.5 rounded-full" style="background-color: var(--chart-2)" />TX
                    </span>
                  </div>
                </div>
                <Sparkline
                  :points="netRxSeries"
                  :secondary-points="netTxSeries"
                  :labels="liveLabels"
                  :height="52"
                  stroke="var(--primary)"
                  secondary-stroke="var(--chart-2)"
                  primary-label="RX"
                  secondary-label="TX"
                  :format-value="formatNetworkSpeed"
                />
                <div class="flex justify-between text-[10px] tabular-nums text-muted-foreground/80">
                  <span>-10 分钟</span>
                  <span>现在</span>
                </div>
              </div>
            </CardContent>
          </Card>
        </div>
      </section>

      <!-- 应用、数据库与主机存储 -->
      <section class="space-y-4">
        <div class="flex flex-wrap items-end justify-between gap-3 px-0.5">
          <div class="space-y-1">
            <h2 class="text-sm font-semibold tracking-tight text-foreground">服务运行态、数据库与存储</h2>
            <p class="text-xs text-muted-foreground">应用服务 HTTP 表现、数据库连接池与主机存储环境</p>
          </div>
        </div>

        <div class="grid items-stretch gap-4 lg:grid-cols-3">
          <!-- aries-server 服务运行态 -->
          <Card class="flex h-full flex-col gap-0 overflow-hidden py-0 shadow-2xs transition-shadow duration-200 hover:shadow-sm">
            <CardHeader class="flex flex-row items-center gap-3 space-y-0 px-5 pt-5 pb-4">
              <div class="flex size-9 shrink-0 items-center justify-center rounded-xl bg-primary/10 text-primary">
                <GaugeIcon :stroke-width="1.75" class="size-4" />
              </div>
              <div class="min-w-0 flex-1 space-y-1">
                <CardTitle class="text-sm font-semibold tracking-tight">应用服务（aries-server）</CardTitle>
                <p class="truncate text-xs leading-normal text-muted-foreground">
                  进程占用与近 60 秒业务 HTTP 指标
                </p>
              </div>
              <Badge v-if="metrics" variant="success" class="h-5 shrink-0 px-2 text-[10px] font-medium">
                运行中
              </Badge>
            </CardHeader>

            <CardContent class="flex flex-1 flex-col gap-4 px-5 pb-5 text-xs">
              <div class="grid grid-cols-2 gap-3">
                <div class="rounded-xl border border-border/60 bg-muted/20 p-3.5 transition-colors hover:bg-muted/35">
                  <div class="flex items-center justify-between gap-1">
                    <p class="text-xs font-medium text-muted-foreground">HTTP 吞吐</p>
                    <span class="rounded bg-background/90 px-1.5 py-0.5 text-[10px] leading-none font-normal text-muted-foreground">60s</span>
                  </div>
                  <Skeleton v-if="!metrics" class="mt-2.5 h-8 w-20" />
                  <template v-else>
                    <p class="mt-2.5 flex items-baseline text-2xl font-semibold tracking-tight tabular-nums">
                      {{ formatRpsValue(metrics.server.http_rps) }}
                      <span class="ml-1 text-xs font-normal text-muted-foreground">req/s</span>
                    </p>
                    <p class="mt-1.5 text-[11px] tabular-nums text-muted-foreground">
                      共 {{ metrics.server.http_requests_1m }} 次请求
                    </p>
                  </template>
                </div>

                <div class="rounded-xl border border-border/60 bg-muted/20 p-3.5 transition-colors hover:bg-muted/35">
                  <div class="flex items-center justify-between gap-1">
                    <p class="text-xs font-medium text-muted-foreground">P95 延迟</p>
                    <span class="rounded bg-background/90 px-1.5 py-0.5 text-[10px] leading-none font-normal text-muted-foreground">60s</span>
                  </div>
                  <Skeleton v-if="!metrics" class="mt-2.5 h-8 w-20" />
                  <template v-else>
                    <p class="mt-2.5 flex items-baseline text-2xl font-semibold tracking-tight tabular-nums">
                      {{ metrics.server.http_p95_latency_ms.toFixed(0) }}
                      <span class="ml-1 text-xs font-normal text-muted-foreground">ms</span>
                    </p>
                    <p class="mt-1.5 text-[11px] tabular-nums text-muted-foreground">
                      平均 {{ metrics.server.http_avg_latency_ms.toFixed(1) }} ms
                    </p>
                  </template>
                </div>
              </div>

              <div class="flex items-center justify-between gap-2 rounded-xl bg-muted/40 px-3.5 py-2.5">
                <span class="text-xs text-muted-foreground">近 1 分钟异常响应</span>
                <div v-if="metrics" class="flex items-center gap-2 tabular-nums">
                  <button
                    type="button"
                    class="rounded-md px-2 py-1 font-mono text-[11px] font-medium transition-colors"
                    :class="metrics.server.http_errors_4xx_1m > 0 ? 'bg-warning/15 text-warning hover:bg-warning/25' : 'bg-background text-muted-foreground hover:text-foreground'"
                    title="点击查看近 15 分钟 4xx 日志"
                    @click="jumpToLogsWithStatus('4xx')"
                  >
                    4xx · {{ metrics.server.http_errors_4xx_1m }}
                  </button>
                  <button
                    type="button"
                    class="rounded-md px-2 py-1 font-mono text-[11px] font-medium transition-colors"
                    :class="metrics.server.http_errors_5xx_1m > 0 ? 'bg-destructive/15 text-destructive hover:bg-destructive/25' : 'bg-background text-muted-foreground hover:text-foreground'"
                    title="点击查看近 15 分钟 5xx 日志"
                    @click="jumpToLogsWithStatus('5xx')"
                  >
                    5xx · {{ metrics.server.http_errors_5xx_1m }}
                  </button>
                </div>
                <Skeleton v-else class="h-6 w-24 rounded-md" />
              </div>

              <div class="mt-auto space-y-2.5 border-t border-border/60 pt-4">
                <div class="flex items-center justify-between gap-3">
                  <span class="text-muted-foreground">进程 CPU 占用</span>
                  <Skeleton v-if="!metrics" class="h-4 w-16" />
                  <span v-else class="font-medium tabular-nums">{{ formatCpuPercent(metrics.server.cpu_percent) }}</span>
                </div>
                <div class="flex items-center justify-between gap-3">
                  <span class="text-muted-foreground">进程内存（RSS）</span>
                  <Skeleton v-if="!metrics" class="h-4 w-20" />
                  <span v-else class="font-medium tabular-nums">{{ formatBytes(metrics.server.rss_bytes) }}</span>
                </div>
                <div class="flex items-center justify-between gap-3">
                  <span class="text-muted-foreground">服务运行时长</span>
                  <Skeleton v-if="!metrics" class="h-4 w-20" />
                  <span v-else class="tabular-nums">{{ formatDuration(metrics.server.uptime_seconds) }}</span>
                </div>
                <div class="flex items-center justify-between gap-3">
                  <span class="text-muted-foreground">日志通道累计丢弃</span>
                  <Skeleton v-if="!metrics" class="h-4 w-12" />
                  <Badge
                    v-else
                    :variant="metrics.server.log_channel_dropped > 0 ? 'warning' : 'secondary'"
                    class="h-5 px-2 text-[10px] tabular-nums"
                  >
                    {{ metrics.server.log_channel_dropped }} 条
                  </Badge>
                </div>
              </div>
            </CardContent>
          </Card>

          <!-- PostgreSQL 数据库指标 -->
          <Card class="flex h-full flex-col gap-0 overflow-hidden py-0 shadow-2xs transition-shadow duration-200 hover:shadow-sm">
            <CardHeader class="flex flex-row items-center gap-3 space-y-0 px-5 pt-5 pb-4">
              <div class="flex size-9 shrink-0 items-center justify-center rounded-xl bg-info/10 text-info">
                <DatabaseIcon :stroke-width="1.75" class="size-4" />
              </div>
              <div class="min-w-0 flex-1 space-y-1">
                <CardTitle class="text-sm font-semibold tracking-tight">PostgreSQL 数据库</CardTitle>
                <p class="truncate text-xs leading-normal text-muted-foreground">
                  连接状态、SQLx 连接池与缓存命中率
                </p>
              </div>
            </CardHeader>

            <CardContent class="flex flex-1 flex-col gap-4 px-5 pb-5 text-xs">
              <template v-if="metrics?.pg">
                <div class="space-y-3 rounded-xl border border-border/60 bg-muted/20 p-4">
                  <div class="flex items-center justify-between">
                    <span class="text-xs font-medium text-muted-foreground">数据库连接占用</span>
                    <span class="text-base font-semibold tabular-nums">
                      {{ metrics.pg.total_connections }}
                      <span class="text-xs font-normal text-muted-foreground">/ {{ metrics.pg.max_connections }}</span>
                    </span>
                  </div>
                  <div class="h-2 w-full overflow-hidden rounded-full bg-muted">
                    <div
                      class="h-full rounded-full transition-[width] duration-300"
                      :class="toneSolidClass[usageTone(pgConnPercent)]"
                      :style="{ width: `${Math.max(2, pgConnPercent)}%` }"
                    />
                  </div>
                  <div class="flex items-center justify-between text-[11px] tabular-nums text-muted-foreground">
                    <span class="inline-flex items-center gap-1.5">
                      <span class="size-1.5 rounded-full bg-success" />
                      活跃 <strong class="font-semibold text-foreground">{{ metrics.pg.active_connections }}</strong>
                    </span>
                    <span>空闲 {{ metrics.pg.idle_connections }}</span>
                  </div>
                </div>

                <div class="mt-auto space-y-2.5">
                  <div class="flex items-center justify-between gap-3">
                    <span class="text-muted-foreground">SQLx 池（用 / 闲 / 总）</span>
                    <span class="font-mono text-xs font-medium tabular-nums">
                      {{ Math.max(0, metrics.pg.pool_size - metrics.pg.pool_idle) }} / {{ metrics.pg.pool_idle }} / {{ metrics.pg.pool_size }}
                    </span>
                  </div>
                  <div class="flex items-center justify-between gap-3">
                    <span class="text-muted-foreground">共享缓冲命中率</span>
                    <span class="font-medium tabular-nums">
                      {{ metrics.pg.cache_hit_ratio != null ? `${metrics.pg.cache_hit_ratio.toFixed(2)}%` : '-' }}
                    </span>
                  </div>
                  <div class="flex items-center justify-between gap-3">
                    <span class="text-muted-foreground">数据库总大小</span>
                    <span class="font-medium tabular-nums">{{ formatBytes(metrics.pg.database_size_bytes) }}</span>
                  </div>
                  <div class="flex items-center justify-between gap-3">
                    <span class="text-muted-foreground">运行日志表</span>
                    <span class="tabular-nums">
                      {{ metrics.pg.logs_table_bytes != null ? formatBytes(metrics.pg.logs_table_bytes) : '-' }}
                    </span>
                  </div>
                </div>
              </template>
              <div v-else-if="!metrics" class="space-y-3">
                <Skeleton class="h-24 w-full rounded-xl" />
                <Skeleton class="h-4 w-full" />
                <Skeleton class="h-4 w-3/4" />
              </div>
              <div v-else class="rounded-xl border border-dashed py-8 text-center text-muted-foreground">
                暂无 PostgreSQL 指标数据
              </div>
            </CardContent>
          </Card>

          <!-- 主机环境信息 -->
          <Card class="flex h-full flex-col gap-0 overflow-hidden py-0 shadow-2xs transition-shadow duration-200 hover:shadow-sm">
            <CardHeader class="flex flex-row items-center gap-3 space-y-0 px-5 pt-5 pb-4">
              <div class="flex size-9 shrink-0 items-center justify-center rounded-xl bg-muted text-foreground">
                <ServerIcon :stroke-width="1.75" class="size-4" />
              </div>
              <div class="min-w-0 flex-1 space-y-1">
                <CardTitle class="text-sm font-semibold tracking-tight">主机环境</CardTitle>
                <p class="truncate text-xs leading-normal text-muted-foreground" :title="metrics?.host_name ?? undefined">
                  {{ metrics?.host_name || '操作系统与硬件传感器' }}
                </p>
              </div>
              <Badge
                v-if="loadStatus"
                :variant="loadStatus.label === '偏高' ? 'warning' : 'success'"
                class="h-5 shrink-0 px-2 text-[10px]"
                :title="`1 分钟负载为逻辑核数的 ${loadStatus.ratio.toFixed(2)} 倍`"
              >
                负载{{ loadStatus.label }}
              </Badge>
            </CardHeader>

            <CardContent class="flex flex-1 flex-col gap-4 px-5 pb-5 text-xs">
              <div class="space-y-3 rounded-xl border border-border/60 bg-muted/20 p-4">
                <div class="flex items-center justify-between">
                  <span class="text-xs font-medium text-muted-foreground">系统负载均值</span>
                  <span class="text-[10px] text-muted-foreground">1 / 5 / 15 分钟</span>
                </div>
                <Skeleton v-if="!metrics" class="h-9 w-full" />
                <div v-else class="grid grid-cols-3 gap-2.5 text-center">
                  <div class="rounded-lg border border-border/40 bg-background/80 py-1.5">
                    <p class="font-mono text-sm font-semibold tabular-nums">{{ metrics.load.one.toFixed(2) }}</p>
                    <p class="mt-0.5 text-[10px] text-muted-foreground">1 分</p>
                  </div>
                  <div class="rounded-lg border border-border/40 bg-background/80 py-1.5">
                    <p class="font-mono text-sm font-semibold tabular-nums">{{ metrics.load.five.toFixed(2) }}</p>
                    <p class="mt-0.5 text-[10px] text-muted-foreground">5 分</p>
                  </div>
                  <div class="rounded-lg border border-border/40 bg-background/80 py-1.5">
                    <p class="font-mono text-sm font-semibold tabular-nums">{{ metrics.load.fifteen.toFixed(2) }}</p>
                    <p class="mt-0.5 text-[10px] text-muted-foreground">15 分</p>
                  </div>
                </div>
              </div>

              <div class="space-y-2.5">
                <div class="flex items-center justify-between gap-3">
                  <span class="shrink-0 text-muted-foreground">操作系统</span>
                  <Skeleton v-if="!metrics" class="h-4 w-28" />
                  <span v-else class="truncate text-right font-medium" :title="metrics.os_version ?? undefined">
                    {{ metrics.os_version ?? '-' }}
                  </span>
                </div>
                <div class="flex items-center justify-between gap-3">
                  <span class="shrink-0 text-muted-foreground">内核版本</span>
                  <Skeleton v-if="!metrics" class="h-4 w-24" />
                  <span v-else class="truncate text-right font-mono text-[11px]" :title="metrics.kernel_version ?? undefined">
                    {{ metrics.kernel_version ?? '-' }}
                  </span>
                </div>
                <div class="flex items-center justify-between gap-3">
                  <span class="shrink-0 text-muted-foreground">主机运行时长</span>
                  <Skeleton v-if="!metrics" class="h-4 w-20" />
                  <span v-else class="tabular-nums">{{ formatDuration(metrics.uptime_seconds) }}</span>
                </div>
                <div class="flex items-center justify-between gap-3">
                  <span class="shrink-0 text-muted-foreground">系统进程总数</span>
                  <Skeleton v-if="!metrics" class="h-4 w-12" />
                  <span v-else class="tabular-nums">{{ metrics.process_count }}</span>
                </div>
              </div>

              <template v-if="metrics && metrics.sensors.length > 0">
                <div class="mt-auto space-y-2 border-t border-border/60 pt-3.5">
                  <p class="flex items-center gap-1.5 text-[11px] font-medium text-muted-foreground">
                    <ThermometerIcon class="size-3.5" />
                    温度传感器
                  </p>
                  <div
                    v-for="sensor in metrics.sensors.slice(0, 4)"
                    :key="sensor.label"
                    class="flex items-center justify-between gap-2"
                  >
                    <span class="truncate text-muted-foreground" :title="sensor.label">{{ sensor.label }}</span>
                    <span class="shrink-0 font-medium tabular-nums" :class="tempClass(sensor.temperature_celsius)">
                      {{ sensor.temperature_celsius.toFixed(1) }} ℃
                    </span>
                  </div>
                </div>
              </template>
            </CardContent>
          </Card>
        </div>

        <!-- 磁盘挂载点 -->
        <Card class="flex flex-col gap-0 overflow-hidden py-0 shadow-2xs">
          <CardHeader class="flex flex-row items-center gap-3 space-y-0 px-5 pt-5 pb-4">
            <div class="flex size-9 shrink-0 items-center justify-center rounded-xl bg-warning/15 text-warning">
              <HardDriveIcon :stroke-width="1.75" class="size-4" />
            </div>
            <div class="min-w-0 flex-1 space-y-1">
              <CardTitle class="text-sm font-semibold tracking-tight">磁盘占用</CardTitle>
              <p class="truncate text-xs leading-normal tabular-nums text-muted-foreground">
                {{ diskSummaryLabel }}
              </p>
            </div>
          </CardHeader>

          <CardContent class="px-5 pb-5">
            <div v-if="!metrics" class="grid gap-3 md:grid-cols-2">
              <div v-for="idx in 2" :key="idx" class="space-y-3 rounded-xl border border-border/60 bg-muted/20 p-4">
                <Skeleton class="h-4 w-40" />
                <Skeleton class="h-2 w-full rounded-full" />
              </div>
            </div>
            <div
              v-else-if="metrics.disks.length === 0"
              class="rounded-xl border border-dashed bg-muted/20 py-8 text-center text-sm text-muted-foreground"
            >
              未检测到可用磁盘挂载点
            </div>
            <div v-else class="grid gap-3 md:grid-cols-2">
              <div
                v-for="disk in metrics.disks"
                :key="disk.mount_point"
                class="rounded-xl border border-border/60 bg-muted/20 p-4 transition-colors hover:bg-muted/35"
              >
                <div class="flex items-center justify-between gap-3">
                  <div class="flex min-w-0 items-center gap-2">
                    <span class="truncate font-mono text-sm font-semibold" :title="disk.mount_point">
                      {{ disk.mount_point }}
                    </span>
                    <Badge
                      v-if="disk.file_system"
                      variant="secondary"
                      class="h-5 shrink-0 px-1.5 font-mono text-[10px] font-normal"
                    >
                      {{ disk.file_system }}
                    </Badge>
                  </div>
                  <span
                    class="shrink-0 text-base font-semibold tabular-nums"
                    :class="toneTextClass[usageTone(diskPercent(disk))]"
                  >
                    {{ formatPercent(diskPercent(disk)) }}
                  </span>
                </div>
                <div class="mt-3 h-2 overflow-hidden rounded-full bg-muted">
                  <div
                    class="h-full rounded-full transition-[width] duration-300 ease-out"
                    :class="toneSolidClass[usageTone(diskPercent(disk))]"
                    :style="{ width: `${diskPercent(disk)}%` }"
                  />
                </div>
                <div class="mt-2.5 flex items-center justify-between gap-2 text-[11px] tabular-nums text-muted-foreground">
                  <span>已用 {{ formatBytes(disk.used_bytes) }} / {{ formatBytes(disk.total_bytes) }}</span>
                  <span>可用 {{ formatBytes(Math.max(0, disk.total_bytes - disk.used_bytes)) }}</span>
                </div>
              </div>
            </div>
          </CardContent>
        </Card>
      </section>

      <!-- 进程表（服务端全量聚合 + 搜索 + 展开子进程与命令行） -->
      <section class="space-y-4">
        <div class="flex flex-wrap items-end justify-between gap-3 px-0.5">
          <div class="space-y-1">
            <h2 class="text-sm font-semibold tracking-tight text-foreground">进程监控</h2>
            <p class="text-xs text-muted-foreground">
              服务端全量聚合，共 {{ totalProcessesCount }} 个进程 · {{ totalGroupsCount }} 个进程组
            </p>
          </div>
        </div>

        <Card class="gap-0 overflow-hidden py-0 shadow-2xs">
          <CardHeader class="flex flex-row flex-wrap items-center justify-between gap-3 space-y-0 border-b border-border/70 px-5 py-4">
            <div class="flex items-center gap-3">
              <div class="flex size-9 shrink-0 items-center justify-center rounded-xl bg-primary/10 text-primary">
                <LayersIcon :stroke-width="1.75" class="size-4" />
              </div>
              <div class="min-w-0 space-y-1">
                <CardTitle class="text-sm font-semibold tracking-tight">进程资源占用</CardTitle>
                <p class="text-xs leading-normal text-muted-foreground">
                  点击进程组可展开查看子 PID 与完整命令行
                </p>
              </div>
            </div>

            <div class="flex flex-wrap items-center gap-2">
              <div class="relative w-52">
                <SearchIcon class="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" />
                <Input
                  v-model="processKeyword"
                  placeholder="搜索进程名 / PID / 命令"
                  class="h-8 pl-8 pr-7 text-xs"
                  @keyup.enter="applyProcessSearch"
                />
                <button
                  v-if="processKeyword"
                  type="button"
                  class="absolute right-2 top-1/2 -translate-y-1/2 text-muted-foreground hover:text-foreground"
                  aria-label="清空进程搜索"
                  @click="processKeyword = ''; applyProcessSearch()"
                >
                  <XIcon class="size-3.5" />
                </button>
              </div>

              <!-- CPU 口径切换：任务管理器（总核归一）vs htop（单核 100%） -->
              <Button
                variant="outline"
                size="sm"
                class="h-8 px-2.5 text-xs"
                :title="processCpuMode === 'normalized' ? '当前按总逻辑核归一（0–100%，类似任务管理器），点击切换 htop 单核口径' : '当前按单核口径（100% = 打满单核，类似 htop），点击切换总核归一'"
                @click="processCpuMode = processCpuMode === 'normalized' ? 'single_core' : 'normalized'"
              >
                CPU 口径：{{ processCpuMode === 'normalized' ? '总核归一' : '单核 htop' }}
              </Button>

              <Button
                variant="ghost"
                size="icon"
                class="size-8 text-muted-foreground"
                title="立即刷新进程列表"
                :disabled="processesLoading"
                @click="loadProcesses"
              >
                <RefreshCwIcon class="size-3.5" :class="processesLoading ? 'animate-spin' : ''" />
              </Button>
            </div>
          </CardHeader>

          <CardContent class="p-0">
            <Table>
              <TableHeader>
                <TableRow class="hover:bg-transparent">
                  <TableHead class="w-8 pl-4" />
                  <TableHead>进程名 / 命令摘要</TableHead>
                  <TableHead class="w-28 text-right">实例 / PID</TableHead>
                  <TableHead
                    class="w-36 text-right"
                    :aria-sort="sortKey === 'cpu' ? (sortDesc ? 'descending' : 'ascending') : 'none'"
                  >
                    <button
                      type="button"
                      class="-mx-1.5 inline-flex cursor-pointer items-center gap-1 rounded px-1.5 py-0.5 transition-colors hover:bg-muted hover:text-foreground"
                      :class="sortKey === 'cpu' ? 'text-foreground' : ''"
                      @click="toggleSort('cpu')"
                    >
                      CPU 占用
                      <ArrowDownIcon v-if="sortKey === 'cpu' && sortDesc" class="size-3.5 text-primary" />
                      <ArrowUpIcon v-else-if="sortKey === 'cpu'" class="size-3.5 text-primary" />
                      <ArrowUpDownIcon v-else class="size-3.5 text-muted-foreground/50" />
                    </button>
                  </TableHead>
                  <TableHead
                    class="w-40 pr-5 text-right"
                    :aria-sort="sortKey === 'memory' ? (sortDesc ? 'descending' : 'ascending') : 'none'"
                  >
                    <button
                      type="button"
                      class="-mx-1.5 inline-flex cursor-pointer items-center gap-1 rounded px-1.5 py-0.5 transition-colors hover:bg-muted hover:text-foreground"
                      :class="sortKey === 'memory' ? 'text-foreground' : ''"
                      @click="toggleSort('memory')"
                    >
                      内存（RSS）
                      <ArrowDownIcon v-if="sortKey === 'memory' && sortDesc" class="size-3.5 text-primary" />
                      <ArrowUpIcon v-else-if="sortKey === 'memory'" class="size-3.5 text-primary" />
                      <ArrowUpDownIcon v-else class="size-3.5 text-muted-foreground/50" />
                    </button>
                  </TableHead>
                </TableRow>
              </TableHeader>

              <TableBody>
                <template v-if="processGroups.length === 0 && processesLoading">
                  <TableRow v-for="index in 5" :key="index" aria-hidden="true" class="hover:bg-transparent">
                    <TableCell class="py-2.5 pl-4" />
                    <TableCell class="py-2.5"><Skeleton class="h-4 w-48" /></TableCell>
                    <TableCell class="py-2.5"><Skeleton class="ml-auto h-4 w-12" /></TableCell>
                    <TableCell class="py-2.5"><Skeleton class="ml-auto h-4 w-14" /></TableCell>
                    <TableCell class="py-2.5 pr-5"><Skeleton class="ml-auto h-4 w-16" /></TableCell>
                  </TableRow>
                </template>
                <TableRow v-else-if="processGroups.length === 0" class="hover:bg-transparent">
                  <TableCell colspan="5" class="h-32 text-center text-sm text-muted-foreground">
                    {{ processKeyword ? '没有匹配的进程' : '暂无进程数据' }}
                  </TableCell>
                </TableRow>
                <template v-else>
                  <template v-for="group in pagedProcessGroups" :key="group.name || '(未命名)'">
                    <TableRow
                      class="cursor-pointer"
                      :class="expandedGroups.has(group.name) ? 'bg-muted/35' : ''"
                      @click="toggleExpandGroup(group.name)"
                    >
                      <TableCell class="py-2.5 pl-4">
                        <ChevronDownIcon
                          class="size-3.5 text-muted-foreground transition-transform"
                          :class="expandedGroups.has(group.name) ? 'rotate-180' : ''"
                        />
                      </TableCell>
                      <TableCell class="max-w-md py-2.5">
                        <p class="truncate font-medium text-foreground" :title="group.name">
                          {{ group.name || '(未命名)' }}
                        </p>
                        <p
                          v-if="group.instances[0]?.cmd"
                          class="truncate font-mono text-[11px] text-muted-foreground"
                          :title="group.instances[0]!.cmd!"
                        >
                          {{ group.instances[0]!.cmd }}
                        </p>
                      </TableCell>
                      <TableCell class="py-2.5 text-right tabular-nums text-muted-foreground">
                        <Badge
                          v-if="group.count > 1"
                          variant="secondary"
                          class="h-5 px-1.5 font-mono text-[11px] font-normal"
                        >
                          ×{{ group.count }}
                        </Badge>
                        <span v-else class="font-mono text-xs">
                          {{ group.instances[0]?.pid ?? '-' }}
                        </span>
                      </TableCell>
                      <TableCell class="py-2.5 text-right tabular-nums">
                        <div class="inline-flex flex-col items-end gap-1">
                          <span
                            class="font-medium"
                            :class="toneTextClass[usageTone(displayProcessCpu(group.cpu_percent))]"
                          >
                            {{ formatCpuPercent(displayProcessCpu(group.cpu_percent)) }}
                          </span>
                          <div class="h-1 w-16 overflow-hidden rounded-full bg-muted">
                            <div
                              class="h-full rounded-full transition-[width] duration-300"
                              :class="toneSolidClass[usageTone(displayProcessCpu(group.cpu_percent))]"
                              :style="{ width: `${Math.min(100, Math.max(0, displayProcessCpu(group.cpu_percent)))}%` }"
                            />
                          </div>
                        </div>
                      </TableCell>
                      <TableCell
                        class="py-2.5 pr-5 text-right tabular-nums"
                        :title="group.count > 1 ? `最大单实例 RSS ${formatBytes(group.memory_bytes)}；全部实例 RSS 合计 ${formatBytes(group.memory_sum_bytes)}` : undefined"
                      >
                        <div class="inline-flex flex-col items-end gap-1">
                          <span>{{ formatBytes(group.memory_bytes) }}</span>
                          <div v-if="metrics" class="h-1 w-16 overflow-hidden rounded-full bg-muted">
                            <div
                              class="h-full rounded-full bg-primary/60 transition-[width] duration-300"
                              :style="{ width: `${processMemoryPercent(group.memory_bytes)}%` }"
                            />
                          </div>
                        </div>
                      </TableCell>
                    </TableRow>

                    <!-- 展开的子进程 PID 与命令行明细 -->
                    <TableRow v-if="expandedGroups.has(group.name)" class="bg-muted/25 hover:bg-muted/25">
                      <TableCell colspan="5" class="px-6 py-3">
                        <div class="mb-2 flex items-center justify-between text-[11px] text-muted-foreground">
                          <span>
                            展示前 {{ group.instances.length }} 个实例（共 {{ group.count }} 个）
                          </span>
                          <span v-if="group.count > 1" class="tabular-nums">
                            单实例最大 RSS：{{ formatBytes(group.memory_bytes) }} · 简单求和：{{ formatBytes(group.memory_sum_bytes) }}
                          </span>
                        </div>
                        <div class="space-y-1.5">
                          <div
                            v-for="inst in group.instances"
                            :key="inst.pid"
                            class="flex flex-wrap items-center justify-between gap-2 rounded border border-border/50 bg-background px-3 py-1.5 text-xs"
                          >
                            <div class="flex min-w-0 flex-1 items-center gap-2">
                              <Badge variant="outline" class="h-4.5 shrink-0 font-mono text-[10px]">
                                PID {{ inst.pid }}
                              </Badge>
                              <Badge variant="secondary" class="h-4.5 shrink-0 text-[10px] font-normal">
                                {{ inst.status }}
                              </Badge>
                              <span
                                class="truncate font-mono text-[11px] text-muted-foreground"
                                :title="inst.cmd ?? inst.name"
                              >
                                {{ inst.cmd || inst.name }}
                              </span>
                            </div>
                            <div class="flex shrink-0 items-center gap-4 font-mono text-[11px] tabular-nums">
                              <span>CPU {{ formatCpuPercent(displayProcessCpu(inst.cpu_percent)) }}</span>
                              <span>RSS {{ formatBytes(inst.memory_bytes) }}</span>
                            </div>
                          </div>
                        </div>
                      </TableCell>
                    </TableRow>
                  </template>
                </template>
              </TableBody>
            </Table>
          </CardContent>

          <CardFooter v-if="processGroups.length > 0" class="h-auto border-t px-5 py-3">
            <AppDataTablePagination
              v-model:page="processPage"
              v-model:page-size="processPageSize"
              :total="processGroups.length"
              :loading="processesLoading"
              unit="组进程"
            />
          </CardFooter>
        </Card>
      </section>

      <!-- 历史趋势（支持点击曲线时间点跳转运行日志） -->
      <section class="space-y-4">
        <div class="flex flex-wrap items-end justify-between gap-3 px-0.5">
          <div class="space-y-1">
            <h2 class="text-sm font-semibold tracking-tight text-foreground">历史趋势</h2>
            <p class="text-xs text-muted-foreground">10 秒采样 · 保留 24 小时 · 点击曲线点可跳转对应时段运行日志</p>
          </div>
        </div>

        <Card class="flex flex-col gap-0 overflow-hidden py-0 shadow-2xs">
          <CardHeader class="flex flex-row flex-wrap items-center justify-between gap-4 space-y-0 border-b border-border/70 px-5 py-4">
            <div class="flex items-center gap-3">
              <div class="flex size-9 shrink-0 items-center justify-center rounded-xl bg-primary/10 text-primary">
                <ActivityIcon :stroke-width="1.75" class="size-4" />
              </div>
              <div class="space-y-1">
                <CardTitle class="text-sm font-semibold tracking-tight">资源与流量走势</CardTitle>
                <p class="text-xs leading-normal tabular-nums text-muted-foreground">
                  {{ historyRange || '按时间窗口聚合采样快照，点击任意峰值可直接下钻查看运行日志' }}
                </p>
              </div>
            </div>
            <div class="flex flex-wrap items-center gap-2.5">
              <Button
                variant="outline"
                size="sm"
                class="h-8 gap-1.5 rounded-lg bg-card text-xs shadow-2xs"
                @click="jumpToLogsForHistoryWindow"
              >
                <ExternalLinkIcon :stroke-width="1.75" class="size-3.5" />
                查看此时段日志
              </Button>
              <Tabs :model-value="historyWindow" @update:model-value="switchHistory">
                <TabsList class="h-8 rounded-lg bg-muted/60 p-0.5">
                  <TabsTrigger value="15m" class="h-full rounded-md px-2.5 text-xs">15 分钟</TabsTrigger>
                  <TabsTrigger value="1h" class="h-full rounded-md px-2.5 text-xs">1 小时</TabsTrigger>
                  <TabsTrigger value="6h" class="h-full rounded-md px-2.5 text-xs">6 小时</TabsTrigger>
                  <TabsTrigger value="24h" class="h-full rounded-md px-2.5 text-xs">24 小时</TabsTrigger>
                </TabsList>
              </Tabs>
            </div>
          </CardHeader>

          <CardContent class="p-5">
            <div v-if="historyLoading && historyBuckets.length === 0" class="grid gap-4 md:grid-cols-2 xl:grid-cols-4">
              <div v-for="index in 4" :key="index" class="space-y-3 rounded-xl border border-border/60 bg-muted/20 p-4">
                <Skeleton class="h-4 w-24" />
                <Skeleton class="h-7 w-20" />
                <Skeleton class="h-[88px] w-full rounded-lg" />
              </div>
            </div>

            <div
              v-else-if="historyBuckets.length < 2"
              class="flex flex-col items-center justify-center gap-3 rounded-xl border border-dashed bg-muted/20 px-6 py-12 text-center"
            >
              <div class="flex size-11 items-center justify-center rounded-2xl bg-muted text-muted-foreground">
                <ClockIcon class="size-5" />
              </div>
              <p class="text-sm font-semibold text-foreground">历史采样积累中</p>
              <p class="max-w-md text-xs text-muted-foreground">
                统一后台采样器每 10 秒落点一次，稍等片刻即可查看历史曲线。
              </p>
            </div>

            <div v-else class="grid gap-4 md:grid-cols-2 xl:grid-cols-4">
              <!-- CPU 历史 -->
              <div class="rounded-xl border border-border/60 bg-muted/15 p-4 transition-colors hover:bg-muted/25">
                <div class="space-y-3">
                  <div class="flex items-center justify-between gap-2 text-xs">
                    <span class="inline-flex items-center gap-2 font-medium text-foreground">
                      <span class="size-2 rounded-full" style="background-color: var(--primary)" />
                      CPU 使用率
                    </span>
                    <span v-if="historyCpuStats" class="text-[11px] tabular-nums text-muted-foreground">
                      峰值 {{ formatPercent(historyCpuStats.max) }}
                    </span>
                  </div>
                  <p v-if="historyCpuStats" class="text-xl font-semibold tracking-tight tabular-nums">
                    {{ formatPercent(historyCpuStats.latest) }}
                  </p>
                  <Sparkline
                    :points="historyCpu"
                    :labels="historyLabels"
                    :max="100"
                    :height="88"
                    stroke="var(--primary)"
                    :format-value="formatPercent"
                    clickable
                    @select="jumpToLogsAtBucket"
                  />
                  <div v-if="historyCpuStats" class="flex items-center justify-between text-[11px] tabular-nums text-muted-foreground">
                    <span>均值 {{ formatPercent(historyCpuStats.avg) }}</span>
                    <span>最低 {{ formatPercent(historyCpuStats.min) }}</span>
                  </div>
                </div>
              </div>

              <!-- 内存历史 -->
              <div class="rounded-xl border border-border/60 bg-muted/15 p-4 transition-colors hover:bg-muted/25">
                <div class="space-y-3">
                  <div class="flex items-center justify-between gap-2 text-xs">
                    <span class="inline-flex items-center gap-2 font-medium text-foreground">
                      <span class="size-2 rounded-full" style="background-color: var(--chart-2)" />
                      内存使用率
                    </span>
                    <span v-if="historyMemoryStats" class="text-[11px] tabular-nums text-muted-foreground">
                      峰值 {{ formatPercent(historyMemoryStats.max) }}
                    </span>
                  </div>
                  <p v-if="historyMemoryStats" class="text-xl font-semibold tracking-tight tabular-nums">
                    {{ formatPercent(historyMemoryStats.latest) }}
                  </p>
                  <Sparkline
                    :points="historyMemory"
                    :labels="historyLabels"
                    :max="100"
                    :height="88"
                    stroke="var(--chart-2)"
                    :format-value="formatPercent"
                    clickable
                    @select="jumpToLogsAtBucket"
                  />
                  <div v-if="historyMemoryStats" class="flex items-center justify-between text-[11px] tabular-nums text-muted-foreground">
                    <span>均值 {{ formatPercent(historyMemoryStats.avg) }}</span>
                    <span>最低 {{ formatPercent(historyMemoryStats.min) }}</span>
                  </div>
                </div>
              </div>

              <!-- 网络速率历史 -->
              <div class="rounded-xl border border-border/60 bg-muted/15 p-4 transition-colors hover:bg-muted/25">
                <div class="space-y-3">
                  <div class="flex items-center justify-between gap-2 text-xs">
                    <span class="font-medium text-foreground">网络速率</span>
                    <div class="flex items-center gap-2.5 text-[11px] text-muted-foreground">
                      <span class="inline-flex items-center gap-1.5">
                        <span class="size-1.5 rounded-full" style="background-color: var(--primary)" />RX
                      </span>
                      <span class="inline-flex items-center gap-1.5">
                        <span class="size-1.5 rounded-full" style="background-color: var(--chart-2)" />TX
                      </span>
                    </div>
                  </div>
                  <div v-if="historyNetRxStats && historyNetTxStats" class="flex items-baseline gap-3 text-sm font-semibold tabular-nums">
                    <span>↓ {{ formatNetworkSpeed(historyNetRxStats.latest) }}</span>
                    <span class="text-xs font-normal text-muted-foreground">↑ {{ formatNetworkSpeed(historyNetTxStats.latest) }}</span>
                  </div>
                  <Sparkline
                    :points="historyNetRx"
                    :secondary-points="historyNetTx"
                    :labels="historyLabels"
                    :max="historyNetMax"
                    :height="88"
                    stroke="var(--primary)"
                    secondary-stroke="var(--chart-2)"
                    primary-label="RX"
                    secondary-label="TX"
                    :format-value="formatNetworkSpeed"
                    clickable
                    @select="jumpToLogsAtBucket"
                  />
                  <div class="flex items-center justify-between text-[11px] tabular-nums text-muted-foreground">
                    <span v-if="historyNetRxStats">RX 峰 {{ formatNetworkSpeed(historyNetRxStats.max) }}</span>
                    <span v-if="historyNetTxStats">TX 峰 {{ formatNetworkSpeed(historyNetTxStats.max) }}</span>
                  </div>
                </div>
              </div>

              <!-- HTTP 请求速率历史 -->
              <div class="rounded-xl border border-border/60 bg-muted/15 p-4 transition-colors hover:bg-muted/25">
                <div class="space-y-3">
                  <div class="flex items-center justify-between gap-2 text-xs">
                    <span class="inline-flex items-center gap-2 font-medium text-foreground">
                      <span class="size-2 rounded-full" style="background-color: var(--chart-4)" />
                      HTTP 吞吐
                    </span>
                    <span v-if="historyRpsStats" class="text-[11px] tabular-nums text-muted-foreground">
                      峰值 {{ formatRps(historyRpsStats.max) }}
                    </span>
                  </div>
                  <p v-if="historyRpsStats" class="text-xl font-semibold tracking-tight tabular-nums">
                    {{ formatRpsValue(historyRpsStats.latest) }} <span class="text-xs font-normal text-muted-foreground">req/s</span>
                  </p>
                  <Sparkline
                    :points="historyRps"
                    :labels="historyLabels"
                    :height="88"
                    stroke="var(--chart-4)"
                    :format-value="formatRps"
                    clickable
                    @select="jumpToLogsAtBucket"
                  />
                  <div v-if="historyRpsStats" class="flex items-center justify-between text-[11px] tabular-nums text-muted-foreground">
                    <span>均值 {{ formatRps(historyRpsStats.avg) }}</span>
                    <span>峰值 {{ formatRps(historyRpsStats.max) }}</span>
                  </div>
                </div>
              </div>
            </div>
          </CardContent>
        </Card>
      </section>
    </div>
  </BasicPage>
</template>

<route lang="yaml">
meta:
  permission: settings:manage
</route>
