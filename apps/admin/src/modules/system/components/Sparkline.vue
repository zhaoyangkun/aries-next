<script setup lang="ts">
/**
 * 时序折线面积图（纯 SVG + HTML 叠层）：
 * - 三次贝塞尔平滑曲线与柔和渐变面积，避免高频采样折线的生硬锯齿；
 * - 曲线使用 `preserveAspectRatio="none"` 自适应宽度，`vector-effect="non-scaling-stroke"` 保持线宽稳定；
 * - 悬停端点、准星与读数胶囊均采用 HTML 叠层渲染，避免随 SVG 拉伸变形；
 * - 支持可选双序列（如网络 RX / TX 同图共享纵轴对比）与点击点位跳转日志。
 */
import { computed, ref, useId } from 'vue'

const props = withDefaults(defineProps<{
  /** 主序列数值（追加顺序即时间顺序）。 */
  points: number[]
  /** 可选副序列数值（与主序列共享纵轴，适合 RX / TX 同图对比）。 */
  secondaryPoints?: number[]
  /** 可选时间标签数组（与 points 下标对齐，用于悬停读数展示）。 */
  labels?: string[]
  /** 纵轴上限：缺省按序列实际峰值自适应；传入时取该值与实际峰值中的较大者。 */
  max?: number
  /** 图表高度（px）。 */
  height?: number
  /** 主序列描边与渐变色（支持 CSS 变量，默认主题主色）。 */
  stroke?: string
  /** 副序列描边与渐变色。 */
  secondaryStroke?: string
  /** 主序列悬停标签（双序列模式下用于区分）。 */
  primaryLabel?: string
  /** 副序列悬停标签。 */
  secondaryLabel?: string
  /** 悬停读数格式化函数；缺省直接输出保留 1 位小数的数值。 */
  formatValue?: (value: number) => string
  /** 数据不足两点时的等待提示文案。 */
  emptyText?: string
  /** 是否支持点击数据点触发 `select` 事件（用于历史图表一键跳转对应时段日志）。 */
  clickable?: boolean
}>(), {
  secondaryPoints: undefined,
  labels: undefined,
  max: undefined,
  height: 48,
  stroke: 'var(--primary)',
  secondaryStroke: 'var(--chart-2)',
  primaryLabel: '',
  secondaryLabel: '',
  formatValue: undefined,
  emptyText: '采样中…',
  clickable: false,
})

const emit = defineEmits<{
  select: [index: number]
}>()

// viewBox 宽度固定 100，横坐标表达相对比例；纵向留出上下安全边距避免描边裁切。
const WIDTH = 100
const PAD_X = 0.5
const PAD_Y = 6

const uid = useId()
const primaryGradientId = `spark-fill-primary-${uid}`
const secondaryGradientId = `spark-fill-secondary-${uid}`

const hasPrimary = computed(() => props.points.length >= 2)
const hasSecondary = computed(() => (props.secondaryPoints?.length ?? 0) >= 2)
const hasData = computed(() => hasPrimary.value || hasSecondary.value)

// 自适应峰值避免固定下限把低流量（如 0.02 req/s）压成贴底平线。
const peak = computed(() => {
  const all = props.secondaryPoints ? [...props.points, ...props.secondaryPoints] : props.points
  const dataMax = Math.max(0, ...all.filter(Number.isFinite))
  if (props.max !== undefined && props.max > 0)
    return Math.max(props.max, dataMax)
  return dataMax > 0 ? dataMax : 1
})

interface NormalizedPoint {
  /** SVG viewBox X（0–100）。 */
  x: number
  /** SVG viewBox Y（0–height）。 */
  y: number
  /** 容器左偏移百分比（0–100），用于 HTML 圆点与准星精准定位。 */
  xPct: number
  /** 容器顶偏移百分比（0–100）。 */
  yPct: number
  value: number
}

function normalizeSeries(values: number[]): NormalizedPoint[] {
  if (values.length < 2)
    return []
  const stepX = (WIDTH - PAD_X * 2) / (values.length - 1)
  const usableHeight = Math.max(1, props.height - PAD_Y * 2)
  return values.map((raw, index) => {
    const value = Number.isFinite(raw) ? raw : 0
    const x = PAD_X + index * stepX
    const ratio = Math.min(Math.max(value, 0), peak.value) / peak.value
    const y = props.height - PAD_Y - ratio * usableHeight
    return {
      x,
      y,
      xPct: (x / WIDTH) * 100,
      yPct: (y / props.height) * 100,
      value,
    }
  })
}

const primaryCoords = computed(() => normalizeSeries(props.points))
const secondaryCoords = computed(() => normalizeSeries(props.secondaryPoints ?? []))

