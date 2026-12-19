<script setup lang="ts">
/** 系统监控页：主机 CPU / 内存 / 磁盘 / 网络实时指标（SSE 推送）、进程 Top 与历史趋势。 */
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import dayjs from 'dayjs'
import {
  ActivityIcon,
  AlertCircleIcon,
  ArrowDownIcon,
  ArrowUpDownIcon,
  ArrowUpIcon,
  ClockIcon,
  CpuIcon,
  HardDriveIcon,
  LayersIcon,
  MemoryStickIcon,
  NetworkIcon,
  RefreshCwIcon,
  ServerIcon,
  ThermometerIcon,
} from '@lucide/vue'

import { systemApi } from '@/modules/system/api/system'
import type { HistoryBucket, ProcessMetrics, SystemMetrics } from '@/modules/system/api/system'
import GaugeRing from '@/modules/system/components/GaugeRing.vue'
import Sparkline from '@/modules/system/components/Sparkline.vue'
import { formatBitrate, formatBytes, formatDuration, formatPercent, formatRate, toneSolidClass, toneTextClass, usageTone } from '@/modules/system/utils/format'
import { groupProcesses, sortProcessGroups } from '@/modules/system/utils/processes'
import type { ProcessGroup } from '@/modules/system/utils/processes'
import { AppDataTablePagination } from '@/shared/components/data-table'
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { getApiError } from '@/shared/api/client'

// 实时序列保留点数：5s × 120 = 最近 10 分钟。
const LIVE_POINTS = 120

type ConnectionState = 'connecting' | 'open' | 'closed'
const connectionState = ref<ConnectionState>('connecting')
const connectionLabel = computed(() => {
  if (connectionState.value === 'open')
    return '实时监控中'
  if (connectionState.value === 'closed')
    return '连接已断开'
  return '连接中…'
})

const metrics = ref<SystemMetrics | null>(null)
const error = ref('')

// 最近一帧的本地时间（页面右上角与分区提示用）。
const lastUpdated = computed(() => {
  const ts = metrics.value?.ts
  return ts ? dayjs(ts).format('HH:mm:ss') : ''
})

// 实时曲线序列与时间标签（首帧快照 + SSE 推送驱动追加）。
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

// 统一记录一帧指标，按时间戳去重（避免首帧快照与 SSE 首包同时间戳重复入列）。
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

let source: EventSource | undefined

function closeStream() {
  source?.close()
  source = undefined
}

// SSE：5s 一帧快照；浏览器断线自动重连，连接态变化同步到状态徽章。
function openStream() {
  closeStream()
  connectionState.value = 'connecting'
  const stream = new EventSource(systemApi.buildStreamUrl())
  source = stream
  stream.addEventListener('metrics', (event) => {
    try {
      const snapshot = JSON.parse((event as MessageEvent).data) as SystemMetrics
      recordSnapshot(snapshot)
      error.value = ''
    }
    catch {
      // 单帧解析失败直接忽略，等待下一帧。
    }
  })
  stream.addEventListener('error', () => {
    if (stream.readyState === EventSource.OPEN) {
      connectionState.value = 'open'
    }
    else if (stream.readyState === EventSource.CONNECTING) {
      connectionState.value = 'connecting'
    }
    else {
      connectionState.value = 'closed'
    }
  })
  stream.addEventListener('open', () => {
    connectionState.value = 'open'
  })
}

// 序列基础统计（峰值 / 均值 / 最新），用于实时与历史趋势卡片摘要。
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

// 历史趋势：区间切换重新拉取。
const historyHours = ref(1)
const historyBuckets = ref<HistoryBucket[]>([])
const historyLoading = ref(false)

async function loadHistory() {
  historyLoading.value = true
  try {
    const history = await systemApi.history(historyHours.value)
    historyBuckets.value = history.buckets
  }
  catch (e) {
    error.value = getApiError(e, '历史趋势加载失败')
  }
  finally {
    historyLoading.value = false
  }
}

function switchHistory(hours: number | string) {
  historyHours.value = Number(hours)
  loadHistory()
}

const historyCpu = computed(() => historyBuckets.value.map(b => b.cpu_percent))
const historyMemory = computed(() => historyBuckets.value.map(b => b.memory_total_bytes > 0
  ? (b.memory_used_bytes / b.memory_total_bytes) * 100
  : 0,
))
const historyDisk = computed(() => historyBuckets.value.map(b => b.disk_used_bytes))
const historyNetRx = computed(() => historyBuckets.value.map(b => b.network_rx_bytes_per_sec))
const historyNetTx = computed(() => historyBuckets.value.map(b => b.network_tx_bytes_per_sec))
const historyLabels = computed(() => historyBuckets.value.map(b => dayjs(b.bucket).format('MM-DD HH:mm')))
// 网络历史纵轴上限取双序列峰值，让 RX/TX 同图可比。
const historyNetMax = computed(() => Math.max(...historyNetRx.value, ...historyNetTx.value, 1))

const historyCpuStats = computed(() => summarizeSeries(historyCpu.value))
const historyMemoryStats = computed(() => summarizeSeries(historyMemory.value))
const historyDiskStats = computed(() => summarizeSeries(historyDisk.value))
const historyNetRxStats = computed(() => summarizeSeries(historyNetRx.value))
const historyNetTxStats = computed(() => summarizeSeries(historyNetTx.value))

// 历史趋势时间轴：窗口内首尾采样点的本地时间。
const historyRange = computed(() => {
  const first = historyBuckets.value[0]?.bucket
  const last = historyBuckets.value[historyBuckets.value.length - 1]?.bucket
  if (!first || !last)
    return ''
  return `${dayjs(first).format('MM-DD HH:mm')} — ${dayjs(last).format('MM-DD HH:mm')}`
})

// 磁盘使用率（服务端只回 used/total，百分比前端计算）。
function diskPercent(disk: { used_bytes: number, total_bytes: number }) {
  if (disk.total_bytes === 0)
    return 0
  return Math.min(100, (disk.used_bytes / disk.total_bytes) * 100)
}

