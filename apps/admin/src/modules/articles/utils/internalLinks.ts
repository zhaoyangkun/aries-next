import type { ContentSuggestion } from '@/modules/content-maintenance/api'

/** 将唯一原句中的唯一锚文本替换为站内 Markdown 链接；歧义时返回 `null`。 */
export function applyInternalLink(markdown: string, suggestion: Pick<ContentSuggestion, 'source_excerpt' | 'suggested_anchor' | 'target_slug'>): string | null {
  const { source_excerpt: excerpt, suggested_anchor: anchor, target_slug: slug } = suggestion
  if (!excerpt || !anchor || !slug || !excerpt.includes(anchor)) return null
  const first = markdown.indexOf(excerpt)
  if (first < 0 || markdown.indexOf(excerpt, first + excerpt.length) >= 0) return null
  const anchorAt = excerpt.indexOf(anchor)
  if (excerpt.indexOf(anchor, anchorAt + anchor.length) >= 0) return null
  const replacement = `[${anchor}](/articles/${slug})`
  const nextExcerpt = `${excerpt.slice(0, anchorAt)}${replacement}${excerpt.slice(anchorAt + anchor.length)}`
  return `${markdown.slice(0, first)}${nextExcerpt}${markdown.slice(first + excerpt.length)}`
}
