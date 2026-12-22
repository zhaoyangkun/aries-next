<script setup lang="ts">
// 右下角浮动工具栏：主按钮 44px 圆形 + SVG 进度环显示滚动进度，
// 滚动超过 300px 浮现，点击平滑回顶；桌面悬停 / 移动端点击展开竖排子项
// （回到底部、目录、搜索）。样式复用 --card/--border token 与 .theme-toggle 圆形按钮模式。
const { show: showSearch } = useSearchPalette()
const { open: tocOpen, hasToc, show: showToc } = useTocDrawer()

const route = useRoute()

const scrolled = ref(false)
const progress = ref(0)
const canScrollDown = ref(false)
const isNarrow = ref(false)
const isCoarse = ref(false)
const expanded = ref(false)
const toolbarRef = ref<HTMLElement | null>(null)

// 进度环：r=20 的圆周，stroke-dashoffset 按滚动比例推进
const RADIUS = 20
const CIRCUMFERENCE = 2 * Math.PI * RADIUS
const dashOffset = computed(() => CIRCUMFERENCE * (1 - Math.min(1, progress.value)))

// 目录子项：仅文章页、正文存在标题且视口 xl 以下（桌面有侧栏目录）时展示
const showTocButton = computed(
  () => route.path.startsWith('/articles/') && hasToc.value && isNarrow.value,
)
const hasSubItems = computed(() => canScrollDown.value || showTocButton.value)

onMounted(() => {
  const narrowMedia = window.matchMedia('(max-width: 1279.98px)')
  const coarseMedia = window.matchMedia('(hover: none), (pointer: coarse)')
  const onMediaChange = () => {
    isNarrow.value = narrowMedia.matches
    isCoarse.value = coarseMedia.matches
  }
  onMediaChange()
  narrowMedia.addEventListener('change', onMediaChange)
  coarseMedia.addEventListener('change', onMediaChange)

  const onOutsidePointerDown = (event: PointerEvent) => {
    if (!expanded.value || !toolbarRef.value) return
    if (event.target instanceof Node && !toolbarRef.value.contains(event.target)) {
      expanded.value = false
    }
  }
  document.addEventListener('pointerdown', onOutsidePointerDown)

  const onScroll = () => {
    scrolled.value = window.scrollY > 300
    const max = document.documentElement.scrollHeight - window.innerHeight
    progress.value = max > 0 ? Math.min(1, window.scrollY / max) : 0
    canScrollDown.value = max - window.scrollY > 4
  }
  onScroll()
  window.addEventListener('scroll', onScroll, { passive: true })

  onBeforeUnmount(() => {
    window.removeEventListener('scroll', onScroll)
    narrowMedia.removeEventListener('change', onMediaChange)
    coarseMedia.removeEventListener('change', onMediaChange)
    document.removeEventListener('pointerdown', onOutsidePointerDown)
  })
})

function scrollToTop() {
  window.scrollTo({ top: 0, behavior: 'smooth' })
}

function scrollToBottom() {
  window.scrollTo({ top: document.documentElement.scrollHeight, behavior: 'smooth' })
}

// 桌面主按钮点击即回顶；触屏设备首次点击展开子项，再次点击回顶
function onMainClick() {
  if (isCoarse.value && !expanded.value && hasSubItems.value) {
    expanded.value = true
    return
  }
  expanded.value = false
  scrollToTop()
}

function onSubClick(action: () => void) {
  expanded.value = false
  action()
}

watch(tocOpen, (open) => {
  if (open) expanded.value = false
})
</script>

<template>
  <Transition name="toolbar">
    <div v-if="scrolled" ref="toolbarRef" class="app-toolbar" :class="{ 'is-expanded': expanded }">
      <!-- 竖排子项：桌面悬停（CSS）或移动端点击展开 -->
      <div class="toolbar-subs">
        <button
          type="button"
          class="toolbar-btn"
          aria-label="打开搜索"
          data-tooltip="搜索"
          @click="onSubClick(showSearch)"
        >
          <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="size-4" aria-hidden="true">
            <circle cx="11" cy="11" r="8" />
            <path d="m21 21-4.3-4.3" />
          </svg>
        </button>
        <button
          v-if="showTocButton"
          type="button"
          class="toolbar-btn"
          aria-label="打开文章目录"
          data-tooltip="目录"
          @click="onSubClick(showToc)"
        >
          <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="size-4" aria-hidden="true">
            <path d="M4 6h16" />
            <path d="M4 12h10" />
            <path d="M4 18h16" />
          </svg>
        </button>
        <button
          v-if="canScrollDown"
          type="button"
          class="toolbar-btn"
          aria-label="回到底部"
          data-tooltip="底部"
          @click="onSubClick(scrollToBottom)"
        >
          <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="size-4" aria-hidden="true">
            <path d="m6 9 6 6 6-6" />
          </svg>
        </button>
      </div>

      <!-- 主按钮：进度环 + 回顶箭头 -->
      <button
        type="button"
        class="toolbar-main"
        :aria-label="isCoarse && !expanded && hasSubItems ? '展开快捷操作' : '回到顶部'"
        :aria-expanded="isCoarse && hasSubItems ? expanded : undefined"
        @click="onMainClick"
      >
        <svg class="toolbar-ring" width="44" height="44" viewBox="0 0 44 44" aria-hidden="true">
          <circle cx="22" cy="22" :r="RADIUS" fill="none" stroke-width="2" class="toolbar-ring-track" />
          <circle
            cx="22"
            cy="22"
            :r="RADIUS"
            fill="none"
            stroke-width="2"
            stroke-linecap="round"
            class="toolbar-ring-progress"
            :stroke-dasharray="CIRCUMFERENCE"
            :stroke-dashoffset="dashOffset"
            transform="rotate(-90 22 22)"
          />
        </svg>
        <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="size-4" aria-hidden="true">
          <path d="m18 15-6-6-6 6" />
        </svg>
      </button>
    </div>
  </Transition>
