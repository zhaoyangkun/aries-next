<script setup lang="ts">
/** 文章轻量级表情回应组件（5 枚预设白名单，访客指纹去重）。 */
const props = defineProps<{
  slug: string
}>()

interface ReactionsSnapshot {
  counts: Record<string, number>
  selected: string[]
}

const PRESETS = [
  { key: 'like', emoji: '👍', label: '赞' },
  { key: 'love', emoji: '❤️', label: '喜欢' },
  { key: 'celebrate', emoji: '🎉', label: '喝彩' },
  { key: 'insightful', emoji: '💡', label: '有启发' },
  { key: 'rocket', emoji: '🚀', label: '实用' },
] as const

const counts = ref<Record<string, number>>({})
const selected = ref<string[]>([])
const busyKey = ref<string | null>(null)
const poppedKey = ref<string | null>(null)
const feedbackError = ref('')
let popTimer: ReturnType<typeof setTimeout> | null = null
let errorTimer: ReturnType<typeof setTimeout> | null = null

async function load() {
  if (!import.meta.client) return
  try {
    const data = await $fetch<ReactionsSnapshot>(`/api/public/articles/${encodeURIComponent(props.slug)}/reactions`)
    counts.value = data.counts
    selected.value = data.selected
  }
  catch {
    // 非核心交互，加载失败静默降级
  }
}

watch(() => props.slug, load, { immediate: true })

function triggerPop(key: string) {
  poppedKey.value = key
  if (popTimer) clearTimeout(popTimer)
  popTimer = setTimeout(() => {
    poppedKey.value = null
  }, 320)
}

function showError(message: string) {
  feedbackError.value = message
  if (errorTimer) clearTimeout(errorTimer)
  errorTimer = setTimeout(() => {
    feedbackError.value = ''
  }, 2400)
}

async function toggle(key: string) {
  if (busyKey.value) return
  busyKey.value = key
  feedbackError.value = ''
  const previous: ReactionsSnapshot = {
    counts: { ...counts.value },
    selected: [...selected.value],
  }
  const optimistic = computeOptimisticReaction(previous.counts, previous.selected, key)
  if (optimistic.selected.includes(key)) triggerPop(key)

  const result = await runOptimisticUpdate<ReactionsSnapshot>({
    previous,
    optimistic,
    apply: (snapshot) => {
      counts.value = snapshot.counts
      selected.value = snapshot.selected
    },
    commit: () => postPublicApi<ReactionsSnapshot>(`/articles/${encodeURIComponent(props.slug)}/reactions`, {
      reaction: key,
    }),
  })
  if (!result.ok) showError('操作未生效，请稍后重试')
  busyKey.value = null
}

onBeforeUnmount(() => {
  if (popTimer) clearTimeout(popTimer)
  if (errorTimer) clearTimeout(errorTimer)
})
</script>

<template>
  <section class="mt-10 flex flex-col items-center gap-2" aria-label="文章表情回应">
    <div class="flex flex-wrap items-center justify-center gap-2.5">
      <button
        v-for="item in PRESETS"
        :key="item.key"
        type="button"
        class="inline-flex items-center gap-1.5 rounded-full border px-3.5 py-1.5 text-sm transition-[border-color,background-color,color,transform] duration-150 hover:-translate-y-0.5 active:scale-95 motion-reduce:transform-none"
        :class="
          selected.includes(item.key)
            ? 'border-primary/60 bg-primary/10 font-medium text-primary'
            : 'border-border/80 bg-card text-muted-foreground hover:border-primary/40 hover:text-foreground'
        "
        :aria-pressed="selected.includes(item.key)"
        :disabled="busyKey !== null"
        @click="toggle(item.key)"
      >
        <span
          class="inline-block"
          :class="poppedKey === item.key ? 'micro-pop' : ''"
          aria-hidden="true"
        >{{ item.emoji }}</span>
        <span class="text-xs">{{ item.label }}</span>
        <span v-if="(counts[item.key] ?? 0) > 0" class="text-xs tabular-nums">{{ counts[item.key] }}</span>
      </button>
    </div>
    <p v-if="feedbackError" class="m-0 text-xs text-destructive" role="status">{{ feedbackError }}</p>
  </section>
</template>
