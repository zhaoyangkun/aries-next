<script setup lang="ts">
/**
 * 自托管随机滑块拼图组件：
 * - 点击展开后按需向后端拉取随机缺口 PNG，避免浏览页面时浪费算力或提前过期；
 * - 使用 Pointer Events（兼容鼠标/触摸/触控板）与键盘方向键操作，全程 transform GPU 合成；
 * - 拖动结束后交由后端一次性校验位置、耗时与轨迹，成功返回绑定作用域的 Token。
 */
import { resolveFormError } from '~/utils/formErrors'

interface SliderChallenge {
  challenge_id: string
  background: string
  piece: string
  canvas_width: number
  canvas_height: number
  piece_width: number
  piece_height: number
  piece_y: number
  expires_at: number
}

interface TrailPoint {
  x: number
  y: number
  t: number
}

const props = defineProps<{
  scope: 'comment' | 'link_apply' | 'article_unlock' | 'search_ask' | 'subscription'
}>()

const emit = defineEmits<{
  verified: [token: string]
  cleared: []
}>()

const HANDLE_WIDTH_PX = 42
const KEY_STEP_PX = 8
const KEY_FAST_STEP_PX = 20
const MAX_TRAIL_POINTS = 240
const SAMPLE_INTERVAL_MS = 12

const expanded = ref(false)
const loading = ref(false)
const verifying = ref(false)
const solved = ref(false)
const failed = ref(false)
const errorText = ref('')
const challenge = ref<SliderChallenge | null>(null)

const trackRef = ref<HTMLElement | null>(null)
const dragging = ref(false)
const sliderX = ref(0)
const trackWidth = ref(300)

let dragStartClientX = 0
let dragStartClientY = 0
let dragStartSliderX = 0
let dragStartMs = 0
let lastSampleMs = 0
let activePointerId: number | null = null
let trail: TrailPoint[] = []
let autoTimer: ReturnType<typeof setTimeout> | null = null

const maxPieceX = computed(() => {
  const ch = challenge.value
  return ch ? ch.canvas_width - ch.piece_width : 248
})

const maxHandleX = computed(() => Math.max(1, trackWidth.value - HANDLE_WIDTH_PX))

const handleX = computed(() => {
  if (maxPieceX.value <= 0) return 0
  return (sliderX.value / maxPieceX.value) * maxHandleX.value
})

const pieceTopPct = computed(() => {
  const ch = challenge.value
  return ch ? `${(ch.piece_y / ch.canvas_height) * 100}%` : '0%'
})

const pieceWidthPct = computed(() => {
  const ch = challenge.value
  return ch ? `${(ch.piece_width / ch.canvas_width) * 100}%` : '17.3333%'
})

const pieceHeightPct = computed(() => {
  const ch = challenge.value
  return ch ? `${(ch.piece_height / ch.canvas_height) * 100}%` : '34.6667%'
})

const pieceTransform = computed(() => {
  const ch = challenge.value
  if (!ch || ch.piece_width <= 0) return 'translate3d(0, 0, 0)'
  // translateX 百分比相对于拼图自身宽度计算，可在任意响应式宽度下精准对齐画布坐标系。
  return `translate3d(${(sliderX.value / ch.piece_width) * 100}%, 0, 0)`
})

const progressWidthPx = computed(() => handleX.value + HANDLE_WIDTH_PX)

function clearAutoTimer() {
  if (autoTimer !== null) {
    clearTimeout(autoTimer)
    autoTimer = null
  }
}

function measureTrack() {
  if (trackRef.value) {
    trackWidth.value = trackRef.value.getBoundingClientRect().width || 300
  }
}

async function openAndLoad() {
  if (solved.value) return
  expanded.value = true
  if (!challenge.value) {
    await loadChallenge()
  }
  else {
    await nextTick()
    measureTrack()
  }
}

function collapse() {
  clearAutoTimer()
  expanded.value = false
  errorText.value = ''
  failed.value = false
}

async function loadChallenge() {
  if (loading.value || verifying.value) return
  clearAutoTimer()
  loading.value = true
  failed.value = false
  errorText.value = ''
  sliderX.value = 0
  trail = []
  try {
    const data = await $fetch<SliderChallenge>('/api/public/captcha/slider', {
      query: { scope: props.scope },
    })
    challenge.value = data
    await nextTick()
    measureTrack()
  }
  catch (err) {
    challenge.value = null
    errorText.value = resolveFormError(err, '获取拼图失败，请点击刷新重试')
  }
  finally {
    loading.value = false
  }
}

function pushTrailPoint(x: number, y: number, force = false) {
  const now = performance.now()
  const elapsed = Math.max(0, Math.round(now - dragStartMs))
  if (!force && now - lastSampleMs < SAMPLE_INTERVAL_MS) return
  if (trail.length >= MAX_TRAIL_POINTS) return
  lastSampleMs = now
  trail.push({
    x: Math.round(x * 10) / 10,
    y: Math.round(y * 10) / 10,
    t: elapsed,
  })
}

