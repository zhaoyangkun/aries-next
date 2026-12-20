import type { LocationQuery } from 'vue-router'

/**
 * 规范化分页跳转锚点哈希：
 * - 空串 / 仅空白返回 `undefined`；
 * - 非空字符串自动补齐前导 `#`。
 */
export function normalizeAnchorHash(hash?: string | null): string | undefined {
  const trimmed = hash?.trim()
  if (!trimmed) return undefined
  return trimmed.startsWith('#') ? trimmed : `#${trimmed}`
}

/**
 * 构造分页链接的目标路由对象。
 * - 第 1 页移除 `page` 查询参数，保持 canonical 干净；
 * - 传入 `hash` 时显式携带目标锚点（如 `#comments`、`#article-list`），
 *   避免同路径切换分页时因清空既有 hash 触发 Nuxt 默认 `scrollBehavior` 滚回页面顶部。
 */
export function buildPaginationLink(
  path: string,
  currentQuery: LocationQuery,
  targetPage: number,
  hash?: string | null,
) {
  const normalizedHash = normalizeAnchorHash(hash)
  return {
    path,
    query: { ...currentQuery, page: targetPage > 1 ? targetPage : undefined },
    ...(normalizedHash ? { hash: normalizedHash } : {}),
  }
}
