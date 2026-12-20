<script setup lang="ts">
/**
 * 运行日志联动直方图（Grafana Loki / Kibana 风格）：
 * - 展示连续补零分桶（ERROR / WARN / 其余堆叠柱）；
 * - 悬停显示精确时间段与各级别条数；
 * - 点击任意柱子向父组件发出 `zoom(startIso, endIso)`，支持逐级下钻与返回。
 */
import { computed, ref } from 'vue'
import dayjs from 'dayjs'
import { Undo2Icon } from '@lucide/vue'
import { Button } from '@/components/ui/button'
import type { LogStatsBucket } from '@/modules/logs/api/logs'

const props = defineProps<{
  buckets: LogStatsBucket[]
  bucketSeconds: number
  loading?: boolean
  canZoomBack?: boolean
}>()

const emit = defineEmits<{
  zoom: [range: { start: string, end: string }]
  zoomBack: []
}>()

const hoveredIndex = ref<number | null>(null)

const maxTotal = computed(() =>
  Math.max(
    1,
    ...props.buckets.map(b => b.ERROR + b.WARN + b.INFO + b.DEBUG + b.TRACE),
  ),
)

const totalLogs = computed(() =>
  props.buckets.reduce((acc, b) => acc + b.ERROR + b.WARN + b.INFO + b.DEBUG + b.TRACE, 0),
)

function bucketTotal(bucket: LogStatsBucket): number {
  return bucket.ERROR + bucket.WARN + bucket.INFO + bucket.DEBUG + bucket.TRACE
}

function segmentHeight(count: number): string {
  if (count <= 0)
    return '0%'
  return `${Math.max((count / maxTotal.value) * 100, 3)}%`
}

function formatAxisLabel(iso: string): string {
  const parsed = dayjs(iso)
  if (!parsed.isValid())
    return ''
  return props.bucketSeconds >= 86400
    ? parsed.format('MM-DD')
    : parsed.format('MM-DD HH:mm')
}

function formatBucketRange(bucket: LogStatsBucket): string {
  const start = dayjs(bucket.bucket)
  if (!start.isValid())
    return bucket.bucket
  const end = start.add(props.bucketSeconds, 'second')
  if (props.bucketSeconds >= 86400)
    return `${start.format('YYYY-MM-DD')}（按天）`
  return `${start.format('MM-DD HH:mm')} – ${end.format('HH:mm')}`
}

const bucketStepLabel = computed(() => {
  const s = props.bucketSeconds
  if (s >= 86400)
    return `${Math.round(s / 86400)} 天/桶`
  if (s >= 3600)
    return `${Math.round(s / 3600)} 小时/桶`
  return `${Math.max(1, Math.round(s / 60))} 分钟/桶`
})

const hoveredBucket = computed(() =>
  hoveredIndex.value === null ? null : (props.buckets[hoveredIndex.value] ?? null),
)

function handleBarClick(bucket: LogStatsBucket) {
  const start = dayjs(bucket.bucket)
  if (!start.isValid())
    return
  const end = start.add(Math.max(60, props.bucketSeconds), 'second')
  emit('zoom', {
    start: start.toDate().toISOString().replace('.000Z', 'Z'),
    end: end.toDate().toISOString().replace('.000Z', 'Z'),
  })
}
</script>

