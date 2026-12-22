<script setup lang="ts">
/**
 * 响应式 SVG 趋势图组件（面积折线图 / 柱状图双模式）：
 * 直接消费 OKLCH 语义 CSS 变量，切换亮暗模式及 8 套主题色时即时生效，无需 Canvas 重绘。
 */
import {
  buildAreaPath,
  buildSmoothLinePath,
  computeDayDelta,
  computeNiceYTicks,
  formatShortDay,
  pickXAxisLabelIndices,
  type ChartPoint,
} from '@/modules/dashboard/utils/chart-math'

const props = withDefaults(defineProps<{
  points: ChartPoint[]
  mode?: 'area' | 'bar'
  height?: number
}>(), {
  mode: 'area',
  height: 220,
})

const gradientId = useId()
const containerRef = ref<HTMLElement | null>(null)
const containerWidth = ref(640)
const hoveredIndex = ref<number | null>(null)
const pinnedIndex = ref<number | null>(null)
const activeIndex = computed(() => hoveredIndex.value ?? pinnedIndex.value)

let resizeObserver: ResizeObserver | null = null

function onOutsidePointerDown(event: PointerEvent) {
  const el = containerRef.value
  if (el && event.target instanceof Node && !el.contains(event.target)) {
    pinnedIndex.value = null
  }
}

watch(pinnedIndex, (value) => {
  if (value !== null) {
    document.addEventListener('pointerdown', onOutsidePointerDown)
  }
  else {
    document.removeEventListener('pointerdown', onOutsidePointerDown)
  }
})

// 切换统计区间（7/30/90 天）时清空悬停与锁定下标，防止越界
watch(() => props.points, () => {
  hoveredIndex.value = null
  pinnedIndex.value = null
})

onMounted(() => {
  const el = containerRef.value
  if (!el) return
  containerWidth.value = Math.max(280, Math.round(el.clientWidth || 640))
  resizeObserver = new ResizeObserver((entries) => {
    const width = entries[0]?.contentRect.width
    if (width && width > 0) {
      containerWidth.value = Math.max(280, Math.round(width))
    }
  })
  resizeObserver.observe(el)
})

onBeforeUnmount(() => {
  resizeObserver?.disconnect()
  document.removeEventListener('pointerdown', onOutsidePointerDown)
})

const PADDING = { top: 16, right: 16, bottom: 30, left: 40 }

const plotWidth = computed(() => Math.max(120, containerWidth.value - PADDING.left - PADDING.right))
const plotHeight = computed(() => Math.max(80, props.height - PADDING.top - PADDING.bottom))
const baselineY = computed(() => PADDING.top + plotHeight.value)

const maxRawViews = computed(() =>
  Math.max(0, ...props.points.map(point => point.views)),
)
const yTicks = computed(() => computeNiceYTicks(maxRawViews.value, 4))
const yMax = computed(() => yTicks.value[yTicks.value.length - 1] ?? 1)

function yForValue(value: number): number {
  return PADDING.top + plotHeight.value - (Math.max(0, value) / Math.max(1, yMax.value)) * plotHeight.value
}

const slotWidth = computed(() => {
  const count = Math.max(1, props.points.length)
  return plotWidth.value / count
})

const screenPoints = computed(() => {
  const count = props.points.length
  if (count === 0) return []
  return props.points.map((point, index) => {
    const x = props.mode === 'bar'
      ? PADDING.left + slotWidth.value * (index + 0.5)
      : count === 1
        ? PADDING.left + plotWidth.value / 2
        : PADDING.left + (plotWidth.value * index) / (count - 1)
    return {
      x,
      y: yForValue(point.views),
      point,
      index,
    }
  })
})

const barWidth = computed(() => Math.min(28, Math.max(4, slotWidth.value * 0.62)))

const linePath = computed(() => buildSmoothLinePath(screenPoints.value))
const areaPath = computed(() => buildAreaPath(screenPoints.value, baselineY.value))

const xLabelIndices = computed(() => {
  const maxLabels = containerWidth.value < 440 ? 4 : containerWidth.value < 680 ? 6 : 8
  return pickXAxisLabelIndices(props.points.length, maxLabels)
})