</template>

<style scoped>
.app-toolbar {
  position: fixed;
  right: 1.5rem;
  bottom: calc(1.5rem + env(safe-area-inset-bottom, 0px));
  z-index: 40;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 0.5rem;
}

.toolbar-enter-active,
.toolbar-leave-active {
  transition:
    opacity 0.22s ease,
    transform 0.22s ease;
}

.toolbar-enter-from,
.toolbar-leave-to {
  opacity: 0;
  transform: translateY(10px) scale(0.95);
}

/* 子项竖排（DOM 正序 = 视觉上从上到下，搜索在最上），默认收起 */
.toolbar-subs {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 0.5rem;
  opacity: 0;
  pointer-events: none;
  transform: translateY(8px);
  transition:
    opacity 0.2s ease,
    transform 0.2s ease;
}

/* 桌面端纯 CSS 悬停展开，不经过 Vue 状态 */
@media (hover: hover) and (pointer: fine) {
  .app-toolbar:hover .toolbar-subs,
  .app-toolbar:focus-within .toolbar-subs {
    opacity: 1;
    pointer-events: auto;
    transform: translateY(0);
  }
}

/* 移动端点击展开 */
.app-toolbar.is-expanded .toolbar-subs {
  opacity: 1;
  pointer-events: auto;
  transform: translateY(0);
}

.toolbar-btn {
  position: relative;
  display: grid;
  width: 40px;
  height: 40px;
  cursor: pointer;
  place-items: center;
  color: var(--muted-foreground);
  background: color-mix(in oklab, var(--card) 90%, transparent);
  backdrop-filter: blur(10px);
  border: 1px solid var(--border);
  border-radius: 9999px;
  box-shadow: 0 4px 14px rgb(0 0 0 / 0.1);
  transition:
    color 0.2s ease,
    border-color 0.2s ease,
    transform 0.2s ease;
}

.toolbar-btn:hover {
  color: var(--primary);
  border-color: color-mix(in oklab, var(--primary) 55%, var(--border));
}

/* 桌面端左侧轻 Tooltip 提示 */
@media (hover: hover) and (pointer: fine) {
  .toolbar-btn::before {
    content: attr(data-tooltip);
    position: absolute;
    right: calc(100% + 0.5rem);
    padding: 0.2rem 0.5rem;
    font-size: 0.7rem;
    white-space: nowrap;
    color: var(--foreground);
    background: var(--popover);
    border: 1px solid var(--border);
    border-radius: 0.375rem;
    box-shadow: 0 4px 12px rgb(0 0 0 / 0.12);
    opacity: 0;
    pointer-events: none;
    transform: translateX(4px);
    transition:
      opacity 0.15s ease,
      transform 0.15s ease;
  }

  .toolbar-btn:hover::before,
  .toolbar-btn:focus-visible::before {
    opacity: 1;
    transform: translateX(0);
  }
}

.toolbar-main {
  position: relative;
  display: grid;
  width: 44px;
  height: 44px;
  cursor: pointer;
  place-items: center;
  color: var(--title);
  background: color-mix(in oklab, var(--card) 92%, transparent);
  backdrop-filter: blur(10px);
  border: 1px solid var(--border);
  border-radius: 9999px;
  box-shadow: 0 4px 16px rgb(0 0 0 / 0.12);
  transition: color 0.2s ease;
}

:global(.dark) .toolbar-btn,
:global(.dark) .toolbar-main {
  box-shadow:
    inset 0 1px 0 rgb(255 255 255 / 0.06),
    0 6px 20px rgb(0 0 0 / 0.4);
}

.toolbar-main:hover {
  color: var(--primary);
}

.toolbar-ring {
  position: absolute;
  inset: 0;
}

.toolbar-ring-track {
  stroke: var(--border);
}

.toolbar-ring-progress {
  stroke: var(--primary);
}

@media (prefers-reduced-motion: reduce) {
  .toolbar-enter-active,
  .toolbar-leave-active,
  .toolbar-subs,
  .toolbar-btn,
  .toolbar-btn::before {
    transition: none;
  }
}
</style>
