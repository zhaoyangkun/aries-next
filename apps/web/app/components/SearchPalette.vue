<script setup lang="ts">
// 全局搜索弹层（Ctrl/⌘+K 唤起，Esc 关闭）：输入复用 /search/suggest 建议接口，
// Enter 进 /search?q=，⌘/Ctrl+Enter 或点击「问 AI」直达对话式搜索。
import type { PublicSearchSuggestion } from '~/composables/usePublicApi'

const { open, hide } = useSearchPalette()

const keyword = ref('')
const suggestions = ref<PublicSearchSuggestion[]>([])
const activeIndex = ref(-1)
const inputRef = ref<HTMLInputElement | null>(null)

let timer: ReturnType<typeof setTimeout> | undefined
let seq = 0

async function fetchSuggestions() {
  const q = keyword.value.trim()
  if (!q) {
    suggestions.value = []
    activeIndex.value = -1
    return
  }
  const current = ++seq
  try {
    const data = (await $fetch('/search/suggest', {
      baseURL: '/api/public',
      query: { q },
    })) as PublicSearchSuggestion[]
    // 丢弃过期响应（防抖窗口内输入已变化）
    if (current !== seq) return
    suggestions.value = data
    activeIndex.value = -1
  } catch {
    suggestions.value = []
  }
}

function onInput() {
  clearTimeout(timer)
  timer = setTimeout(fetchSuggestions, 250)
}

function submit(ai = false) {
  const q = keyword.value.trim()
  hide()
  keyword.value = ''
  suggestions.value = []
  if (!q) return
  navigateTo({ path: '/search', query: ai ? { q, tab: 'ai' } : { q } })
}

function goTo(suggestion: PublicSearchSuggestion) {
  hide()
  keyword.value = ''
  suggestions.value = []
  navigateTo(`/articles/${suggestion.slug}`)
}

function onKeydown(event: KeyboardEvent) {
  if (event.key === 'ArrowDown' && suggestions.value.length > 0) {
    event.preventDefault()
    activeIndex.value = (activeIndex.value + 1) % suggestions.value.length
  } else if (event.key === 'ArrowUp' && suggestions.value.length > 0) {
    event.preventDefault()
    activeIndex.value =
      (activeIndex.value - 1 + suggestions.value.length) % suggestions.value.length
  } else if (event.key === 'Enter') {
    event.preventDefault()
    if (activeIndex.value >= 0) {
      const target = suggestions.value[activeIndex.value]
      if (target) goTo(target)
    } else {
      // ⌘/Ctrl+Enter 直接带着关键词进问 AI Tab
      submit(event.metaKey || event.ctrlKey)
    }
  } else if (event.key === 'Escape') {
    hide()
  }
}

// 打开时锁 body 滚动并自动聚焦输入框；懒加载首次挂载时 open 已为 true，因此立即执行一次
watch(open, async (value) => {
  if (!import.meta.client) return
  document.body.style.overflow = value ? 'hidden' : ''
  if (value) {
    await nextTick()
    inputRef.value?.focus()
  }
}, { immediate: true })

onBeforeUnmount(() => {
  if (!import.meta.client) return
  clearTimeout(timer)
  document.body.style.overflow = ''
})
</script>

<template>
  <Teleport to="body">
    <Transition name="palette">
      <div v-if="open" class="palette-backdrop" @click="hide">
        <div
          class="palette-panel"
          role="dialog"
          aria-modal="true"
          aria-label="站内搜索"
          @click.stop
        >
          <div class="palette-input-row">
            <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="palette-icon" aria-hidden="true">
              <circle cx="11" cy="11" r="8" />
              <path d="m21 21-4.3-4.3" />
            </svg>
            <input
              ref="inputRef"
              v-model="keyword"
              type="search"
              maxlength="100"
              placeholder="搜索文章或直接提问…"
              aria-label="站内搜索"
              autocomplete="off"
              class="palette-input"
              @input="onInput"
              @keydown="onKeydown"
            />
            <kbd class="palette-kbd" aria-hidden="true">Esc</kbd>
          </div>

          <div v-if="suggestions.length > 0" class="palette-list thin-scrollbar" role="listbox" aria-label="搜索建议">
            <button
              v-for="(suggestion, index) in suggestions"
              :key="suggestion.slug"
              type="button"
              class="palette-item"
              :class="{ 'is-active': index === activeIndex }"
              role="option"
              :aria-selected="index === activeIndex"
              @click="goTo(suggestion)"
              @mouseenter="activeIndex = index"
            >
              <span class="palette-item-icon" aria-hidden="true">
                <svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
                  <path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z" />
                  <path d="M14 2v4a2 2 0 0 0 2 2h4" />
                </svg>
              </span>
              <span class="min-w-0 flex-1 truncate">
                <HighlightText :text="suggestion.title" :keywords="[keyword.trim()]" />
              </span>
              <span class="palette-item-arrow" aria-hidden="true">↵</span>
            </button>
          </div>
          <div v-else-if="keyword.trim()" class="palette-empty">无匹配标题，按 Enter 搜索全文</div>

          <!-- 输入关键词时给出「问 AI」快捷入口 -->
          <div v-if="keyword.trim()" class="palette-quick-actions">
            <button type="button" class="palette-item" @click="submit(true)">
              <span class="palette-item-icon palette-item-icon-ai" aria-hidden="true">
                <svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
                  <path d="M9.937 15.5A2 2 0 0 0 8.5 14.063l-6.135-1.582a.5.5 0 0 1 0-.962L8.5 9.936A2 2 0 0 0 9.937 8.5l1.582-6.135a.5.5 0 0 1 .963 0L14.063 8.5A2 2 0 0 0 15.5 9.937l6.135 1.581a.5.5 0 0 1 0 .964L15.5 14.063a2 2 0 0 0-1.437 1.437l-1.582 6.135a.5.5 0 0 1-.963 0z" />
                </svg>
              </span>
              <span class="min-w-0 flex-1 truncate">问 AI：「{{ keyword.trim() }}」</span>
              <kbd class="palette-kbd" aria-hidden="true">⌘/Ctrl ↵</kbd>
            </button>
          </div>

          <div class="palette-hint">
            <span class="palette-hint-item"><kbd class="palette-kbd">↵</kbd> 搜索全文</span>
            <span class="palette-hint-item"><kbd class="palette-kbd">⌘/Ctrl ↵</kbd> 问 AI</span>
            <span class="palette-hint-item"><kbd class="palette-kbd">↑↓</kbd> 选择</span>
            <span class="palette-hint-item"><kbd class="palette-kbd">Esc</kbd> 关闭</span>
          </div>
        </div>
      </div>
    </Transition>
  </Teleport>
