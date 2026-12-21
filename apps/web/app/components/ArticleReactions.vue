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

async function toggle(key: string) {
  if (busyKey.value) return
  busyKey.value = key
  try {
    const data = await postPublicApi<ReactionsSnapshot>(`/articles/${encodeURIComponent(props.slug)}/reactions`, {
      reaction: key,
    })
    counts.value = data.counts
    selected.value = data.selected
  }
  catch {
    // 限流或网络错误不打断阅读
  }
  finally {
    busyKey.value = null
  }
}
</script>

<template>
  <section class="mt-10 flex flex-wrap items-center justify-center gap-2.5" aria-label="文章表情回应">
    <button
      v-for="item in PRESETS"
      :key="item.key"
      type="button"
      class="inline-flex items-center gap-1.5 rounded-full border px-3.5 py-1.5 text-sm transition-all duration-150 hover:-translate-y-0.5 active:scale-95 motion-reduce:transform-none"
      :class="
        selected.includes(item.key)
          ? 'border-primary/60 bg-primary/10 font-medium text-primary'
          : 'border-border/80 bg-card text-muted-foreground hover:border-primary/40 hover:text-foreground'
      "
      :aria-pressed="selected.includes(item.key)"
      :disabled="busyKey !== null"
      @click="toggle(item.key)"
    >
      <span aria-hidden="true">{{ item.emoji }}</span>
      <span class="text-xs">{{ item.label }}</span>
      <span v-if="(counts[item.key] ?? 0) > 0" class="text-xs tabular-nums">{{ counts[item.key] }}</span>
    </button>
  </section>
</template>