const activeItem = computed(() => {
  const idx = activeIndex.value
  if (idx === null) return null
  return screenPoints.value[idx] ?? null
})

const activeDelta = computed(() =>
  activeItem.value ? computeDayDelta(props.points, activeItem.value.index) : null,
)

const tooltipStyle = computed(() => {
  const item = activeItem.value
  if (!item) return {}
  const ratio = item.x / Math.max(1, containerWidth.value)
  const translateX = ratio > 0.78 ? '-100%' : ratio < 0.22 ? '0%' : '-50%'
  // Flip tooltip below the marker when close to the top edge so it never covers the card heading.
  if (item.y < 76) {
    return {
      left: `${item.x}px`,
      top: `${Math.min(props.height - 8, item.y + 12)}px`,
      transform: `translate(${translateX}, 0)`,
    }
  }
  return {
    left: `${item.x}px`,
    top: `${item.y - 12}px`,
    transform: `translate(${translateX}, -100%)`,
  }
})

function findNearestPointIndex(clientX: number): number | null {
  const el = containerRef.value
  const pts = screenPoints.value
  if (!el || pts.length === 0) return null
  const rect = el.getBoundingClientRect()
  const relX = clientX - rect.left
  let nearest = 0
  let bestDist = Infinity
  for (let i = 0; i < pts.length; i++) {
    const dist = Math.abs(pts[i]!.x - relX)
    if (dist < bestDist) {
      bestDist = dist
      nearest = i
    }
  }
  return nearest
}

function onPointerMove(event: PointerEvent) {
  // 触屏走轻点锁定 tooltip，避免与纵向滚动手势冲突
  if (event.pointerType === 'touch') return
  const nearest = findNearestPointIndex(event.clientX)
  if (nearest !== null) hoveredIndex.value = nearest
}

function onPointerDown(event: PointerEvent) {
  if (event.pointerType !== 'touch') return
  const nearest = findNearestPointIndex(event.clientX)
  if (nearest === null) return
  pinnedIndex.value = pinnedIndex.value === nearest ? null : nearest
}

function onPointerLeave() {
  hoveredIndex.value = null
}

function onBlur() {
  hoveredIndex.value = null
  pinnedIndex.value = null
}

function onKeydown(event: KeyboardEvent) {
  const len = props.points.length
  if (len === 0) return
  if (event.key === 'ArrowRight') {
    event.preventDefault()
    pinnedIndex.value = null
    hoveredIndex.value = activeIndex.value === null ? 0 : Math.min(len - 1, activeIndex.value + 1)
  }
  else if (event.key === 'ArrowLeft') {
    event.preventDefault()
    pinnedIndex.value = null
    hoveredIndex.value = activeIndex.value === null ? len - 1 : Math.max(0, activeIndex.value - 1)
  }
  else if (event.key === 'Escape') {
    hoveredIndex.value = null
    pinnedIndex.value = null
  }
}

const totalViews = computed(() => props.points.reduce((sum, p) => sum + p.views, 0))
</script>

