<script setup lang="ts">
// 首页「继续阅读」轻量提示条：仅在浏览器本地存在未读完记录且本会话未关闭时渲染。
// SSR 不输出任何 DOM，避免与 localStorage 状态产生 Hydration 差异。
const DISMISS_KEY = 'aries_continue_reading_dismissed'

const { library, loaded, load } = useReaderLibrary()
const dismissed = ref(false)

onMounted(() => {
  load()
  try {
    dismissed.value = sessionStorage.getItem(DISMISS_KEY) === '1'
  } catch {
    dismissed.value = false
  }
})

const latestUnfinished = computed(() => {
  if (!loaded.value || dismissed.value) return null
  return (
    library.value.reading.find(entry => entry.progress >= 5 && entry.progress < 98)
    ?? null
  )
})

function dismiss() {
  dismissed.value = true
  try {
    sessionStorage.setItem(DISMISS_KEY, '1')
  } catch {
    // 隐私模式禁用存储时仅维持内存态隐藏
  }
}
</script>

<template>
  <ClientOnly>
    <Transition name="resume-bar">
      <div
        v-if="latestUnfinished"
        class="mb-8 flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-border/80 bg-card/75 px-4 py-3 shadow-xs backdrop-blur-sm"
        role="region"
        aria-label="继续阅读"
      >
        <NuxtLink
          :to="`/articles/${latestUnfinished.slug}#article-content`"
          class="group flex min-w-0 flex-1 items-center gap-3 no-underline"
        >
          <span class="grid size-8 shrink-0 place-items-center rounded-xl bg-accent text-primary">
            <svg xmlns="http://www.w3.org/2000/svg" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <path d="M2 3h6a4 4 0 0 1 4 4v14a3 3 0 0 0-3-3H2z" />
              <path d="M22 3h-6a4 4 0 0 0-4 4v14a3 3 0 0 1 3-3h7z" />
            </svg>
          </span>
          <div class="min-w-0 flex-1">
            <div class="flex items-center gap-2 text-xs text-muted-foreground">
              <span>继续阅读</span>
              <span class="font-medium text-primary tabular-nums">{{ latestUnfinished.progress }}%</span>
            </div>
            <p class="m-0 truncate text-sm font-medium text-title transition-colors group-hover:text-primary">
              {{ latestUnfinished.title }}
            </p>
            <div class="mt-1.5 h-1 w-full max-w-xs overflow-hidden rounded-full bg-muted">
              <div
                class="h-full rounded-full bg-primary transition-[width] duration-300"
                :style="{ width: `${latestUnfinished.progress}%` }"
              />
            </div>
          </div>
        </NuxtLink>
        <div class="flex shrink-0 items-center gap-1.5">
          <NuxtLink
            to="/library"
            class="rounded-full border border-border/80 px-3 py-1 text-xs text-muted-foreground no-underline transition-colors hover:border-primary/40 hover:text-primary"
          >
            阅读库
          </NuxtLink>
          <button
            type="button"
            class="grid size-7 cursor-pointer place-items-center rounded-full text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
            aria-label="本次不再提示"
            @click="dismiss"
          >
            <svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <path d="M18 6 6 18" />
              <path d="m6 6 12 12" />
            </svg>
          </button>
        </div>
      </div>
    </Transition>
  </ClientOnly>
</template>

<style scoped>
.resume-bar-enter-active,
.resume-bar-leave-active {
  transition: opacity 0.2s ease, transform 0.2s ease;
}

.resume-bar-enter-from,
.resume-bar-leave-to {
  opacity: 0;
  transform: translateY(-6px);
}

@media (prefers-reduced-motion: reduce) {
  .resume-bar-enter-active,
  .resume-bar-leave-active {
    transition: none;
  }
}
</style>