function clampPieceX(value: number): number {
  return Math.max(0, Math.min(maxPieceX.value, value))
}

function onPointerDown(event: PointerEvent) {
  if (event.button !== 0 || loading.value || verifying.value || solved.value || !challenge.value) return
  clearAutoTimer()
  measureTrack()
  failed.value = false
  errorText.value = ''
  dragging.value = true
  activePointerId = event.pointerId
  dragStartClientX = event.clientX
  dragStartClientY = event.clientY
  dragStartSliderX = sliderX.value
  dragStartMs = performance.now()
  lastSampleMs = 0
  trail = []
  pushTrailPoint(sliderX.value, 0, true)
  ;(event.currentTarget as HTMLElement | null)?.setPointerCapture?.(event.pointerId)
}

function onPointerMove(event: PointerEvent) {
  if (!dragging.value || event.pointerId !== activePointerId) return
  const dx = event.clientX - dragStartClientX
  const dy = event.clientY - dragStartClientY
  const deltaPieceX = (dx / maxHandleX.value) * maxPieceX.value
  const nextX = clampPieceX(dragStartSliderX + deltaPieceX)
  sliderX.value = nextX
  pushTrailPoint(nextX, dy)
}

function onPointerCancel(event: PointerEvent) {
  if (!dragging.value || event.pointerId !== activePointerId) return
  dragging.value = false
  activePointerId = null
  sliderX.value = 0
  trail = []
}

async function onPointerUp(event: PointerEvent) {
  if (!dragging.value || event.pointerId !== activePointerId) return
  dragging.value = false
  activePointerId = null
  const dy = event.clientY - dragStartClientY
  pushTrailPoint(sliderX.value, dy, true)
  if (sliderX.value < 6) {
    sliderX.value = 0
    trail = []
    return
  }
  await submitVerify()
}

function onKeydown(event: KeyboardEvent) {
  if (loading.value || verifying.value || solved.value || !challenge.value) return
  if (event.key === 'ArrowRight' || event.key === 'ArrowLeft') {
    event.preventDefault()
    if (trail.length === 0) {
      dragStartMs = performance.now()
      lastSampleMs = 0
      pushTrailPoint(sliderX.value, 0, true)
    }
    const step = event.shiftKey ? KEY_FAST_STEP_PX : KEY_STEP_PX
    const dir = event.key === 'ArrowRight' ? 1 : -1
    sliderX.value = clampPieceX(sliderX.value + dir * step)
    pushTrailPoint(sliderX.value, 0, true)
    return
  }
  if (event.key === 'Enter' || event.key === ' ') {
    event.preventDefault()
    if (sliderX.value >= 6) {
      pushTrailPoint(sliderX.value, 0, true)
      void submitVerify()
    }
  }
}

async function submitVerify() {
  const ch = challenge.value
  if (!ch || verifying.value || solved.value) return
  verifying.value = true
  errorText.value = ''
  const durationMs = Math.max(0, Math.round(performance.now() - dragStartMs))
  try {
    const res = await $fetch<{ token: string, expires_at: number }>('/api/public/captcha/slider/verify', {
      method: 'POST',
      body: {
        challenge_id: ch.challenge_id,
        x: Math.round(sliderX.value * 10) / 10,
        duration_ms: durationMs,
        trail,
      },
    })
    solved.value = true
    emit('verified', res.token)
    // 验证通过后短暂展示成功高亮，再自动收起为紧凑状态标签。
    autoTimer = setTimeout(() => {
      expanded.value = false
    }, 420)
  }
  catch (err) {
    failed.value = true
    errorText.value = resolveFormError(err, '拼图未对齐，正在刷新…')
    emit('cleared')
    autoTimer = setTimeout(() => {
      sliderX.value = 0
      void loadChallenge()
    }, 520)
  }
  finally {
    verifying.value = false
  }
}

function reset() {
  clearAutoTimer()
  solved.value = false
  failed.value = false
  expanded.value = false
  errorText.value = ''
  sliderX.value = 0
  challenge.value = null
  trail = []
  emit('cleared')
}

defineExpose({ reset })

onBeforeUnmount(() => {
  clearAutoTimer()
})
</script>

