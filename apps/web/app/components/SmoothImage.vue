<script setup lang="ts">
// 渐进式图片组件：
// - 加载期间展示柔和微光骨架占位（image-shimmer），避免大图直出导致的生硬闪烁。
// - 图片加载完成后先调用 img.decode()（在后台线程完成解码），再切到 opacity: 1 + scale(1) 的合成层过渡，
//   彻底消除大图首次绘制时的白闪与主线程卡顿感。
// - 兼容 SSR 水合与浏览器强缓存：挂载或 src 变更时主动检测 complete && naturalWidth > 0。
import type { CSSProperties } from 'vue'

defineOptions({ inheritAttrs: false })

const props = withDefaults(defineProps<{
  src: string
  alt?: string
  srcset?: string
  sizes?: string
  width?: number | string
  height?: number | string
  loading?: 'lazy' | 'eager'
  decoding?: 'async' | 'sync' | 'auto'
  fetchpriority?: 'high' | 'low' | 'auto'
  /** 外层占位容器类名（建议放 aspect-ratio、圆角与背景） */
  wrapperClass?: string
  /** 外层容器行内样式（例如精确 aspect-ratio） */
  wrapperStyle?: CSSProperties
  /** 传给 <img> 的额外类名（例如 object-cover / group-hover:scale） */
  imgClass?: string
  /** 传给 <img> 的额外行内样式（例如 view-transition-name） */
  imgStyle?: CSSProperties
  /** 错峰入场延迟（毫秒），避免同一批次缓存图片同时硬切出现 */
  revealDelayMs?: number
}>(), {
  alt: '',
  loading: 'lazy',
  decoding: 'async',
})

const emit = defineEmits<{
  load: [event: Event | null]
  error: [event: Event | string]
}>()

const imgRef = ref<HTMLImageElement | null>(null)
const loaded = ref(false)
const failed = ref(false)
let activeToken = 0
let revealTimer: ReturnType<typeof setTimeout> | null = null

function clearRevealTimer() {
  if (revealTimer !== null) {
    clearTimeout(revealTimer)
    revealTimer = null
  }
}

async function markDecoded(event: Event | null, token: number) {
  const el = imgRef.value
  if (el && typeof el.decode === 'function') {
    try {
      await el.decode()
    } catch {
      // 某些 SVG 或中断解码会抛异常，仍放行显示避免永远停在透明状态
    }
  }
  if (token !== activeToken) return
  if (props.revealDelayMs && props.revealDelayMs > 0) {
    clearRevealTimer()
    revealTimer = setTimeout(() => {
      if (token !== activeToken) return
      loaded.value = true
      emit('load', event)
    }, props.revealDelayMs)
    return
  }
  loaded.value = true
  emit('load', event)
}

function syncFromDom() {
  const el = imgRef.value
  if (!el) return
  if (el.complete && el.naturalWidth > 0) {
    const token = ++activeToken
    // 已在浏览器缓存中的图片直接平滑显现，避免 @load 不再触发导致永久不可见
    void markDecoded(null, token)
  }
}

function onLoad(event: Event) {
  const token = ++activeToken
  void markDecoded(event, token)
}

function onError(event: Event) {
  activeToken += 1
  clearRevealTimer()
  failed.value = true
  emit('error', event)
}

watch(() => props.src, () => {
  activeToken += 1
  clearRevealTimer()
  loaded.value = false
  failed.value = false
  nextTick(syncFromDom)
})

onMounted(() => {
  syncFromDom()
})

onBeforeUnmount(() => {
  activeToken += 1
  clearRevealTimer()
})
</script>

<template>
  <span
    class="relative block overflow-hidden"
    :class="[wrapperClass, !loaded && !failed ? 'image-shimmer' : 'bg-muted/40']"
    :style="wrapperStyle"
  >
    <template v-if="!failed">
      <img
        ref="imgRef"
        v-bind="$attrs"
        :src="src"
        :srcset="srcset"
        :sizes="sizes"
        :alt="alt"
        :width="width"
        :height="height"
        :loading="loading"
        :decoding="decoding"
        :fetchpriority="fetchpriority"
        :style="imgStyle"
        class="smooth-img"
        :class="[imgClass, { 'is-loaded': loaded }]"
        @load="onLoad"
        @error="onError"
      >
      <slot name="overlay" :loaded="loaded" />
    </template>
    <slot v-else name="fallback">
      <span class="grid h-full min-h-[120px] w-full place-items-center bg-muted text-xs text-muted-foreground">
        图片加载失败
      </span>
    </slot>
  </span>
</template>
