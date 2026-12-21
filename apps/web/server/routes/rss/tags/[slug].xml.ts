// 标签级 RSS 2.0 订阅源
export default defineEventHandler(async (event) => {
  const slug = String(getRouterParam(event, 'slug') ?? '').trim()
  if (!slug) {
    throw createError({ statusCode: 404, statusMessage: 'Tag not found' })
  }
  const siteUrl = await resolveSiteUrl(getRequestURL(event).origin)
  const site = await fetchPublicSite()
  const articles = await $fetch<PublicFeedArticle[]>('/feed/articles', {
    baseURL: publicApiBase(),
    query: { tag: slug, limit: 30 },
  })
  setResponseHeader(event, 'content-type', 'application/rss+xml; charset=utf-8')
  return renderRssXml({
    siteUrl,
    selfPath: `/rss/tags/${encodeURIComponent(slug)}.xml`,
    title: `#${slug} - ${site?.site_name || 'Aries'}`,
    description: `标签「${slug}」下的最新文章`,
    articles,
  })
})
