<script setup lang="ts">
// 文章阅读偏好浮层：字号、字体与行宽调节，点击外部或 Esc 自动关闭。
const { prefs, load, update, reset } = useReadingPrefs()
const open = ref(false)
const rootRef = ref<HTMLElement | null>(null)

onMounted(() => {
  load()
  const onPointerDown = (event: PointerEvent) => {
    if (!open.value || !rootRef.value) return
    if (event.target instanceof Node && !rootRef.value.contains(event.target)) {
      open.value = false
    }
  }
  const onKeydown = (event: KeyboardEvent) => {
    if (event.key === 'Escape' && open.value) open.value = false
  }
  document.addEventListener('pointerdown', onPointerDown)
  window.addEventListener('keydown', onKeydown)
  onBeforeUnmount(() => {
    document.removeEventListener('pointerdown', onPointerDown)
    window.removeEventListener('keydown', onKeydown)
  })
})
</script>

<template>
  <div ref="rootRef" class="relative inline-block">
    <button
      type="button"
      class="inline-flex min-h-9 cursor-pointer items-center gap-1.5 rounded-full border px-3 text-sm text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
      :class="open ? 'border-primary/40 text-primary' : ''"
      :aria-expanded="open"
      aria-label="阅读偏好"
      @click="open = !open"
    >
      <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" class="size-4" aria-hidden="true">
        <path d="M4 7V4h16v3" />
        <path d="M9 20h6" />
        <path d="M12 4v16" />
      </svg>
      阅读
    </button>

    <Transition name="prefs-pop">
      <div
        v-if="open"
        class="prefs-popover"
        role="dialog"
        aria-label="阅读偏好设置"
      >
        <div class="space-y-1.5">
          <p class="m-0 text-[11px] font-medium text-muted-foreground">字号</p>
          <div class="grid grid-cols-3 gap-1">
            <button
              v-for="item in ([{ value: 'sm', label: '小' }, { value: 'md', label: '中' }, { value: 'lg', label: '大' }] as const)"
              :key="item.value"
              type="button"
              class="prefs-option"
              :class="{ 'is-active': prefs.fontSize === item.value }"
              @click="update({ fontSize: item.value })"
            >
              {{ item.label }}
            </button>
          </div>
        </div>
        <div class="space-y-1.5">
          <p class="m-0 text-[11px] font-medium text-muted-foreground">字体</p>
          <div class="grid grid-cols-2 gap-1">
            <button
              v-for="item in ([{ value: 'sans', label: '无衬线' }, { value: 'serif', label: '衬线' }] as const)"
              :key="item.value"
              type="button"
              class="prefs-option"
              :class="{ 'is-active': prefs.fontFamily === item.value }"
              @click="update({ fontFamily: item.value })"
            >
              {{ item.label }}
            </button>
          </div>
        </div>
        <div class="space-y-1.5">
          <p class="m-0 text-[11px] font-medium text-muted-foreground">行宽</p>
          <div class="grid grid-cols-2 gap-1">
            <button
              v-for="item in ([{ value: 'normal', label: '标准' }, { value: 'wide', label: '宽松' }] as const)"
              :key="item.value"
              type="button"
              class="prefs-option"
              :class="{ 'is-active': prefs.width === item.value }"
              @click="update({ width: item.value })"
            >
              {{ item.label }}
            </button>
          </div>
        </div>
        <button
          type="button"
          class="w-full cursor-pointer rounded-lg border border-border/80 py-1 text-[11px] text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
          @click="reset"
        >
          恢复默认
        </button>
      </div>
    </Transition>
  </div>
</template>

<style scoped>
.prefs-popover {
  position: absolute;
  left: 0;
  top: calc(100% + 0.5rem);
  z-index: 30;
  display: flex;
  flex-direction: column;
  gap: 0.75rem;
  width: 210px;
  padding: 0.85rem;
  background: color-mix(in oklab, var(--popover) 96%, transparent);
  backdrop-filter: blur(12px);
  border: 1px solid var(--border);
  border-radius: 0.9rem;
  box-shadow: 0 12px 32px rgb(0 0 0 / 0.14);
}

.prefs-option {
  cursor: pointer;
  padding: 0.3rem 0.5rem;
  font-size: 0.75rem;
  color: var(--muted-foreground);
  background: var(--muted);
  border: 1px solid transparent;
  border-radius: 0.5rem;
  transition: color 0.15s ease, border-color 0.15s ease, background-color 0.15s ease;
}

.prefs-option.is-active {
  font-weight: 600;
  color: var(--primary);
  background: var(--accent);
  border-color: color-mix(in oklab, var(--primary) 35%, transparent);
}

.prefs-pop-enter-active,
.prefs-pop-leave-active {
  transition: opacity 0.16s ease, transform 0.16s ease;
}

.prefs-pop-enter-from,
.prefs-pop-leave-to {
  opacity: 0;
  transform: translateY(-4px) scale(0.98);
}

@media (prefers-reduced-motion: reduce) {
  .prefs-pop-enter-active,
  .prefs-pop-leave-active {
    transition: none;
  }
}
</style>

<style>
.dark .prefs-popover {
  box-shadow:
    inset 0 1px 0 rgb(255 255 255 / 0.06),
    0 12px 32px rgb(0 0 0 / 0.5);
}
</style>
