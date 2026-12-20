import type { PublicComment } from '~/composables/usePublicApi'

/** 评论表单支持的 Markdown 快捷排版动作。 */
export type MarkdownAction = 'bold' | 'italic' | 'code' | 'codeblock' | 'quote' | 'link'

/** 轻量内置常用 Emoji 列表（无外部图片/字体依赖）。 */
export const COMMENT_EMOJIS = [
  '👍', '❤️', '😄', '🎉', '🤔', '👀', '🔥', '✨',
  '🙏', '😂', '💡', '🚀', '👏', '😅', '🥳', '🤝',
  '💯', '🌟', '📝', '☕', '🫶', '😮', '🥲', '🫡',
] as const

/** 单条根评论默认展开的最大回复数，超出部分折叠并显示「展开其余 N 条」。 */
export const COLLAPSE_REPLY_THRESHOLD = 3

const LIKED_STORAGE_KEY = 'aries_liked_comments'
const PENDING_STORAGE_PREFIX = 'aries_pending_comments:'

/**
 * 解析评论锚点 hash（如 `#comment-42`）中的评论 ID；不匹配返回 null。
 */
export function parseCommentAnchorId(hash: string | null | undefined): number | null {
  if (!hash) return null
  const match = /^#comment-(\d+)$/.exec(hash.trim())
  if (!match) return null
  const id = Number(match[1])
  return Number.isSafeInteger(id) && id > 0 ? id : null
}

/**
 * 在 textarea 选区处插入或包裹 Markdown 语法，返回新文本及光标位置。
 */
export function insertMarkdownSnippet(
  text: string,
  selectionStart: number,
  selectionEnd: number,
  action: MarkdownAction,
): { text: string, selectionStart: number, selectionEnd: number } {
  const start = Math.max(0, Math.min(selectionStart, text.length))
  const end = Math.max(start, Math.min(selectionEnd, text.length))
  const before = text.slice(0, start)
  const selected = text.slice(start, end)
  const after = text.slice(end)

  if (action === 'bold') {
    const inner = selected || '加粗文字'
    const inserted = `**${inner}**`
    return {
      text: `${before}${inserted}${after}`,
      selectionStart: start + 2,
      selectionEnd: start + 2 + inner.length,
    }
  }
  if (action === 'italic') {
    const inner = selected || '斜体文字'
    const inserted = `*${inner}*`
    return {
      text: `${before}${inserted}${after}`,
      selectionStart: start + 1,
      selectionEnd: start + 1 + inner.length,
    }
  }
  if (action === 'code') {
    const inner = selected || 'code'
    const inserted = `\`${inner}\``
    return {
      text: `${before}${inserted}${after}`,
      selectionStart: start + 1,
      selectionEnd: start + 1 + inner.length,
    }
  }
  if (action === 'codeblock') {
    const inner = selected || 'code'
    const prefix = before.length > 0 && !before.endsWith('\n') ? '\n' : ''
    const suffix = after.length > 0 && !after.startsWith('\n') ? '\n' : ''
    const inserted = `${prefix}\`\`\`\n${inner}\n\`\`\`${suffix}`
    const cursorStart = start + prefix.length + 4
    return {
      text: `${before}${inserted}${after}`,
      selectionStart: cursorStart,
      selectionEnd: cursorStart + inner.length,
    }
  }
  if (action === 'quote') {
    const inner = selected || '引用内容'
    const quoted = inner
      .split('\n')
      .map(line => `> ${line}`)
      .join('\n')
    const prefix = before.length > 0 && !before.endsWith('\n') ? '\n' : ''
    const inserted = `${prefix}${quoted}`
    return {
      text: `${before}${inserted}${after}`,
      selectionStart: start + prefix.length + 2,
      selectionEnd: start + inserted.length,
    }
  }
  // link
  const label = selected || '链接文字'
  const urlPlaceholder = 'https://'
  const inserted = `[${label}](${urlPlaceholder})`
  const urlStart = start + label.length + 3
  return {
    text: `${before}${inserted}${after}`,
    selectionStart: urlStart,
    selectionEnd: urlStart + urlPlaceholder.length,
  }
}

/**
 * 收集评论树中所有已公开评论的 ID，用于自动剔除已通过审核的本会话预览评论。
 */
export function collectCommentIds(items: PublicComment[]): Set<number> {
  const ids = new Set<number>()
  for (const item of items) {
    ids.add(item.id)
    for (const child of item.children) {
      ids.add(child.id)
    }
  }
  return ids
}

/**
 * 过滤掉已经审核通过并出现在服务端列表中的本地预览评论。
 */
export function pruneApprovedPendingPreviews(
  previews: PublicComment[],
  approvedItems: PublicComment[],
): PublicComment[] {
  if (previews.length === 0) return previews
  const approvedIds = collectCommentIds(approvedItems)
  return previews.filter(item => !approvedIds.has(item.id))
}

/** 从 localStorage 读取当前浏览器已点赞的评论 ID 集合（SSR 安全）。 */
export function loadLikedCommentIds(): Set<number> {
  if (typeof window === 'undefined') return new Set()
  try {
    const raw = window.localStorage.getItem(LIKED_STORAGE_KEY)
    if (!raw) return new Set()
    const parsed = JSON.parse(raw)
    if (!Array.isArray(parsed)) return new Set()
    return new Set(parsed.filter((item): item is number => typeof item === 'number'))
  }
  catch {
    return new Set()
  }
}

/** 持久化当前浏览器已点赞的评论 ID 集合（隐私模式失败静默忽略）。 */
export function saveLikedCommentIds(ids: Set<number>): void {
  if (typeof window === 'undefined') return
  try {
    window.localStorage.setItem(LIKED_STORAGE_KEY, JSON.stringify([...ids]))
  }
  catch {
    // 隐私模式或存储受限时静默忽略
  }
}

function pendingStorageKey(targetType: string, targetSlug: string): string {
  return `${PENDING_STORAGE_PREFIX}${targetType}:${targetSlug}`
}

/** 从 sessionStorage 读取本会话提交的待审核预览评论列表。 */
export function loadPendingPreviews(targetType: string, targetSlug: string): PublicComment[] {
  if (typeof window === 'undefined') return []
  try {
    const raw = window.sessionStorage.getItem(pendingStorageKey(targetType, targetSlug))
    if (!raw) return []
    const parsed = JSON.parse(raw)
    return Array.isArray(parsed) ? (parsed as PublicComment[]) : []
  }
  catch {
    return []
  }
}

/** 持久化本会话待审核预览评论列表（最多保留最近 10 条）。 */
export function savePendingPreviews(
  targetType: string,
  targetSlug: string,
  items: PublicComment[],
): void {
  if (typeof window === 'undefined') return
  try {
    const key = pendingStorageKey(targetType, targetSlug)
    if (items.length === 0) {
      window.sessionStorage.removeItem(key)
      return
    }
    window.sessionStorage.setItem(key, JSON.stringify(items.slice(0, 10)))
  }
  catch {
    // 存储不可用时静默降级
  }
}
