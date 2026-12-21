// 分类级 RSS 2.0 订阅源
export default defineEventHandler(async (event) => {
  const slug = String(getRouterParam(event, 'slug') ?? '').trim()
  if (!slug) {
    throw createError({ statusCode: 404, statusMessage: 'Category not found' })
  }
  const siteUrl = await resolveSiteUrl(getRequestURL(event).origin)
  const site = await fetchPublicSite()
  const articles = await $fetch<PublicFeedArticle[]>('/feed/articles', {
    baseURL: publicApiBase(),
    query: { category: slug, limit: 30 },
  })
  const label = articles[0]?.category_name || slug
  setResponseHeader(event, 'content-type', 'application/rss+xml; charset=utf-8')
  return renderRssXml({
    siteUrl,
    selfPath: `/rss/categories/${encodeURIComponent(slug)}.xml`,
    title: `${label} - ${site?.site_name || 'Aries'}`,
    description: `分类「${label}」下的最新文章`,
    articles,
  })
})