<template>
  <div
    ref="containerRef"
    class="relative w-full select-none rounded-lg border border-border/70 bg-muted/15 outline-none focus-visible:ring-2 focus-visible:ring-ring/40"
    :style="{ height: `${height}px` }"
    tabindex="0"
    role="img"
    :aria-label="`每日阅读趋势图，共 ${points.length} 天，累计 ${totalViews} 次阅读，峰值 ${maxRawViews} 次`"
    @pointerdown="onPointerDown"
    @pointermove="onPointerMove"
    @pointerleave="onPointerLeave"
    @keydown="onKeydown"
    @blur="onBlur"
  >
    <div v-if="points.length === 0" class="grid h-full place-items-center text-xs text-muted-foreground">
      区间内暂无趋势数据
    </div>
    <svg
      v-else
      :viewBox="`0 0 ${containerWidth} ${height}`"
      class="block size-full overflow-visible"
      aria-hidden="true"
    >
      <defs>
        <linearGradient :id="`trend-fill-${gradientId}`" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stop-color="var(--primary)" stop-opacity="0.28" />
          <stop offset="100%" stop-color="var(--primary)" stop-opacity="0.01" />
        </linearGradient>
      </defs>

      <!-- Horizontal grid lines + Y-axis labels -->
      <g v-for="tick in yTicks" :key="tick">
        <line
          :x1="PADDING.left"
          :x2="containerWidth - PADDING.right"
          :y1="yForValue(tick)"
          :y2="yForValue(tick)"
          stroke="var(--border)"
          :stroke-dasharray="tick === 0 ? undefined : '3 4'"
          stroke-width="1"
        />
        <text
          :x="PADDING.left - 8"
          :y="yForValue(tick) + 3.5"
          text-anchor="end"
          fill="var(--muted-foreground)"
          font-size="10.5"
          class="tabular-nums"
        >{{ tick }}</text>
      </g>

      <!-- X-axis date labels -->
      <text
        v-for="idx in xLabelIndices"
        :key="`x-${idx}`"
        :x="screenPoints[idx]?.x ?? 0"
        :y="height - 9"
        :text-anchor="idx === 0 ? 'start' : idx === points.length - 1 ? 'end' : 'middle'"
        fill="var(--muted-foreground)"
        font-size="10.5"
        class="tabular-nums"
      >{{ formatShortDay(points[idx]?.day ?? '') }}</text>

      <!-- Area / Line series -->
      <template v-if="mode === 'area'">
        <path
          :d="areaPath"
          :fill="`url(#trend-fill-${gradientId})`"
        />
        <path
          :d="linePath"
          fill="none"
          stroke="var(--primary)"
          stroke-width="2"
          stroke-linecap="round"
          stroke-linejoin="round"
        />
        <!-- Single-point series has no line segment, so draw a visible marker explicitly. -->
        <circle
          v-if="screenPoints.length === 1"
          :cx="screenPoints[0]!.x"
          :cy="screenPoints[0]!.y"
          r="4"
          fill="var(--card)"
          stroke="var(--primary)"
          stroke-width="2"
        />
      </template>

      <!-- Bar series -->
      <template v-else>
        <rect
          v-for="item in screenPoints"
          :key="`bar-${item.point.day}`"
          :x="item.x - barWidth / 2"
          :y="item.point.views > 0 ? Math.min(baselineY - 2, item.y) : baselineY - 1.5"
          :width="barWidth"
          :height="item.point.views > 0 ? Math.max(2, baselineY - item.y) : 1.5"
          rx="3"
          fill="var(--primary)"
          :fill-opacity="activeIndex === null ? 0.78 : activeIndex === item.index ? 1 : 0.35"
          class="transition-opacity duration-150"
        />
      </template>

      <!-- Active crosshair & halo marker -->
      <template v-if="activeItem">
        <line
          :x1="activeItem.x"
          :x2="activeItem.x"
          :y1="PADDING.top"
          :y2="baselineY"
          stroke="var(--primary)"
          stroke-opacity="0.38"
          stroke-dasharray="3 3"
          stroke-width="1"
        />
        <circle
          :cx="activeItem.x"
          :cy="activeItem.y"
          r="6"
          fill="var(--primary)"
          fill-opacity="0.18"
        />
        <circle
          :cx="activeItem.x"
          :cy="activeItem.y"
          r="3.5"
          fill="var(--card)"
          stroke="var(--primary)"
          stroke-width="2"
        />
      </template>
    </svg>

    <!-- Floating tooltip popover -->
    <div
      v-if="activeItem"
      class="pointer-events-none absolute z-10 min-w-28 rounded-lg border border-border/80 bg-popover px-3 py-2 text-xs shadow-md"
      :style="tooltipStyle"
    >
      <p class="m-0 font-medium text-muted-foreground tabular-nums">{{ activeItem.point.day }}</p>
      <div class="mt-0.5 flex items-baseline justify-between gap-3">
        <span class="font-semibold text-foreground tabular-nums">{{ activeItem.point.views }} 次阅读</span>
        <span
          v-if="activeDelta"
          class="text-[11px] tabular-nums"
          :class="
            activeDelta.startsWith('+')
              ? 'text-success'
              : activeDelta.startsWith('-')
                ? 'text-destructive'
                : 'text-muted-foreground'
          "
        >{{ activeDelta }}</span>
      </div>
    </div>
  </div>
</template>