// 中点水平切线贝塞尔曲线：平滑相邻点过渡且不会向下过冲到基线之外。
function toSmoothPath(coords: NormalizedPoint[]): string {
  const first = coords[0]
  if (!first)
    return ''
  if (coords.length === 1)
    return `M ${first.x.toFixed(2)} ${first.y.toFixed(2)}`
  const parts = [`M ${first.x.toFixed(2)} ${first.y.toFixed(2)}`]
  for (let i = 1; i < coords.length; i++) {
    const prev = coords[i - 1]!
    const curr = coords[i]!
    const midX = (prev.x + curr.x) / 2
    parts.push(
      `C ${midX.toFixed(2)} ${prev.y.toFixed(2)}, ${midX.toFixed(2)} ${curr.y.toFixed(2)}, ${curr.x.toFixed(2)} ${curr.y.toFixed(2)}`,
    )
  }
  return parts.join(' ')
}

function toAreaPath(coords: NormalizedPoint[]): string {
  if (coords.length < 2)
    return ''
  const first = coords[0]!
  const last = coords[coords.length - 1]!
  const baselineY = props.height - 1
  return `${toSmoothPath(coords)} L ${last.x.toFixed(2)} ${baselineY} L ${first.x.toFixed(2)} ${baselineY} Z`
}

const primaryLine = computed(() => toSmoothPath(primaryCoords.value))
const primaryArea = computed(() => toAreaPath(primaryCoords.value))
const secondaryLine = computed(() => toSmoothPath(secondaryCoords.value))
const secondaryArea = computed(() => toAreaPath(secondaryCoords.value))

// 最新点坐标（用于静态展示微亮端点）。
const lastPrimary = computed(() => primaryCoords.value[primaryCoords.value.length - 1] ?? null)
const lastSecondary = computed(() => secondaryCoords.value[secondaryCoords.value.length - 1] ?? null)

// 悬停交互：按指针横向比例映射到最近的采样下标。
const hoverIndex = ref<number | null>(null)

function handlePointerMove(event: PointerEvent) {
  const count = Math.max(primaryCoords.value.length, secondaryCoords.value.length)
  if (count < 2) {
    hoverIndex.value = null
    return
  }
  const el = event.currentTarget as HTMLElement | null
  if (!el)
    return
  const rect = el.getBoundingClientRect()
  if (rect.width <= 0)
    return
  const ratio = Math.min(1, Math.max(0, (event.clientX - rect.left) / rect.width))
  hoverIndex.value = Math.round(ratio * (count - 1))
}

function handlePointerLeave() {
  hoverIndex.value = null
}

function handleClick() {
  if (!props.clickable || hoverIndex.value === null)
    return
  emit('select', hoverIndex.value)
}

const hoveredPrimary = computed(() => {
  if (hoverIndex.value === null)
    return null
  return primaryCoords.value[hoverIndex.value] ?? null
})

const hoveredSecondary = computed(() => {
  if (hoverIndex.value === null)
    return null
  return secondaryCoords.value[hoverIndex.value] ?? null
})

const hoverXPct = computed(() => hoveredPrimary.value?.xPct ?? hoveredSecondary.value?.xPct ?? null)

const hoverLabel = computed(() => {
  if (hoverIndex.value === null || !props.labels)
    return ''
  return props.labels[hoverIndex.value] ?? ''
})

function formatDisplay(value: number): string {
  if (props.formatValue)
    return props.formatValue(value)
  return Number.isInteger(value) ? String(value) : value.toFixed(1)
}
</script>

