<script setup lang="ts">
// 全局错误页：404 与服务器错误差异化展示，沿用公开站极简编辑风与柔和微光
import type { NuxtError } from '#app'

const props = defineProps<{ error: NuxtError }>()

// 错误页渲染在默认布局之外，需单独注入主题 init script 防闪烁
useTheme()

const is404 = computed(() => props.error.statusCode === 404)

useSeoMeta({
  title: () => (is404.value ? '页面不存在' : '出错了'),
  robots: 'noindex',
})

function goHome() {
  clearError({ redirect: '/' })
}

function goBack() {
  if (import.meta.client && window.history.length > 1) {
    window.history.back()
  }
  else {
    goHome()
  }
}
</script>

<template>
  <div class="relative grid min-h-screen place-items-center overflow-hidden bg-background px-6 text-foreground">
    <!-- 柔和品牌微光：呼应首页 Hero 氛围而不喧宾夺主 -->
    <div
      class="pointer-events-none absolute inset-0"
      aria-hidden="true"
      style="background: radial-gradient(50% 40% at 50% 25%, color-mix(in oklab, var(--primary) 10%, transparent) 0%, transparent 72%);"
    />
    <div class="relative max-w-md text-center">
      <span class="inline-flex items-center rounded-full border border-border/80 bg-muted/70 px-3 py-1 font-mono text-xs text-muted-foreground">
        HTTP {{ error.statusCode }}
      </span>
      <p class="m-0 mt-4 text-7xl font-bold tracking-tight text-primary tabular-nums sm:text-8xl">
        {{ error.statusCode }}
      </p>
      <h1 class="mt-4 text-xl font-semibold tracking-tight sm:text-2xl">
        {{ is404 ? '页面不存在或已被移除' : '服务器出了点问题' }}
      </h1>
      <p class="mt-3 text-sm leading-relaxed text-muted-foreground">
        {{ is404 ? '你访问的地址没有对应的内容，或许它已被移动或删除。' : '请稍后重试，若问题持续存在请联系站长。' }}
      </p>
      <div class="mt-8 flex flex-wrap justify-center gap-3">
        <button
          type="button"
          class="cursor-pointer rounded-lg border border-border px-5 py-2.5 text-sm font-medium text-foreground transition-colors hover:bg-muted"
          @click="goBack"
        >返回上一页</button>
        <button
          type="button"
          class="cursor-pointer rounded-lg bg-primary px-5 py-2.5 text-sm font-medium text-primary-foreground shadow-xs transition-[opacity,transform] hover:opacity-90 active:scale-[0.98]"
          @click="goHome"
        >返回首页</button>
      </div>
    </div>
  </div>
</template>
