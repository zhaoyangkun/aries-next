// 文章封面兜底工具：为未设置封面或封面失效的文章提供统一的候选回退链。
export const DEFAULT_ARTICLE_COVER = '/images/default-cover.svg'

/**
 * 按优先级生成文章封面的候选 URL 列表：
 * 文章自身封面 -> 站点默认封面（后台设置）-> 内置静态默认封面（剔除空串并去重）。
 */
export function buildArticleCoverCandidates(
  articleCover?: string | null,
  siteDefaultCover?: string | null,
): string[] {
  const seen = new Set<string>()
  const candidates: string[] = []
  for (const raw of [articleCover, siteDefaultCover, DEFAULT_ARTICLE_COVER]) {
    const url = (raw ?? '').trim()
    if (!url || seen.has(url)) continue
    seen.add(url)
    candidates.push(url)
  }
  return candidates
}