// 磁盘汇总摘要（总挂载点数 + 总容量占用）。
const diskSummaryLabel = computed(() => {
  if (!metrics.value)
    return '正在读取挂载信息'
  const count = metrics.value.disks.length
  if (count === 0)
    return '未检测到挂载点'
  const used = metrics.value.disks.reduce((acc, d) => acc + d.used_bytes, 0)
  const total = metrics.value.disks.reduce((acc, d) => acc + d.total_bytes, 0)
  return `${count} 个挂载点 · 合计 ${formatBytes(used)} / ${formatBytes(total)}`
})

// CPU 数量标签：物理核 + 逻辑线程（sysinfo 枚举的是逻辑处理器）。
const cpuCountLabel = computed(() => {
  const logical = metrics.value?.cpu.per_core.length
  if (!logical)
    return ''
  const physical = metrics.value?.cpu.physical_cores
  return physical ? `${physical} 核 · ${logical} 线程` : `${logical} 线程`
})

// 主频格式化：MHz → GHz（>=1000）或 MHz。
function formatFrequency(mhz: number | null): string {
  if (mhz == null || mhz <= 0)
    return ''
  if (mhz >= 1000)
    return `${(mhz / 1000).toFixed(2)} GHz`
  return `${mhz} MHz`
}

// 温度配色：>=90℃ 告警、>=75℃ 注意。
function tempClass(celsius: number): string {
  if (celsius >= 90)
    return 'text-destructive'
  if (celsius >= 75)
    return 'text-amber-600 dark:text-amber-400'
  return ''
}

// 进程 Top：服务端 15 秒缓存，前端 10 秒轮询跟随（权限/失败静默，不打扰主指标）。
// 一次拉 100 条，按进程名聚合后分页展示（任务管理器风格，多进程程序聚合成一行）。
const processes = ref<ProcessMetrics[]>([])
const processesLoading = ref(false)

async function loadProcesses() {
  processesLoading.value = true
  try {
    const top = await systemApi.processes(100, sortKey.value, sortDesc.value ? 'desc' : 'asc')
    processes.value = top.processes
  }
  catch {
    // 进程列表属增强信息，加载失败保留现状即可。
  }
  finally {
    processesLoading.value = false
  }
}

// 表头排序状态：排序键 + 升降序（默认降序，先看到占用最高的）。
// 排序语义在服务端全量进程快照上生效——修复了固定按 CPU 截断导致
// 「内存大户进不了列表」的问题。
const sortKey = ref<'cpu' | 'memory'>('cpu')
const sortDesc = ref(true)

// 点击表头：同列反转方向，异列切换过去并默认降序；排序变化重新取数。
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

// 前端分页：每页 20 条（聚合后的进程组）。
const processPage = ref(1)
const processPageSize = ref(20)

// 按名称聚合成进程组后再排序：同名多进程（如宝塔 BT-Task worker 池）
// 合并为一行，CPU / 内存显示合计，避免刷屏。
const processGroups = computed(() => groupProcesses(processes.value))

const sortedProcesses = computed(() =>
  sortProcessGroups(processGroups.value, sortKey.value, sortDesc.value),
)

const pagedProcesses = computed(() => {
  const start = (processPage.value - 1) * processPageSize.value
  return sortedProcesses.value.slice(start, start + processPageSize.value)
})

// 进程内存占物理总内存的百分比，用于行内微条视觉参考。
function processMemoryPercent(bytes: number): number {
  const total = metrics.value?.memory.total_bytes ?? 0
  if (total <= 0)
    return 0
  return Math.min(100, (bytes / total) * 100)
}

// 内存列的口径说明（同名进程共享内存，取组内最大 RSS 近似物理占用）。
function processGroupTitle(group: ProcessGroup): string {
  const pids = group.pids.slice(0, 10).join(', ')
  const suffix = group.pids.length > 10 ? ` … 共 ${group.pids.length} 个` : ''
  return `PID: ${pids}${suffix}\n同名进程共享内存，内存列为组内最大 RSS（近似物理占用）`
}

let processesTimer: ReturnType<typeof setInterval> | undefined

// 负载解读：load1 与核数对比（Windows 无 loadavg，恒 0 显示不可用）。
const loadStatus = computed(() => {
  if (!metrics.value)
    return null
  const { one } = metrics.value.load
  if (one === 0)
    return null
  const cores = metrics.value.cpu.per_core.length || 1
  return {
    ratio: one / cores,
    label: one >= cores ? '偏高' : '正常',
  }
})

