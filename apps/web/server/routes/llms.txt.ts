// /llms.txt：面向 AI 阅读器与 Agent 的站点索引文档（遵循 llmstxt.org 约定）
export default defineEventHandler(async (event) => {
  const siteUrl = await resolveSiteUrl(getRequestURL(event).origin)
  const site = await fetchPublicSite()
  const articles = await $fetch<PublicFeedArticle[]>('/feed/articles', {
    baseURL: publicApiBase(),
    query: { limit: 50 },
  })

  const siteName = site?.site_name || 'Aries'
  const lines: string[] = [
    `# ${siteName}`,
    '',
  ]
  if (site?.site_description) {
    lines.push(`> ${site.site_description}`, '')
  }
  lines.push(
    '## Feeds & Machine-Readable Endpoints',
    `- [RSS 2.0](${siteUrl}/rss.xml)`,
    `- [Atom 1.0](${siteUrl}/atom.xml)`,
    `- [JSON Feed 1.1](${siteUrl}/feed.json)`,
    `- [Full Index](${siteUrl}/llms-full.txt)`,
    `- [Sitemap](${siteUrl}/sitemap.xml)`,
    '',
    '## Articles',
  )
  for (const article of articles) {
    const mdHint = article.password_protected ? '' : ` ([Markdown](${siteUrl}/articles/${article.slug}.md))`
    const summary = article.summary ? `: ${article.summary.replace(/\s+/g, ' ').trim()}` : ''
    lines.push(`- [${article.title}](${siteUrl}/articles/${article.slug})${mdHint}${summary}`)
  }

  setResponseHeader(event, 'content-type', 'text/plain; charset=utf-8')
  return `${lines.join('\n')}\n`
})