<template>
  <div class="rounded-lg border bg-card p-3.5">
    <div class="mb-2 flex flex-wrap items-center justify-between gap-2 text-xs">
      <div class="flex flex-wrap items-center gap-3">
        <span class="font-medium text-foreground">日志分布趋势</span>
        <span class="tabular-nums text-muted-foreground">
          共 {{ totalLogs.toLocaleString() }} 条 · {{ bucketStepLabel }}
        </span>
        <div class="hidden items-center gap-2.5 text-[11px] text-muted-foreground sm:flex">
          <span class="inline-flex items-center gap-1">
            <span class="size-2 rounded-xs bg-destructive/80" />ERROR
          </span>
          <span class="inline-flex items-center gap-1">
            <span class="size-2 rounded-xs bg-amber-500/80" />WARN
          </span>
          <span class="inline-flex items-center gap-1">
            <span class="size-2 rounded-xs bg-blue-500/55" />INFO
          </span>
          <span class="inline-flex items-center gap-1">
            <span class="size-2 rounded-xs bg-muted-foreground/35" />DEBUG/TRACE
          </span>
        </div>
      </div>

      <div class="flex items-center gap-2">
        <div class="relative flex items-center">
          <span
            class="text-[11px] text-muted-foreground"
            :class="hoveredBucket ? 'invisible' : ''"
          >
            点击任意柱条可下钻该时段
          </span>
          <span
            v-if="hoveredBucket"
            class="pointer-events-none absolute right-0 top-1/2 z-10 -translate-y-1/2 whitespace-nowrap rounded bg-muted px-2 py-0.5 text-[11px] tabular-nums text-foreground"
          >
            {{ formatBucketRange(hoveredBucket) }} ·
            <span class="text-destructive">E {{ hoveredBucket.ERROR }}</span> ·
            <span class="text-amber-600 dark:text-amber-400">W {{ hoveredBucket.WARN }}</span> ·
            <span class="text-blue-600 dark:text-blue-400">I {{ hoveredBucket.INFO }}</span> ·
            <span class="text-muted-foreground">D {{ hoveredBucket.DEBUG + hoveredBucket.TRACE }}</span>
          </span>
        </div>
        <Button
          v-if="canZoomBack"
          variant="outline"
          size="sm"
          class="h-6 gap-1 px-2 text-[11px]"
          @click="emit('zoomBack')"
        >
          <Undo2Icon class="size-3" />
          返回上一时段
        </Button>
      </div>
    </div>

    <div
      v-if="buckets.length > 0"
      class="relative flex h-20 items-stretch gap-0.5 pt-1"
      :class="loading ? 'opacity-60 transition-opacity' : ''"
      @mouseleave="hoveredIndex = null"
    >
      <button
        v-for="(bucket, idx) in buckets"
        :key="bucket.bucket"
        type="button"
        class="group relative flex min-w-0 flex-1 cursor-pointer flex-col justify-end rounded-xs px-[0.5px] transition-colors hover:bg-primary/10 focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-primary"
        :aria-label="`${formatBucketRange(bucket)}，共 ${bucketTotal(bucket)} 条`"
        @mouseenter="hoveredIndex = idx"
        @focus="hoveredIndex = idx"
        @click="handleBarClick(bucket)"
      >
        <div
          v-if="bucket.ERROR > 0"
          class="w-full rounded-t-[2px] bg-destructive/80 group-hover:bg-destructive"
          :style="{ height: segmentHeight(bucket.ERROR) }"
        />
        <div
          v-if="bucket.WARN > 0"
          class="w-full bg-amber-500/80 group-hover:bg-amber-500"
          :class="bucket.ERROR === 0 ? 'rounded-t-[2px]' : ''"
          :style="{ height: segmentHeight(bucket.WARN) }"
        />
        <div
          v-if="bucket.INFO > 0"
          class="w-full bg-blue-500/50 group-hover:bg-blue-500/75"
          :class="bucket.ERROR === 0 && bucket.WARN === 0 ? 'rounded-t-[2px]' : ''"
          :style="{ height: segmentHeight(bucket.INFO) }"
        />
        <div
          v-if="bucket.DEBUG + bucket.TRACE > 0"
          class="w-full rounded-b-[2px] bg-muted-foreground/30 group-hover:bg-muted-foreground/50"
          :class="bucket.ERROR === 0 && bucket.WARN === 0 && bucket.INFO === 0 ? 'rounded-t-[2px]' : ''"
          :style="{ height: segmentHeight(bucket.DEBUG + bucket.TRACE) }"
        />
        <!-- 空桶底线标记，保持连续时间轴清晰可见 -->
        <div
          v-if="bucketTotal(bucket) === 0"
          class="h-[2px] w-full rounded-full bg-border/60"
        />
      </button>
    </div>

    <div
      v-else
      class="flex h-20 items-center justify-center rounded border border-dashed text-xs text-muted-foreground"
    >
      当前时间窗口暂无分桶数据
    </div>

    <div
      v-if="buckets.length > 0"
      class="mt-1.5 flex justify-between text-[10px] tabular-nums text-muted-foreground"
    >
      <span>{{ formatAxisLabel(buckets[0]!.bucket) }}</span>
      <span v-if="buckets.length >= 3">{{ formatAxisLabel(buckets[Math.floor(buckets.length / 2)]!.bucket) }}</span>
      <span>{{ formatAxisLabel(buckets[buckets.length - 1]!.bucket) }}</span>
    </div>
  </div>
</template>
