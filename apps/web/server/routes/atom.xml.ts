// Atom 1.0 订阅源：最新 30 篇已发布文章
export default defineEventHandler(async (event) => {
  const siteUrl = await resolveSiteUrl(getRequestURL(event).origin)
  const site = await fetchPublicSite()
  const articles = await $fetch<PublicFeedArticle[]>('/feed/articles', {
    baseURL: publicApiBase(),
    query: { limit: 30 },
  })

  const channelTitle = site?.site_name || 'Aries'
  const updated = articles[0]?.updated_at || new Date().toISOString()
  const entries = articles
    .map((article) => {
      const link = `${siteUrl}/articles/${article.slug}`
      const published = article.published_at || article.updated_at
      const categories = [
        ...(article.category_name ? [article.category_name] : []),
        ...article.tags,
      ]
        .map(term => `    <category term="${escapeXml(term)}" />`)
        .join('\n')
      return [
        '  <entry>',
        `    <title>${escapeXml(article.title)}</title>`,
        `    <link href="${escapeXml(link)}" rel="alternate" type="text/html" />`,
        `    <id>${escapeXml(link)}</id>`,
        `    <published>${escapeXml(published)}</published>`,
        `    <updated>${escapeXml(article.updated_at)}</updated>`,
        article.author_name ? `    <author><name>${escapeXml(article.author_name)}</name></author>` : '',
        categories,
        article.summary ? `    <summary>${escapeXml(article.summary)}</summary>` : '',
        article.rendered_html ? `    <content type="html">${escapeXml(article.rendered_html)}</content>` : '',
        '  </entry>',
      ]
        .filter(Boolean)
        .join('\n')
    })
    .join('\n')

  setResponseHeader(event, 'content-type', 'application/atom+xml; charset=utf-8')
  return `<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom">
  <title>${escapeXml(channelTitle)}</title>
  <subtitle>${escapeXml(site?.site_description || '')}</subtitle>
  <link href="${escapeXml(siteUrl)}" rel="alternate" type="text/html" />
  <link href="${escapeXml(`${siteUrl}/atom.xml`)}" rel="self" type="application/atom+xml" />
  <id>${escapeXml(`${siteUrl}/`)}</id>
  <updated>${escapeXml(updated)}</updated>
${entries}
</feed>
`
})