</template>

<style scoped>
.palette-backdrop {
  position: fixed;
  inset: 0;
  z-index: 60;
  display: flex;
  align-items: flex-start;
  justify-content: center;
  padding: 12vh 1rem 1rem;
  background: rgb(15 18 24 / 0.52);
  backdrop-filter: blur(6px);
}

.palette-panel {
  width: min(35rem, 100%);
  overflow: hidden;
  background: var(--card);
  border: 1px solid var(--border);
  border-radius: 0.875rem;
  box-shadow: 0 20px 50px rgb(0 0 0 / 0.24);
}

.palette-input-row {
  display: flex;
  align-items: center;
  gap: 0.625rem;
  padding: 0.875rem 1rem;
  border-bottom: 1px solid var(--border);
}

.palette-icon {
  width: 1rem;
  height: 1rem;
  flex-shrink: 0;
  color: var(--muted-foreground);
}

.palette-input {
  flex: 1;
  min-width: 0;
  font-size: 0.9375rem;
  color: var(--foreground);
  background: transparent;
  border: 0;
  outline: none;
}

.palette-input::placeholder {
  color: var(--muted-foreground);
}

.palette-kbd {
  display: inline-flex;
  align-items: center;
  padding: 0.125rem 0.375rem;
  font-family: inherit;
  font-size: 0.625rem;
  line-height: 1.2;
  color: var(--muted-foreground);
  background: var(--muted);
  border: 1px solid var(--border);
  border-radius: 0.3rem;
}

.palette-list {
  max-height: 20rem;
  padding: 0.375rem;
  overflow-y: auto;
}

.palette-quick-actions {
  padding: 0.375rem;
  border-top: 1px solid var(--border);
}

.palette-item {
  display: flex;
  align-items: center;
  gap: 0.625rem;
  width: 100%;
  padding: 0.5rem 0.625rem;
  font-size: 0.875rem;
  text-align: left;
  cursor: pointer;
  background: transparent;
  border: 0;
  border-radius: 0.5rem;
  color: var(--foreground);
  transition: background-color 0.15s ease;
}

.palette-item:hover,
.palette-item.is-active {
  background: var(--muted);
}

.palette-item-icon {
  display: grid;
  width: 1.75rem;
  height: 1.75rem;
  flex-shrink: 0;
  place-items: center;
  color: var(--muted-foreground);
  background: var(--muted);
  border: 1px solid var(--border);
  border-radius: 0.45rem;
}

.palette-item-icon-ai {
  color: var(--primary);
  background: var(--accent);
  border-color: color-mix(in oklab, var(--primary) 24%, transparent);
}

.palette-item-arrow {
  flex-shrink: 0;
  font-size: 0.75rem;
  color: var(--muted-foreground);
  opacity: 0;
  transition: opacity 0.15s ease;
}

.palette-item:hover .palette-item-arrow,
.palette-item.is-active .palette-item-arrow {
  opacity: 0.8;
}

.palette-empty {
  padding: 1.5rem 1rem;
  font-size: 0.875rem;
  text-align: center;
  color: var(--muted-foreground);
}

.palette-hint {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.75rem 1rem;
  padding: 0.55rem 1rem;
  font-size: 0.6875rem;
  color: var(--muted-foreground);
  background: color-mix(in oklab, var(--muted) 45%, transparent);
  border-top: 1px solid var(--border);
}

.palette-hint-item {
  display: inline-flex;
  align-items: center;
  gap: 0.3rem;
}

.palette-enter-active,
.palette-leave-active {
  transition: opacity 0.2s ease;
}

.palette-enter-active .palette-panel,
.palette-leave-active .palette-panel {
  transition: transform 0.2s cubic-bezier(0.16, 1, 0.3, 1);
}

.palette-enter-from,
.palette-leave-to {
  opacity: 0;
}

.palette-enter-from .palette-panel,
.palette-leave-to .palette-panel {
  transform: translateY(-10px) scale(0.97);
}

@media (prefers-reduced-motion: reduce) {
  .palette-enter-active,
  .palette-leave-active,
  .palette-enter-active .palette-panel,
  .palette-leave-active .palette-panel {
    transition: none;
  }
}
</style>

<style>
.dark .palette-panel {
  box-shadow:
    inset 0 1px 0 rgb(255 255 255 / 0.07),
    0 24px 60px rgb(0 0 0 / 0.55);
}
</style>