<template>
  <div class="w-full max-w-[300px]">
    <div
      v-if="!expanded"
      class="inline-flex items-center gap-2 rounded-lg border border-border/80 bg-muted/35 px-3 py-2 text-xs"
    >
      <button
        type="button"
        class="inline-flex items-center gap-1.5 font-medium transition-colors"
        :class="solved ? 'text-emerald-600 dark:text-emerald-400' : 'text-foreground hover:text-primary'"
        :disabled="solved"
        @click="openAndLoad"
      >
        <span aria-hidden="true">{{ solved ? '✓' : '⇥' }}</span>
        <span>{{ solved ? '已通过滑块验证' : '点击完成滑块验证' }}</span>
      </button>
    </div>

    <div
      v-else
      class="rounded-xl border border-border bg-card p-2.5 shadow-sm"
      :class="{ 'slider-shake': failed }"
    >
      <div class="mb-2 flex items-center justify-between gap-2 text-xs">
        <span class="font-medium text-foreground">拖动滑块完成拼图</span>
        <div class="flex items-center gap-1.5">
          <button
            type="button"
            class="rounded px-1.5 py-0.5 text-muted-foreground transition-colors hover:bg-muted hover:text-foreground disabled:opacity-50"
            :disabled="loading || verifying || solved"
            title="换一张拼图"
            aria-label="刷新滑块拼图"
            @click="loadChallenge"
          >
            ↻ 换一张
          </button>
          <button
            type="button"
            class="rounded px-1 py-0.5 text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
            aria-label="收起滑块验证"
            @click="collapse"
          >
            ×
          </button>
        </div>
      </div>

      <div class="relative aspect-[2/1] w-full overflow-hidden rounded-lg border border-border/60 bg-muted/60 select-none">
        <img
          v-if="challenge"
          :src="challenge.background"
          alt="滑块验证背景图"
          class="pointer-events-none block h-full w-full"
          draggable="false"
        >
        <img
          v-if="challenge"
          :src="challenge.piece"
          alt=""
          aria-hidden="true"
          class="pointer-events-none absolute left-0 will-change-transform"
          :class="dragging ? '' : 'transition-transform duration-150 ease-out'"
          :style="{
            top: pieceTopPct,
            width: pieceWidthPct,
            height: pieceHeightPct,
            transform: pieceTransform,
          }"
          draggable="false"
        >
        <div
          v-if="loading"
          class="absolute inset-0 grid place-items-center bg-background/60 text-xs text-muted-foreground backdrop-blur-[1px]"
        >
          正在生成拼图…
        </div>
        <div
          v-else-if="!challenge && errorText"
          class="absolute inset-0 grid place-items-center px-3 text-center text-xs text-destructive"
        >
          {{ errorText }}
        </div>
      </div>

      <div
        ref="trackRef"
        class="relative mt-2.5 h-9 w-full overflow-hidden rounded-lg border border-border/80 bg-muted/50 select-none touch-none"
      >
        <div
          class="pointer-events-none absolute inset-y-0 left-0 rounded-l-lg"
          :class="[
            failed ? 'bg-destructive/20' : solved ? 'bg-emerald-500/20' : 'bg-primary/15',
            dragging ? '' : 'transition-[width] duration-150 ease-out',
          ]"
          :style="{ width: `${progressWidthPx}px` }"
        />
        <span
          class="pointer-events-none flex h-full w-full items-center justify-center pl-8 text-xs transition-opacity"
          :class="[
            sliderX > 12 ? 'opacity-0' : 'opacity-100',
            failed ? 'text-destructive' : solved ? 'text-emerald-600 dark:text-emerald-400' : 'text-muted-foreground',
          ]"
        >
          {{ verifying ? '正在校验…' : failed ? '请重试' : '向右拖动滑块对齐缺口' }}
        </span>
        <button
          type="button"
          role="slider"
          aria-label="滑块拼图拖动手柄"
          :aria-valuemin="0"
          :aria-valuemax="maxPieceX"
          :aria-valuenow="Math.round(sliderX)"
          :disabled="loading || verifying || solved || !challenge"
          class="absolute inset-y-0 left-0 flex w-[42px] cursor-grab items-center justify-center rounded-lg border text-sm font-medium shadow-xs outline-none will-change-transform active:cursor-grabbing focus-visible:ring-2 focus-visible:ring-primary/50 disabled:cursor-not-allowed disabled:opacity-60"
          :class="[
            failed
              ? 'border-destructive bg-destructive text-destructive-foreground'
              : solved
                ? 'border-emerald-600 bg-emerald-600 text-white'
                : 'border-border bg-background text-foreground hover:border-primary/60 hover:text-primary',
            dragging ? '' : 'transition-transform duration-150 ease-out',
          ]"
          :style="{ transform: `translate3d(${handleX}px, 0, 0)` }"
          @pointerdown="onPointerDown"
          @pointermove="onPointerMove"
          @pointerup="onPointerUp"
          @pointercancel="onPointerCancel"
          @keydown="onKeydown"
        >
          <span aria-hidden="true">{{ verifying ? '…' : solved ? '✓' : failed ? '!' : '→' }}</span>
        </button>
      </div>

      <p v-if="errorText && challenge" class="m-0 mt-1.5 text-[11px] text-destructive" role="alert">
        {{ errorText }}
      </p>
    </div>
  </div>
</template>

<style scoped>
@keyframes slider-shake {
  0%, 100% {
    transform: translate3d(0, 0, 0);
  }
  20%, 60% {
    transform: translate3d(-4px, 0, 0);
  }
  40%, 80% {
    transform: translate3d(4px, 0, 0);
  }
}

.slider-shake {
  animation: slider-shake 0.32s ease;
}

@media (prefers-reduced-motion: reduce) {
  .slider-shake {
    animation: none;
  }
}
</style>
