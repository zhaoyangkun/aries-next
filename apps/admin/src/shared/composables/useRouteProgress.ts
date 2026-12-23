/**
 * 路由切换顶部进度条控制器（零依赖、GPU 合成驱动）。
 *
 * 相比 NProgress（500ms linear + 200ms 阶跃定时器 + 阴影 peg），这里采用：
 * - 120ms 延迟显现：快速/缓存路由切换不闪现，消除「晃一下就消失」的顿挫；
 * - rAF 帧率无关指数逼近：在 60Hz / 120Hz / 144Hz 屏幕上均保持连续顺滑；
 * - 并发计数与异常兜底：避免快速连续导航提前关闭或懒加载失败时卡死。
 */
import { readonly, ref } from 'vue'

const SHOW_DELAY_MS = 120
const INITIAL_PROGRESS = 0.08
const MAX_PENDING_PROGRESS = 0.9
const APPROACH_RATE = 2.4
const FINISH_DURATION_MS = 180
const FADE_DURATION_MS = 160

const visible = ref(false)
const progress = ref(0)
const finishing = ref(false)

let activeCount = 0
let showTimer: ReturnType<typeof setTimeout> | null = null
let hideTimer: ReturnType<typeof setTimeout> | null = null
let fadeTimer: ReturnType<typeof setTimeout> | null = null
let rafId: number | null = null
let lastTimestamp = 0

function clearTimers() {
  if (showTimer !== null) {
    clearTimeout(showTimer)
    showTimer = null
  }
  if (hideTimer !== null) {
    clearTimeout(hideTimer)
    hideTimer = null
  }
  if (fadeTimer !== null) {
    clearTimeout(fadeTimer)
    fadeTimer = null
  }
}

function stopLoop() {
  if (rafId !== null && typeof cancelAnimationFrame === 'function') {
    cancelAnimationFrame(rafId)
  }
  rafId = null
  lastTimestamp = 0
}

function prefersReducedMotion(): boolean {
  return (
    typeof window !== 'undefined'
    && typeof window.matchMedia === 'function'
    && window.matchMedia('(prefers-reduced-motion: reduce)').matches
  )
}

function step(timestamp: number) {
  if (activeCount <= 0) {
    stopLoop()
    return
  }
  if (lastTimestamp === 0) {
    lastTimestamp = timestamp
  }
  // 限制单帧 dt 上限，防止切回后台标签页时进度瞬间跳变
  const dt = Math.min(0.1, Math.max(0, (timestamp - lastTimestamp) / 1000))
  lastTimestamp = timestamp

  const remaining = MAX_PENDING_PROGRESS - progress.value
  if (remaining > 0.001) {
    progress.value = Math.min(
      MAX_PENDING_PROGRESS,
      progress.value + remaining * (1 - Math.exp(-dt * APPROACH_RATE)),
    )
  }

  rafId = requestAnimationFrame(step)
}

function revealBar() {
  showTimer = null
  if (activeCount <= 0) return

  finishing.value = false
  visible.value = true
  progress.value = INITIAL_PROGRESS

  if (!prefersReducedMotion() && typeof requestAnimationFrame === 'function') {
    lastTimestamp = 0
    rafId = requestAnimationFrame(step)
  }
}

function start() {
  activeCount += 1
  if (activeCount > 1) return

  clearTimers()
  stopLoop()
  finishing.value = false

  if (visible.value) {
    progress.value = INITIAL_PROGRESS
    if (!prefersReducedMotion() && typeof requestAnimationFrame === 'function') {
      lastTimestamp = 0
      rafId = requestAnimationFrame(step)
    }
    return
  }

  showTimer = setTimeout(revealBar, SHOW_DELAY_MS)
}

function done() {
  if (activeCount <= 0) return
  activeCount -= 1
  if (activeCount > 0) return

  stopLoop()

  // 尚未超过延迟阈值：直接取消，完全不闪烁
  if (showTimer !== null) {
    clearTimeout(showTimer)
    showTimer = null
    return
  }

  if (!visible.value) return

  finishing.value = true
  progress.value = 1

  const finishDelay = prefersReducedMotion() ? 0 : FINISH_DURATION_MS
  const fadeDelay = prefersReducedMotion() ? 0 : FADE_DURATION_MS

  hideTimer = setTimeout(() => {
    hideTimer = null
    visible.value = false
    fadeTimer = setTimeout(() => {
      fadeTimer = null
      if (activeCount === 0 && !visible.value) {
        progress.value = 0
        finishing.value = false
      }
    }, fadeDelay)
  }, finishDelay)
}

function reset() {
  activeCount = 0
  clearTimers()
  stopLoop()
  visible.value = false
  progress.value = 0
  finishing.value = false
}

export const routeProgress = {
  visible: readonly(visible),
  progress: readonly(progress),
  finishing: readonly(finishing),
  start,
  done,
  reset,
}

export { FADE_DURATION_MS, FINISH_DURATION_MS, SHOW_DELAY_MS }
