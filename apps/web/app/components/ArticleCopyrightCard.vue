<script setup lang="ts">
/** 文章版权声明与一键复制引用链接卡片。 */
const props = defineProps<{
  title: string
  authorName: string
  permalink: string
  publishedAt?: string | null
  updatedAt?: string | null
  licenseText: string
  licenseUrl?: string | null
}>()

const copyState = ref<'idle' | 'copied' | 'error'>('idle')
let resetTimer: ReturnType<typeof setTimeout> | null = null

async function copyPermalink() {
  if (!import.meta.client) return
  try {
    await navigator.clipboard.writeText(props.permalink)
    copyState.value = 'copied'
  }
  catch {
    copyState.value = 'error'
  }
  if (resetTimer) clearTimeout(resetTimer)
  resetTimer = setTimeout(() => {
    copyState.value = 'idle'
  }, 1800)
}

onBeforeUnmount(() => {
  if (resetTimer) clearTimeout(resetTimer)
})
</script>

<template>
  <aside class="article-copyright mt-12 rounded-xl border border-border/80 bg-muted/30 p-5 text-xs leading-relaxed text-muted-foreground" aria-label="文章版权声明">
    <div class="flex flex-wrap items-start justify-between gap-3">
      <div class="min-w-0 space-y-1">
        <p class="m-0 text-sm font-semibold text-title">{{ title }}</p>
        <p class="m-0 flex flex-wrap items-center gap-x-3 gap-y-1">
          <span>作者：<strong class="font-medium text-foreground">{{ authorName }}</strong></span>
          <span v-if="publishedAt" class="tabular-nums">发布：{{ formatDate(publishedAt) }}</span>
          <span v-if="updatedAt" class="tabular-nums">更新：{{ formatDate(updatedAt) }}</span>
        </p>
      </div>
      <button
        type="button"
        class="inline-flex shrink-0 items-center gap-1.5 rounded-lg border px-2.5 py-1.5 text-xs font-medium transition-colors"
        :class="
          copyState === 'copied'
            ? 'border-emerald-500/40 bg-emerald-500/10 text-emerald-700 dark:text-emerald-400'
            : copyState === 'error'
              ? 'border-destructive/40 bg-destructive/10 text-destructive'
              : 'border-border bg-background text-foreground hover:border-primary hover:text-primary'
        "
        @click="copyPermalink"
      >
        <svg v-if="copyState === 'copied'" xmlns="http://www.w3.org/2000/svg" width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <path d="M20 6 9 17l-5-5" />
        </svg>
        <svg v-else-if="copyState === 'error'" xmlns="http://www.w3.org/2000/svg" width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <circle cx="12" cy="12" r="10" />
          <path d="M12 8v4" />
          <path d="M12 16h.01" />
        </svg>
        <svg v-else xmlns="http://www.w3.org/2000/svg" width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <rect width="14" height="14" x="8" y="8" rx="2" ry="2" />
          <path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2" />
        </svg>
        <span>{{ copyState === 'copied' ? '已复制链接' : copyState === 'error' ? '复制失败' : '复制链接' }}</span>
      </button>
    </div>
    <p class="m-0 mt-3 break-all">
      原文链接：
      <a :href="permalink" class="text-foreground/85 underline-offset-4 hover:text-primary hover:underline">{{ permalink }}</a>
    </p>
    <p v-if="licenseText" class="m-0 mt-1.5">
      版权声明：本文采用
      <a
        v-if="licenseUrl"
        :href="licenseUrl"
        target="_blank"
        rel="noopener noreferrer"
        class="font-medium text-primary underline-offset-4 hover:underline"
      >{{ licenseText }}</a>
      <strong v-else class="font-medium text-foreground">{{ licenseText }}</strong>
      许可协议，转载请注明出处。
    </p>
  </aside>
</template>
