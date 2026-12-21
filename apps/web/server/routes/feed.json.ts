// JSON Feed 1.1 订阅源：最新 30 篇已发布文章
export default defineEventHandler(async (event) => {
  const siteUrl = await resolveSiteUrl(getRequestURL(event).origin)
  const site = await fetchPublicSite()
  const articles = await $fetch<PublicFeedArticle[]>('/feed/articles', {
    baseURL: publicApiBase(),
    query: { limit: 30 },
  })

  setResponseHeader(event, 'content-type', 'application/feed+json; charset=utf-8')
  return {
    version: 'https://jsonfeed.org/version/1.1',
    title: site?.site_name || 'Aries',
    description: site?.site_description || undefined,
    home_page_url: siteUrl,
    feed_url: `${siteUrl}/feed.json`,
    language: 'zh-CN',
    icon: absoluteFeedUrl(site?.favicon_url || site?.logo_url, siteUrl) || undefined,
    items: articles.map((article) => {
      const url = `${siteUrl}/articles/${article.slug}`
      const tags = [
        ...(article.category_name ? [article.category_name] : []),
        ...article.tags,
      ]
      return {
        id: url,
        url,
        title: article.title,
        summary: article.summary || undefined,
        content_html: article.rendered_html || undefined,
        image: absoluteFeedUrl(article.cover_url, siteUrl) || undefined,
        date_published: article.published_at || undefined,
        date_modified: article.updated_at,
        authors: article.author_name ? [{ name: article.author_name }] : undefined,
        tags: tags.length > 0 ? tags : undefined,
      }
    }),
  }
})
