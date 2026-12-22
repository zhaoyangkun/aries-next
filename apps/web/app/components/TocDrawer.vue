<script setup lang="ts">
// 移动端（< xl）目录 bottom-sheet：圆角上滑抽屉，章节点击平滑跳转后自动关闭。
// 目录数据与桌面侧栏 ArticleToc 共用 useArticleToc；正文标题锚点已被任一实例补齐。
import { trapTabFocus } from '~/utils/focusTrap'

const { open, hide } = useTocDrawer()
const { items, activeId } = useArticleToc()

const panelRef = ref<HTMLElement | null>(null)
const closeButtonRef = ref<HTMLButtonElement | null>(null)
let lastActiveElement: HTMLElement | null = null

function onKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape') {
    event.preventDefault()
    hide()
    return
  }
  trapTabFocus(event, panelRef.value)
}

// 抽屉打开期间锁定页面滚动、将焦点移入并圈定在内部，关闭后还原触发焦点
watch(open, async (value) => {
  if (!import.meta.client) return
  document.body.style.overflow = value ? 'hidden' : ''
  if (value) {
    lastActiveElement = document.activeElement instanceof HTMLElement ? document.activeElement : null
    window.addEventListener('keydown', onKeydown)
    await nextTick()
    closeButtonRef.value?.focus()
  }
  else {
    window.removeEventListener('keydown', onKeydown)
    lastActiveElement?.focus()
    lastActiveElement = null
  }
})

onBeforeUnmount(() => {
  if (!import.meta.client) return
  document.body.style.overflow = ''
  window.removeEventListener('keydown', onKeydown)
})

function jump(id: string) {
  document.getElementById(id)?.scrollIntoView({ behavior: 'smooth' })
  hide()
}
</script>

<template>
  <Teleport to="body">
    <Transition name="toc-sheet">
      <div v-if="open" class="toc-sheet-backdrop" @click="hide">
        <div
          ref="panelRef"
          class="toc-sheet-panel"
          role="dialog"
          aria-modal="true"
          aria-label="文章目录"
          @click.stop
        >
          <div class="toc-sheet-handle" aria-hidden="true" />
          <div class="toc-sheet-header">
            <p class="toc-sheet-title">目录</p>
            <button
              ref="closeButtonRef"
              type="button"
              class="toc-sheet-close"
              aria-label="关闭目录"
              @click="hide"
            >
              <svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M18 6 6 18" />
                <path d="m6 6 12 12" />
              </svg>
            </button>
          </div>
          <ul v-if="items.length > 0" class="toc-sheet-list">
            <li v-for="item in items" :key="item.id">
              <a
                :href="`#${item.id}`"
                class="toc-sheet-link"
                :class="[
                  item.level === 3 ? 'pl-8' : 'pl-4',
                  activeId === item.id ? 'is-active' : '',
                ]"
                @click.prevent="jump(item.id)"
              >{{ item.text }}</a>
            </li>
          </ul>
          <p v-else class="toc-sheet-empty">本文没有目录</p>
        </div>
      </div>
    </Transition>
  </Teleport>
</template>

<style scoped>
.toc-sheet-backdrop {
  position: fixed;
  inset: 0;
  z-index: 55;
  background: rgb(0 0 0 / 0.5);
}

.toc-sheet-panel {
  position: absolute;
  right: 0;
  bottom: 0;
  left: 0;
  max-height: 70vh;
  padding: 0.25rem 0 calc(1.5rem + env(safe-area-inset-bottom, 0px));
  overflow-y: auto;
  background: var(--card);
  border-top: 1px solid var(--border);
  border-radius: 1rem 1rem 0 0;
}

.toc-sheet-handle {
  width: 2.5rem;
  height: 0.25rem;
  margin: 0.5rem auto;
  background: var(--border);
  border-radius: 9999px;
}

.toc-sheet-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0 0.75rem 0 1rem;
}

.toc-sheet-title {
  margin: 0;
  font-size: 0.75rem;
  font-weight: 500;
  letter-spacing: 0.1em;
  color: var(--primary);
  text-transform: uppercase;
}

.toc-sheet-close {
  display: grid;
  width: 2rem;
  height: 2rem;
  place-items: center;
  color: var(--muted-foreground);
  background: transparent;
  border: 0;
  border-radius: 0.5rem;
  transition:
    background-color 0.15s ease,
    color 0.15s ease;
}

.toc-sheet-close:hover {
  color: var(--foreground);
  background: var(--muted);
}

.toc-sheet-list {
  margin: 0.5rem 0 0;
  padding: 0;
  list-style: none;
}

.toc-sheet-link {
  display: block;
  padding-top: 0.5rem;
  padding-bottom: 0.5rem;
  font-size: 0.875rem;
  color: var(--muted-foreground);
  text-decoration: none;
  border-left: 2px solid transparent;
  transition:
    color 0.2s ease,
    border-color 0.2s ease;
}

.toc-sheet-link.is-active {
  font-weight: 500;
  color: var(--title);
  border-left-color: var(--primary);
}

.toc-sheet-empty {
  margin: 0.5rem 0 0;
  padding: 0 1rem;
  font-size: 0.875rem;
  color: var(--muted-foreground);
}

.toc-sheet-enter-active,
.toc-sheet-leave-active {
  transition: opacity 0.25s ease;
}

.toc-sheet-enter-active .toc-sheet-panel,
.toc-sheet-leave-active .toc-sheet-panel {
  transition: transform 0.25s ease;
}

.toc-sheet-enter-from,
.toc-sheet-leave-to {
  opacity: 0;
}

.toc-sheet-enter-from .toc-sheet-panel,
.toc-sheet-leave-to .toc-sheet-panel {
  transform: translateY(100%);
}

@media (prefers-reduced-motion: reduce) {
  .toc-sheet-enter-active,
  .toc-sheet-leave-active,
  .toc-sheet-enter-active .toc-sheet-panel,
  .toc-sheet-leave-active .toc-sheet-panel {
    transition: none;
  }
}
</style>
