/**
 * 弹窗/抽屉键盘焦点圈定工具：集中处理 Tab / Shift+Tab 首尾循环，
 * 避免多个浮层组件各自复制粘贴选择器与边界判断。
 */
const FOCUSABLE_SELECTOR = [
  'a[href]',
  'button:not([disabled])',
  'input:not([disabled]):not([type="hidden"])',
  'select:not([disabled])',
  'textarea:not([disabled])',
  '[tabindex]:not([tabindex="-1"])',
].join(', ')

/** 返回容器内当前可参与 Tab 顺序的焦点元素列表。 */
export function getFocusableElements(container: HTMLElement): HTMLElement[] {
  return Array.from(container.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR))
    .filter(el => el.getAttribute('aria-hidden') !== 'true' && !el.hasAttribute('hidden'))
}

/**
 * 计算 Tab / Shift+Tab 触发时应当拦截跳转的目标下标；返回 null 表示放行浏览器默认顺序。
 */
export function resolveTrapTargetIndex(
  currentIndex: number,
  count: number,
  shiftKey: boolean,
): number | null {
  if (count <= 0) return null
  if (shiftKey && (currentIndex === -1 || currentIndex === 0)) {
    return count - 1
  }
  if (!shiftKey && (currentIndex === -1 || currentIndex === count - 1)) {
    return 0
  }
  return null
}

/**
 * 在弹窗/抽屉容器内拦截 Tab / Shift+Tab，把焦点圈定在首尾可聚焦元素之间。
 * 若容器无焦点元素或当前焦点落在容器外，按方向拉回首/尾元素。
 */
export function trapTabFocus(event: KeyboardEvent, container: HTMLElement | null): boolean {
  if (event.key !== 'Tab' || !container || typeof document === 'undefined') return false
  const focusables = getFocusableElements(container)
  if (focusables.length === 0) {
    event.preventDefault()
    return true
  }
  const active = document.activeElement
  const currentIndex = active ? focusables.indexOf(active as HTMLElement) : -1
  const targetIndex = resolveTrapTargetIndex(currentIndex, focusables.length, event.shiftKey)
  if (targetIndex === null) return false

  event.preventDefault()
  focusables[targetIndex]?.focus()
  return true
}