<template>
  <div
    class="group relative w-full select-none overflow-hidden rounded-lg"
    :class="hasData ? (clickable ? 'cursor-pointer' : 'cursor-crosshair') : ''"
    :style="{ height: `${height}px` }"
    :title="clickable && hasData ? '点击曲线位置可跳转查看该时段运行日志' : undefined"
    @pointermove="handlePointerMove"
    @pointerleave="handlePointerLeave"
    @click="handleClick"
  >
    <!-- 向量画布：只负责网格基准线、渐变面积与平滑折线，禁止在拉伸 SVG 内绘制文字。 -->
    <svg
      :viewBox="`0 0 ${WIDTH} ${height}`"
      preserveAspectRatio="none"
      class="block size-full"
      role="img"
      aria-hidden="true"
    >
      <defs>
        <linearGradient :id="primaryGradientId" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" :stop-color="stroke" stop-opacity="0.28" />
          <stop offset="100%" :stop-color="stroke" stop-opacity="0.02" />
        </linearGradient>
        <linearGradient v-if="hasSecondary" :id="secondaryGradientId" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" :stop-color="secondaryStroke" stop-opacity="0.2" />
          <stop offset="100%" :stop-color="secondaryStroke" stop-opacity="0.02" />
        </linearGradient>
      </defs>

      <!-- 顶部与中线参考虚线 + 底部基线，弱化存在感让数据曲线成为视觉焦点。 -->
      <line
        :x1="0"
        :y1="PAD_Y"
        :x2="WIDTH"
        :y2="PAD_Y"
        class="stroke-border/60"
        stroke-width="1"
        stroke-dasharray="2 3"
        vector-effect="non-scaling-stroke"
      />
      <line
        :x1="0"
        :y1="height / 2"
        :x2="WIDTH"
        :y2="height / 2"
        class="stroke-border/50"
        stroke-width="1"
        stroke-dasharray="2 3"
        vector-effect="non-scaling-stroke"
      />
      <line
        x1="0"
        :y1="height - 1"
        :x2="WIDTH"
        :y2="height - 1"
        class="stroke-border/70"
        stroke-width="1"
        vector-effect="non-scaling-stroke"
      />

      <template v-if="hasData">
        <!-- 副序列放底层，主序列放顶层保证清晰度。 -->
        <path
          v-if="hasSecondary"
          :d="secondaryArea"
          :fill="`url(#${secondaryGradientId})`"
        />
        <path
          v-if="hasSecondary"
          :d="secondaryLine"
          fill="none"
          :stroke="secondaryStroke"
          stroke-width="1.5"
          stroke-linejoin="round"
          stroke-linecap="round"
          vector-effect="non-scaling-stroke"
        />

        <path
          v-if="hasPrimary"
          :d="primaryArea"
          :fill="`url(#${primaryGradientId})`"
        />
        <path
          v-if="hasPrimary"
          :d="primaryLine"
          fill="none"
          :stroke="stroke"
          stroke-width="1.75"
          stroke-linejoin="round"
          stroke-linecap="round"
          vector-effect="non-scaling-stroke"
        />
      </template>
    </svg>

    <!-- 静态实时端点圆点（HTML 渲染，不随 SVG 拉伸变形）。 -->
    <template v-if="hasData && hoverIndex === null">
      <span
        v-if="lastSecondary"
        class="pointer-events-none absolute size-1.5 -translate-x-1/2 -translate-y-1/2 rounded-full ring-2 ring-card"
        :style="{ left: `${lastSecondary.xPct}%`, top: `${lastSecondary.yPct}%`, backgroundColor: secondaryStroke }"
      />
      <span
        v-if="lastPrimary"
        class="pointer-events-none absolute size-2 -translate-x-1/2 -translate-y-1/2 rounded-full ring-2 ring-card"
        :style="{ left: `${lastPrimary.xPct}%`, top: `${lastPrimary.yPct}%`, backgroundColor: stroke }"
      />
    </template>

    <!-- 悬停准星与读数胶囊。 -->
    <template v-if="hasData && hoverXPct !== null">
      <span
        class="pointer-events-none absolute inset-y-0 w-px bg-foreground/20"
        :style="{ left: `${hoverXPct}%` }"
      />
      <span
        v-if="hoveredSecondary"
        class="pointer-events-none absolute size-2 -translate-x-1/2 -translate-y-1/2 rounded-full ring-2 ring-card"
        :style="{ left: `${hoveredSecondary.xPct}%`, top: `${hoveredSecondary.yPct}%`, backgroundColor: secondaryStroke }"
      />
      <span
        v-if="hoveredPrimary"
        class="pointer-events-none absolute size-2 -translate-x-1/2 -translate-y-1/2 rounded-full ring-2 ring-card"
        :style="{ left: `${hoveredPrimary.xPct}%`, top: `${hoveredPrimary.yPct}%`, backgroundColor: stroke }"
      />
      <div
        class="pointer-events-none absolute top-0 z-10 flex items-center gap-2 rounded-lg bg-popover/95 px-2 py-1 text-[11px] leading-none text-popover-foreground shadow-sm ring-1 ring-border tabular-nums backdrop-blur-xs"
        :class="hoverXPct > 55 ? 'left-1' : 'right-1'"
      >
        <span v-if="hoverLabel" class="text-muted-foreground">{{ hoverLabel }}</span>
        <span v-if="hoveredPrimary" class="inline-flex items-center gap-1 font-medium">
          <span class="size-1.5 rounded-full" :style="{ backgroundColor: stroke }" />
          <template v-if="primaryLabel">{{ primaryLabel }} </template>{{ formatDisplay(hoveredPrimary.value) }}
        </span>
        <span v-if="hoveredSecondary" class="inline-flex items-center gap-1 font-medium">
          <span class="size-1.5 rounded-full" :style="{ backgroundColor: secondaryStroke }" />
          <template v-if="secondaryLabel">{{ secondaryLabel }} </template>{{ formatDisplay(hoveredSecondary.value) }}
        </span>
      </div>
    </template>

    <!-- 采样等待态：HTML 叠层呈现，字形自然且与 shadcn 风格一致。 -->
    <div
      v-if="!hasData"
      class="pointer-events-none absolute inset-0 flex items-center justify-center"
    >
      <span class="inline-flex items-center gap-1.5 rounded-full bg-card/90 px-2.5 py-1 text-[11px] text-muted-foreground ring-1 ring-border/60 backdrop-blur-xs">
        <span class="size-1.5 animate-pulse rounded-full bg-primary/65" />
        {{ emptyText }}
      </span>
    </div>
  </div>
</template>