onMounted(async () => {
  // 首帧前先用快照端点填充页面并写入实时曲线起点，避免等待双倍 SSE 周期。
  try {
    const initial = await systemApi.get()
    recordSnapshot(initial)
    connectionState.value = 'connecting'
  }
  catch (e) {
    error.value = getApiError(e, '系统指标加载失败')
  }
  openStream()
  loadHistory()
  loadProcesses()
  processesTimer = setInterval(loadProcesses, 10_000)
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
  <BasicPage title="系统监控" description="服务器 CPU、内存、磁盘与网络实时指标和历史趋势。" sticky>
    <template #actions>
      <div class="flex items-center gap-2">
        <Button
          v-if="connectionState === 'closed'"
          variant="outline"
          size="sm"
          class="h-7 gap-1.5 px-2.5 text-xs"
          @click="openStream"
        >
          <RefreshCwIcon class="size-3.5" />
          重新连接
        </Button>
        <Badge variant="outline" class="h-7 gap-2 bg-background px-2.5 font-normal">
          <span class="relative flex size-2">
            <span
              v-if="connectionState === 'open'"
              class="absolute inline-flex size-full animate-ping rounded-full bg-green-500/70"
            />
            <span
              class="relative inline-flex size-2 rounded-full"
              :class="[
                connectionState === 'open'
                  ? 'bg-green-500'
                  : connectionState === 'connecting'
                    ? 'animate-pulse bg-amber-500'
                    : 'bg-destructive',
              ]"
            />
          </span>
          <span>{{ connectionLabel }}</span>
        </Badge>
      </div>
    </template>

    <div
      v-if="error"
      class="mb-4 flex items-center gap-2 rounded-lg border border-destructive/30 bg-destructive/10 px-4 py-3 text-sm text-destructive"
      role="alert"
    >
      <AlertCircleIcon class="size-4 shrink-0" />
      <span>{{ error }}</span>
    </div>

    <div class="space-y-6">
      <!-- 实时资源：三列等高卡片，底部 10 分钟趋势线水平对齐 -->
      <section class="space-y-4">
        <div class="flex items-center gap-3">
          <span class="h-4 w-1 rounded-full bg-primary" />
          <h2 class="text-sm font-semibold">
            实时资源
          </h2>
          <Separator class="flex-1" />
          <span class="text-xs tabular-nums text-muted-foreground">
            每 5 秒推送<template v-if="lastUpdated"> · 更新于 {{ lastUpdated }}</template>
          </span>
        </div>

        <div class="grid gap-4 lg:grid-cols-3">
          <!-- CPU -->
          <Card class="gap-4 py-5">
            <CardHeader class="flex flex-row items-center gap-3 space-y-0">
              <div class="flex size-9 shrink-0 items-center justify-center rounded-lg bg-primary/10 text-primary">
                <CpuIcon class="size-4" />
              </div>
              <div class="min-w-0 flex-1">
                <CardTitle class="text-sm font-medium">处理器</CardTitle>
                <p
                  class="truncate text-xs text-muted-foreground"
                  :title="metrics?.cpu.brand ?? undefined"
                >
                  {{ metrics ? (metrics.cpu.brand || '型号未知') : '正在读取硬件信息' }}
                </p>
              </div>
              <Badge v-if="cpuCountLabel" variant="secondary" class="h-5 shrink-0 px-1.5 text-[11px] font-normal tabular-nums">
                {{ cpuCountLabel }}
              </Badge>
            </CardHeader>

            <CardContent class="flex flex-1 flex-col justify-between gap-4">
              <div class="flex items-center gap-5">
                <GaugeRing
                  :percent="metrics?.cpu.percent ?? 0"
                  :tone="metrics ? usageTone(metrics.cpu.percent) : 'ok'"
                  :loading="!metrics"
                >
                  <Skeleton v-if="!metrics" class="h-6 w-12" />
                  <template v-else>
                    <span
                      class="text-xl font-semibold tracking-tight tabular-nums"
                      :class="toneTextClass[usageTone(metrics.cpu.percent)]"
                    >
                      {{ formatPercent(metrics.cpu.percent) }}
                    </span>
                    <span class="text-[11px] text-muted-foreground">总占用</span>
                  </template>
                </GaugeRing>

                <div class="min-w-0 flex-1 space-y-2">
                  <div class="flex items-center justify-between gap-2 text-xs">
                    <span class="text-muted-foreground">各核占用</span>
                    <span
                      v-if="metrics && formatFrequency(metrics.cpu.frequency_mhz)"
                      class="font-mono text-[11px] tabular-nums text-muted-foreground"
                    >
                      {{ formatFrequency(metrics.cpu.frequency_mhz) }}
                    </span>
                  </div>
                  <!-- 每核柱状图：带淡色槽位轨道，低占用时仍保持清晰核数轮廓 -->
                  <div v-if="!metrics" class="flex h-16 items-end gap-1">
                    <Skeleton v-for="idx in 8" :key="idx" class="h-full flex-1 rounded-xs" />
                  </div>
                  <div v-else class="flex h-16 items-end gap-1">
                    <div
                      v-for="(usage, index) in metrics.cpu.per_core"
                      :key="index"
                      class="flex h-full min-w-1 flex-1 items-end overflow-hidden rounded-xs bg-muted/65 dark:bg-muted/40"
                      :title="`逻辑核 #${index + 1}：${formatPercent(usage)}`"
                    >
                      <div
                        class="w-full rounded-xs transition-[height] duration-500 ease-out"
                        :class="toneSolidClass[usageTone(usage)]"
                        :style="{ height: `${Math.min(100, Math.max(usage > 0 ? 6 : 2, usage))}%` }"
                      />
                    </div>
                  </div>
                </div>
              </div>

              <div class="space-y-1.5 border-t pt-3">
                <div class="flex items-center justify-between text-xs">
                  <span class="text-muted-foreground">最近 10 分钟</span>
                  <span class="tabular-nums text-muted-foreground">
                    {{ liveCpuPeak !== null ? `峰值 ${formatPercent(liveCpuPeak)}` : '等待连续采样' }}
                  </span>
                </div>
                <Sparkline
                  :points="cpuSeries"
                  :labels="liveLabels"
                  :max="100"
                  :height="48"
                  stroke="var(--primary)"
                  :format-value="formatPercent"
                />
              </div>
            </CardContent>
          </Card>

          <!-- 内存 -->
          <Card class="gap-4 py-5">
            <CardHeader class="flex flex-row items-center gap-3 space-y-0">
              <div class="flex size-9 shrink-0 items-center justify-center rounded-lg bg-primary/10 text-primary">
                <MemoryStickIcon class="size-4" />
              </div>
              <div class="min-w-0 flex-1">
                <CardTitle class="text-sm font-medium">内存</CardTitle>
                <p class="truncate text-xs text-muted-foreground">
                  {{ metrics && metrics.swap.total_bytes > 0 ? '物理内存 · 含 Swap' : '物理内存' }}
                </p>
              </div>
              <Badge v-if="metrics" variant="secondary" class="h-5 shrink-0 px-1.5 text-[11px] font-normal tabular-nums">
                {{ formatBytes(metrics.memory.total_bytes) }}
              </Badge>
            </CardHeader>

            <CardContent class="flex flex-1 flex-col justify-between gap-4">
              <div class="flex items-center gap-5">
                <GaugeRing
                  :percent="metrics?.memory.percent ?? 0"
                  :tone="metrics ? usageTone(metrics.memory.percent) : 'ok'"
                  :loading="!metrics"
                >
                  <Skeleton v-if="!metrics" class="h-6 w-12" />
                  <template v-else>
                    <span
                      class="text-xl font-semibold tracking-tight tabular-nums"
                      :class="toneTextClass[usageTone(metrics.memory.percent)]"
                    >
                      {{ formatPercent(metrics.memory.percent) }}
                    </span>
                    <span class="text-[11px] text-muted-foreground">已使用</span>
                  </template>
                </GaugeRing>

                <div class="min-w-0 flex-1 space-y-2 text-xs">
                  <div class="flex items-baseline justify-between gap-2">
                    <span class="text-muted-foreground">已用</span>
                    <Skeleton v-if="!metrics" class="h-3.5 w-16" />
                    <span v-else class="font-medium tabular-nums">
                      {{ formatBytes(metrics.memory.used_bytes) }}
                    </span>
                  </div>
                  <div class="flex items-baseline justify-between gap-2">
                    <span class="text-muted-foreground">可用</span>
                    <Skeleton v-if="!metrics" class="h-3.5 w-16" />
                    <span v-else class="font-medium tabular-nums">
                      {{ formatBytes(metrics.memory.available_bytes) }}
                    </span>
                  </div>
                  <Separator class="my-1" />
                  <div class="flex items-baseline justify-between gap-2">
                    <span class="text-muted-foreground">Swap</span>
                    <Skeleton v-if="!metrics" class="h-3.5 w-20" />
                    <span v-else-if="metrics.swap.total_bytes > 0" class="font-medium tabular-nums">
                      {{ formatBytes(metrics.swap.used_bytes) }}
                      <span class="font-normal text-muted-foreground">/ {{ formatBytes(metrics.swap.total_bytes) }}</span>
                    </span>
                    <span v-else class="text-muted-foreground">未启用</span>
                  </div>
                </div>
              </div>

              <div class="space-y-1.5 border-t pt-3">
                <div class="flex items-center justify-between text-xs">
                  <span class="text-muted-foreground">最近 10 分钟</span>
                  <span class="tabular-nums text-muted-foreground">
                    {{ liveMemoryPeak !== null ? `峰值 ${formatPercent(liveMemoryPeak)}` : '等待连续采样' }}
                  </span>
                </div>
                <Sparkline
                  :points="memorySeries"
                  :labels="liveLabels"
                  :max="100"
                  :height="48"
                  stroke="var(--chart-2)"
                  :format-value="formatPercent"
                />
              </div>
            </CardContent>
          </Card>

          <!-- 网络 IO -->
          <Card class="gap-4 py-5">
            <CardHeader class="flex flex-row items-center gap-3 space-y-0">
              <div class="flex size-9 shrink-0 items-center justify-center rounded-lg bg-primary/10 text-primary">
                <NetworkIcon class="size-4" />
              </div>
              <div class="min-w-0 flex-1">
                <CardTitle class="text-sm font-medium">网络 IO</CardTitle>
                <p class="truncate text-xs text-muted-foreground">
                  全部网卡实时吞吐
                </p>
              </div>
              <Badge v-if="metrics" variant="secondary" class="h-5 shrink-0 px-1.5 text-[11px] font-normal tabular-nums">
                {{ metrics.network.interfaces.length }} 个接口
              </Badge>
            </CardHeader>

            <CardContent class="flex flex-1 flex-col justify-between gap-4">
              <div class="space-y-3">
                <div class="grid grid-cols-2 gap-2.5">
                  <div class="rounded-lg border border-border/60 bg-muted/30 px-3 py-2">
                    <div class="flex items-center gap-1.5 text-[11px] text-muted-foreground">
                      <span class="size-1.5 rounded-full" style="background-color: var(--primary)" />
                      <span>接收 RX</span>
                    </div>
                    <Skeleton v-if="!metrics" class="mt-1.5 h-5 w-20" />
                    <template v-else>
                      <p class="mt-0.5 text-base font-semibold tracking-tight tabular-nums">
                        {{ formatBitrate(metrics.network.rx_bytes_per_sec) }}
                      </p>
                      <p class="text-[11px] tabular-nums text-muted-foreground">
                        累计 {{ formatBytes(metrics.network.total_received_bytes) }}
                      </p>
                    </template>
                  </div>

                  <div class="rounded-lg border border-border/60 bg-muted/30 px-3 py-2">
                    <div class="flex items-center gap-1.5 text-[11px] text-muted-foreground">
                      <span class="size-1.5 rounded-full" style="background-color: var(--chart-2)" />
                      <span>发送 TX</span>
                    </div>
                    <Skeleton v-if="!metrics" class="mt-1.5 h-5 w-20" />
                    <template v-else>
                      <p class="mt-0.5 text-base font-semibold tracking-tight tabular-nums">
                        {{ formatBitrate(metrics.network.tx_bytes_per_sec) }}
                      </p>
                      <p class="text-[11px] tabular-nums text-muted-foreground">
                        累计 {{ formatBytes(metrics.network.total_transmitted_bytes) }}
                      </p>
                    </template>
                  </div>
                </div>

                <!-- 各网卡明细：接口较多时限高滚动，保持卡片高度与左侧对齐 -->
                <div
                  v-if="metrics && metrics.network.interfaces.length > 0"
                  class="max-h-16 space-y-1 overflow-y-auto pr-1 text-xs"
                >
                  <div
                    v-for="iface in metrics.network.interfaces"
                    :key="iface.name"
                    class="flex items-center justify-between gap-2 rounded px-1 py-0.5 transition-colors hover:bg-muted/50"
                  >
                    <span class="truncate font-mono text-[11px] text-muted-foreground" :title="iface.name">
                      {{ iface.name }}
                    </span>
                    <span class="shrink-0 text-[11px] tabular-nums text-foreground/80">
                      ↓ {{ formatRate(iface.rx_bytes_per_sec) }}
                      <span class="mx-1 text-muted-foreground/50">·</span>
                      ↑ {{ formatRate(iface.tx_bytes_per_sec) }}
                    </span>
                  </div>
                </div>
              </div>

              <div class="space-y-1.5 border-t pt-3">
                <div class="flex items-center justify-between text-xs">
                  <span class="text-muted-foreground">最近 10 分钟</span>
                  <div class="flex items-center gap-2.5 text-[11px] text-muted-foreground">
                    <span class="inline-flex items-center gap-1">
                      <span class="size-1.5 rounded-full" style="background-color: var(--primary)" />
                      RX
                    </span>
                    <span class="inline-flex items-center gap-1">
                      <span class="size-1.5 rounded-full" style="background-color: var(--chart-2)" />
                      TX
                    </span>
                  </div>
                </div>
                <Sparkline
                  :points="netRxSeries"
                  :secondary-points="netTxSeries"
                  :labels="liveLabels"
                  :height="48"
                  stroke="var(--primary)"
                  secondary-stroke="var(--chart-2)"
                  primary-label="RX"
                  secondary-label="TX"
                  :format-value="formatBitrate"
                />
              </div>
            </CardContent>
          </Card>
        </div>
      </section>

      <!-- 存储与系统 -->
      <section class="space-y-4">
        <div class="flex items-center gap-3">
          <span class="h-4 w-1 rounded-full bg-primary" />
          <h2 class="text-sm font-semibold">
            存储与系统
          </h2>
          <Separator class="flex-1" />
        </div>

        <div class="grid gap-4 lg:grid-cols-3">
          <!-- 磁盘占用 -->
          <Card class="gap-4 py-5 lg:col-span-2">
            <CardHeader class="flex flex-row items-center gap-3 space-y-0">
              <div class="flex size-9 shrink-0 items-center justify-center rounded-lg bg-primary/10 text-primary">
                <HardDriveIcon class="size-4" />
              </div>
              <div class="min-w-0 flex-1">
                <CardTitle class="text-sm font-medium">磁盘占用</CardTitle>
                <p class="truncate text-xs tabular-nums text-muted-foreground">
                  {{ diskSummaryLabel }}
                </p>
              </div>
            </CardHeader>

            <CardContent class="space-y-3">
              <template v-if="!metrics">
                <div v-for="idx in 3" :key="idx" class="space-y-2.5 rounded-lg border border-border/60 bg-muted/20 p-3.5">
                  <div class="flex items-center justify-between gap-2">
                    <Skeleton class="h-4 w-40" />
                    <Skeleton class="h-3.5 w-28" />
                  </div>
                  <Skeleton class="h-2 w-full rounded-full" />
                </div>
              </template>
              <div
                v-else-if="metrics.disks.length === 0"
                class="rounded-lg border border-dashed bg-muted/20 py-10 text-center text-sm text-muted-foreground"
              >
                未检测到可用磁盘挂载点
              </div>
              <div
                v-for="disk in metrics?.disks ?? []"
                v-else
                :key="disk.mount_point"
                class="space-y-2 rounded-lg border border-border/60 bg-muted/20 px-3.5 py-3"
              >
                <div class="flex flex-wrap items-center justify-between gap-2">
                  <div class="flex min-w-0 items-center gap-2">
                    <span class="truncate font-mono text-sm font-medium" :title="disk.mount_point">
                      {{ disk.mount_point }}
                    </span>
                    <Badge
                      v-if="disk.file_system"
                      variant="secondary"
                      class="h-4.5 shrink-0 px-1.5 font-mono text-[10px] font-normal"
                    >
                      {{ disk.file_system }}
                    </Badge>
                    <span
                      v-if="disk.name"
                      class="truncate text-xs text-muted-foreground"
                      :title="disk.name"
                    >
                      {{ disk.name }}
                    </span>
                  </div>
                  <div class="flex shrink-0 items-baseline gap-2 text-xs tabular-nums">
                    <span class="font-medium text-foreground">
                      {{ formatBytes(disk.used_bytes) }}
                      <span class="font-normal text-muted-foreground">/ {{ formatBytes(disk.total_bytes) }}</span>
                    </span>
                    <span class="text-[11px] text-muted-foreground">
                      剩余 {{ formatBytes(Math.max(0, disk.total_bytes - disk.used_bytes)) }}
                    </span>
                  </div>
                </div>
                <div class="flex items-center gap-3">
                  <div class="h-2 flex-1 overflow-hidden rounded-full bg-muted">
                    <div
                      class="h-full rounded-full transition-[width] duration-500 ease-out"
                      :class="toneSolidClass[usageTone(diskPercent(disk))]"
                      :style="{ width: `${diskPercent(disk)}%` }"
                    />
                  </div>
                  <span
                    class="w-12 text-right text-xs font-medium tabular-nums"
                    :class="toneTextClass[usageTone(diskPercent(disk))]"
                  >
                    {{ formatPercent(diskPercent(disk)) }}
                  </span>
                </div>
              </div>
            </CardContent>
          </Card>

          <!-- 系统与服务信息 -->
          <Card class="gap-4 py-5">
            <CardHeader class="flex flex-row items-center gap-3 space-y-0">
              <div class="flex size-9 shrink-0 items-center justify-center rounded-lg bg-primary/10 text-primary">
                <ServerIcon class="size-4" />
              </div>
              <div class="min-w-0 flex-1">
                <CardTitle class="text-sm font-medium">系统与服务</CardTitle>
                <p class="truncate text-xs text-muted-foreground" :title="metrics?.host_name ?? undefined">
                  {{ metrics?.host_name || '主机与运行环境' }}
                </p>
              </div>
            </CardHeader>

            <CardContent class="space-y-3 text-xs">
              <div class="space-y-2">
                <p class="text-[11px] font-medium text-muted-foreground">主机环境</p>
                <div class="space-y-1.5">
                  <div class="flex items-center justify-between gap-3">
                    <span class="shrink-0 text-muted-foreground">操作系统</span>
                    <Skeleton v-if="!metrics" class="h-3.5 w-28" />
                    <span v-else class="truncate text-right font-medium" :title="metrics.os_version ?? undefined">
                      {{ metrics.os_version ?? '-' }}
                    </span>
                  </div>
                  <div class="flex items-center justify-between gap-3">
                    <span class="shrink-0 text-muted-foreground">内核版本</span>
                    <Skeleton v-if="!metrics" class="h-3.5 w-24" />
                    <span v-else class="truncate text-right font-mono text-[11px]" :title="metrics.kernel_version ?? undefined">
                      {{ metrics.kernel_version ?? '-' }}
                    </span>
                  </div>
                  <div class="flex items-center justify-between gap-3">
                    <span class="shrink-0 text-muted-foreground">运行时长</span>
                    <Skeleton v-if="!metrics" class="h-3.5 w-20" />
                    <span v-else class="tabular-nums">{{ formatDuration(metrics.uptime_seconds) }}</span>
                  </div>
                  <div class="flex items-center justify-between gap-3">
                    <span class="shrink-0 text-muted-foreground">进程数</span>
                    <Skeleton v-if="!metrics" class="h-3.5 w-12" />
                    <span v-else class="tabular-nums">{{ metrics.process_count }}</span>
                  </div>
                  <div class="flex items-center justify-between gap-2">
                    <span class="shrink-0 text-muted-foreground">负载 1/5/15 分</span>
                    <Skeleton v-if="!metrics" class="h-3.5 w-24" />
                    <div v-else class="flex items-center gap-1.5">
                      <span class="font-mono text-[11px] tabular-nums">
                        {{ `${metrics.load.one.toFixed(2)} / ${metrics.load.five.toFixed(2)} / ${metrics.load.fifteen.toFixed(2)}` }}
                      </span>
                      <Badge
                        v-if="loadStatus"
                        :variant="loadStatus.label === '偏高' ? 'warning' : 'success'"
                        class="h-4.5 px-1.5 text-[10px]"
                        :title="`1 分钟负载为逻辑核数的 ${loadStatus.ratio.toFixed(2)} 倍`"
                      >
                        {{ loadStatus.label }}
                      </Badge>
                    </div>
                  </div>
                </div>
              </div>

              <!-- 温度传感器：无传感器环境不渲染 -->
              <template v-if="metrics && metrics.sensors.length > 0">
                <Separator />
                <div class="space-y-2">
                  <p class="flex items-center gap-1 text-[11px] font-medium text-muted-foreground">
                    <ThermometerIcon class="size-3" />
                    温度传感器
                  </p>
                  <div class="space-y-1.5">
                    <div
                      v-for="sensor in metrics.sensors.slice(0, 3)"
                      :key="sensor.label"
                      class="flex items-center justify-between gap-2"
                    >
                      <span class="truncate text-muted-foreground" :title="sensor.label">{{ sensor.label }}</span>
                      <span class="shrink-0 font-medium tabular-nums" :class="tempClass(sensor.temperature_celsius)">
                        {{ sensor.temperature_celsius.toFixed(1) }} ℃
                      </span>
                    </div>
                  </div>
                </div>
              </template>

              <Separator />
              <div class="space-y-2">
                <p class="text-[11px] font-medium text-muted-foreground">服务与数据库</p>
                <div class="space-y-1.5">
                  <div class="flex items-center justify-between gap-3">
                    <span class="shrink-0 text-muted-foreground">服务内存（RSS）</span>
                    <Skeleton v-if="!metrics" class="h-3.5 w-16" />
                    <span v-else class="font-medium tabular-nums">{{ formatBytes(metrics.server.rss_bytes) }}</span>
                  </div>
                  <div class="flex items-center justify-between gap-3">
                    <span class="shrink-0 text-muted-foreground">服务运行时长</span>
                    <Skeleton v-if="!metrics" class="h-3.5 w-20" />
                    <span v-else class="tabular-nums">{{ formatDuration(metrics.server.uptime_seconds) }}</span>
                  </div>
                  <div class="flex items-center justify-between gap-3">
                    <span class="shrink-0 text-muted-foreground">数据库大小</span>
                    <Skeleton v-if="!metrics" class="h-3.5 w-16" />
                    <span v-else class="tabular-nums">{{ metrics.pg ? formatBytes(metrics.pg.database_size_bytes) : '-' }}</span>
                  </div>
                  <div class="flex items-center justify-between gap-3">
                    <span class="shrink-0 text-muted-foreground">活跃连接</span>
                    <Skeleton v-if="!metrics" class="h-3.5 w-10" />
                    <span v-else class="tabular-nums">{{ metrics.pg?.active_connections ?? '-' }}</span>
                  </div>
                </div>
              </div>
            </CardContent>
          </Card>
        </div>
      </section>

      <!-- 进程 -->
      <section class="space-y-4">
        <div class="flex items-center gap-3">
          <span class="h-4 w-1 rounded-full bg-primary" />
          <h2 class="text-sm font-semibold">
            进程
          </h2>
          <Separator class="flex-1" />
          <span class="text-xs text-muted-foreground">每 10 秒自动刷新</span>
        </div>

        <Card class="gap-0 overflow-hidden py-0">
          <CardHeader class="flex flex-row items-center gap-3 space-y-0 border-b px-6 py-4">
            <div class="flex size-9 shrink-0 items-center justify-center rounded-lg bg-primary/10 text-primary">
              <LayersIcon class="size-4" />
            </div>
            <div class="min-w-0 flex-1">
              <CardTitle class="text-sm font-medium">进程资源占用</CardTitle>
              <p class="truncate text-xs text-muted-foreground">
                同名进程已聚合 · 点击表头切换排序
              </p>
            </div>
            <div class="flex shrink-0 items-center gap-2">
              <Badge v-if="sortedProcesses.length > 0" variant="secondary" class="h-6 px-2 text-xs font-normal tabular-nums">
                {{ sortedProcesses.length }} 组进程
              </Badge>
              <Button
                variant="ghost"
                size="icon"
                class="size-7 text-muted-foreground"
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
                  <TableHead class="pl-6">进程</TableHead>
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
                      CPU 合计
                      <ArrowDownIcon v-if="sortKey === 'cpu' && sortDesc" class="size-3.5 text-primary" />
                      <ArrowUpIcon v-else-if="sortKey === 'cpu'" class="size-3.5 text-primary" />
                      <ArrowUpDownIcon v-else class="size-3.5 text-muted-foreground/50" />
                    </button>
                  </TableHead>
                  <TableHead
                    class="w-40 pr-6 text-right"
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
                <template v-if="processes.length === 0 && processesLoading">
                  <TableRow v-for="index in 5" :key="index" aria-hidden="true" class="hover:bg-transparent">
                    <TableCell class="py-2.5 pl-6"><Skeleton class="h-4 w-44" /></TableCell>
                    <TableCell class="py-2.5"><Skeleton class="ml-auto h-4 w-12" /></TableCell>
                    <TableCell class="py-2.5"><Skeleton class="ml-auto h-4 w-14" /></TableCell>
                    <TableCell class="py-2.5 pr-6"><Skeleton class="ml-auto h-4 w-16" /></TableCell>
                  </TableRow>
                </template>
                <TableRow v-else-if="processes.length === 0" class="hover:bg-transparent">
                  <TableCell colspan="4" class="h-32 text-center text-sm text-muted-foreground">
                    暂无进程数据
                  </TableCell>
                </TableRow>
                <template v-else>
                  <TableRow v-for="group in pagedProcesses" :key="group.name || '(未命名)'">
                    <TableCell class="max-w-72 py-2.5 pl-6 font-medium">
                      <span class="block truncate" :title="group.name">
                        {{ group.name || '(未命名)' }}
                      </span>
                    </TableCell>
                    <TableCell class="py-2.5 text-right tabular-nums text-muted-foreground">
                      <Badge
                        v-if="group.count > 1"
                        variant="secondary"
                        class="h-5 px-1.5 font-mono text-[11px] font-normal"
                        :title="processGroupTitle(group)"
                      >
                        ×{{ group.count }}
                      </Badge>
                      <span v-else class="font-mono text-xs" :title="processGroupTitle(group)">
                        {{ group.pids[0] }}
                      </span>
                    </TableCell>
                    <TableCell class="py-2.5 text-right tabular-nums">
                      <div class="inline-flex flex-col items-end gap-1">
                        <span class="font-medium" :class="toneTextClass[usageTone(group.cpu_percent)]">
                          {{ formatPercent(group.cpu_percent) }}
                        </span>
                        <div class="h-1 w-16 overflow-hidden rounded-full bg-muted">
                          <div
                            class="h-full rounded-full transition-[width] duration-300"
                            :class="toneSolidClass[usageTone(group.cpu_percent)]"
                            :style="{ width: `${Math.min(100, Math.max(0, group.cpu_percent))}%` }"
                          />
                        </div>
                      </div>
                    </TableCell>
                    <TableCell
                      class="py-2.5 pr-6 text-right tabular-nums"
                      :title="group.count > 1 ? '同名进程共享内存，取组内最大 RSS 近似物理占用' : undefined"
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
                </template>
              </TableBody>
            </Table>
          </CardContent>

          <CardFooter v-if="sortedProcesses.length > 0" class="h-auto border-t px-6 py-3">
            <AppDataTablePagination
              v-model:page="processPage"
              v-model:page-size="processPageSize"
              :total="sortedProcesses.length"
              :loading="processesLoading"
              unit="组进程"
            />
          </CardFooter>
        </Card>
      </section>

      <!-- 历史趋势 -->
      <section class="space-y-4">
        <div class="flex items-center gap-3">
          <span class="h-4 w-1 rounded-full bg-primary" />
          <h2 class="text-sm font-semibold">
            历史趋势
          </h2>
          <Separator class="flex-1" />
          <span class="text-xs text-muted-foreground">10 秒采样 · 保留 24 小时 · 重启清空</span>
        </div>

        <Card class="gap-4 py-5">
          <CardHeader class="flex flex-row flex-wrap items-center justify-between gap-4 space-y-0">
            <div class="flex items-center gap-3">
              <div class="flex size-9 shrink-0 items-center justify-center rounded-lg bg-primary/10 text-primary">
                <ActivityIcon class="size-4" />
              </div>
              <div>
                <CardTitle class="text-sm font-medium">资源用量走势</CardTitle>
                <p class="text-xs tabular-nums text-muted-foreground">
                  {{ historyRange || '按时间窗口聚合采样快照，悬停可查看精确读数' }}
                </p>
              </div>
            </div>
            <Tabs :model-value="historyHours" class="w-full sm:w-auto" @update:model-value="switchHistory">
              <TabsList class="w-full sm:w-auto">
                <TabsTrigger class="flex-1 sm:flex-none" :value="1">1 小时</TabsTrigger>
                <TabsTrigger class="flex-1 sm:flex-none" :value="6">6 小时</TabsTrigger>
                <TabsTrigger class="flex-1 sm:flex-none" :value="24">24 小时</TabsTrigger>
              </TabsList>
            </Tabs>
          </CardHeader>

          <CardContent>
            <div v-if="historyLoading && historyBuckets.length === 0" class="grid gap-4 md:grid-cols-2 xl:grid-cols-4">
              <div v-for="index in 4" :key="index" class="space-y-3 rounded-lg border border-border/60 bg-muted/20 p-3.5">
                <div class="flex items-center justify-between">
                  <Skeleton class="h-3.5 w-20" />
                  <Skeleton class="h-3.5 w-14" />
                </div>
                <Skeleton class="h-[76px] w-full rounded-md" />
                <div class="flex items-center justify-between">
                  <Skeleton class="h-3 w-16" />
                  <Skeleton class="h-3 w-16" />
                </div>
              </div>
            </div>

            <div
              v-else-if="historyBuckets.length < 2"
              class="flex flex-col items-center justify-center gap-2 rounded-lg border border-dashed bg-muted/20 px-6 py-10 text-center"
            >
              <div class="flex size-10 items-center justify-center rounded-full bg-muted text-muted-foreground">
                <ClockIcon class="size-4" />
              </div>
              <p class="text-sm font-medium text-foreground">
                历史采样积累中
              </p>
              <p class="max-w-md text-xs text-muted-foreground">
                采样任务随服务自动运行（每 10 秒记录一次），稍等片刻即可查看该时间窗口的资源走势。
              </p>
            </div>

            <div v-else class="grid gap-4 md:grid-cols-2 xl:grid-cols-4">
              <!-- CPU 历史 -->
              <div class="space-y-2.5 rounded-lg border border-border/60 bg-muted/20 p-3.5">
                <div class="flex items-center justify-between gap-2 text-xs">
                  <span class="inline-flex items-center gap-1.5 font-medium text-foreground">
                    <span class="size-2 rounded-full" style="background-color: var(--primary)" />
                    CPU 使用率
                  </span>
                  <span v-if="historyCpuStats" class="tabular-nums text-muted-foreground">
                    峰值 {{ formatPercent(historyCpuStats.max) }}
                  </span>
                </div>
                <Sparkline
                  :points="historyCpu"
                  :labels="historyLabels"
                  :max="100"
                  :height="76"
                  stroke="var(--primary)"
                  :format-value="formatPercent"
                />
                <div v-if="historyCpuStats" class="flex items-center justify-between text-[11px] tabular-nums text-muted-foreground">
                  <span>均值 {{ formatPercent(historyCpuStats.avg) }}</span>
                  <span>最新 {{ formatPercent(historyCpuStats.latest) }}</span>
                </div>
              </div>

              <!-- 内存历史 -->
              <div class="space-y-2.5 rounded-lg border border-border/60 bg-muted/20 p-3.5">
                <div class="flex items-center justify-between gap-2 text-xs">
                  <span class="inline-flex items-center gap-1.5 font-medium text-foreground">
                    <span class="size-2 rounded-full" style="background-color: var(--chart-2)" />
                    内存使用率
                  </span>
                  <span v-if="historyMemoryStats" class="tabular-nums text-muted-foreground">
                    峰值 {{ formatPercent(historyMemoryStats.max) }}
                  </span>
                </div>
                <Sparkline
                  :points="historyMemory"
                  :labels="historyLabels"
                  :max="100"
                  :height="76"
                  stroke="var(--chart-2)"
                  :format-value="formatPercent"
                />
                <div v-if="historyMemoryStats" class="flex items-center justify-between text-[11px] tabular-nums text-muted-foreground">
                  <span>均值 {{ formatPercent(historyMemoryStats.avg) }}</span>
                  <span>最新 {{ formatPercent(historyMemoryStats.latest) }}</span>
                </div>
              </div>

              <!-- 磁盘历史 -->
              <div class="space-y-2.5 rounded-lg border border-border/60 bg-muted/20 p-3.5">
                <div class="flex items-center justify-between gap-2 text-xs">
                  <span class="inline-flex items-center gap-1.5 font-medium text-foreground">
                    <span class="size-2 rounded-full" style="background-color: var(--chart-4)" />
                    磁盘已用
                  </span>
                  <span v-if="historyDiskStats" class="tabular-nums text-muted-foreground">
                    峰值 {{ formatBytes(historyDiskStats.max) }}
                  </span>
                </div>
                <Sparkline
                  :points="historyDisk"
                  :labels="historyLabels"
                  :height="76"
                  stroke="var(--chart-4)"
                  :format-value="formatBytes"
                />
                <div v-if="historyDiskStats" class="flex items-center justify-between text-[11px] tabular-nums text-muted-foreground">
                  <span>最低 {{ formatBytes(historyDiskStats.min) }}</span>
                  <span>最新 {{ formatBytes(historyDiskStats.latest) }}</span>
                </div>
              </div>

              <!-- 网络历史（RX / TX 同图共享纵轴） -->
              <div class="space-y-2.5 rounded-lg border border-border/60 bg-muted/20 p-3.5">
                <div class="flex items-center justify-between gap-2 text-xs">
                  <span class="font-medium text-foreground">网络速率</span>
                  <div class="flex items-center gap-2 text-[11px] text-muted-foreground">
                    <span class="inline-flex items-center gap-1">
                      <span class="size-1.5 rounded-full" style="background-color: var(--primary)" />
                      RX
                    </span>
                    <span class="inline-flex items-center gap-1">
                      <span class="size-1.5 rounded-full" style="background-color: var(--chart-2)" />
                      TX
                    </span>
                  </div>
                </div>
                <Sparkline
                  :points="historyNetRx"
                  :secondary-points="historyNetTx"
                  :labels="historyLabels"
                  :max="historyNetMax"
                  :height="76"
                  stroke="var(--primary)"
                  secondary-stroke="var(--chart-2)"
                  primary-label="RX"
                  secondary-label="TX"
                  :format-value="formatBitrate"
                />
                <div class="flex items-center justify-between text-[11px] tabular-nums text-muted-foreground">
                  <span v-if="historyNetRxStats">↓ 峰 {{ formatBitrate(historyNetRxStats.max) }}</span>
                  <span v-if="historyNetTxStats">↑ 峰 {{ formatBitrate(historyNetTxStats.max) }}</span>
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
