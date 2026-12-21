// RSS 2.0 订阅源：最新 30 篇已发布文章，含 XSL 样式表、分类/标签、封面与可选全文
export default defineEventHandler(async (event) => {
  const siteUrl = await resolveSiteUrl(getRequestURL(event).origin)
  const site = await fetchPublicSite()
  const articles = await $fetch<PublicFeedArticle[]>('/feed/articles', {
    baseURL: publicApiBase(),
    query: { limit: 30 },
  })
  setResponseHeader(event, 'content-type', 'application/rss+xml; charset=utf-8')
  return renderRssXml({
    siteUrl,
    selfPath: '/rss.xml',
    title: site?.site_name || 'Aries',
    description: site?.site_description || '',
    articles,
  })
})
