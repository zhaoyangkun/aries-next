// /llms-full.txt：公开非密码文章的精简 Markdown 全文汇总（带总字符上限保护内存与爬虫带宽）
const MAX_TOTAL_CHARS = 250_000

export default defineEventHandler(async (event) => {
  const siteUrl = await resolveSiteUrl(getRequestURL(event).origin)
  const site = await fetchPublicSite()
  const articles = await $fetch<PublicFeedArticle[]>('/feed/articles', {
    baseURL: publicApiBase(),
    query: { limit: 30 },
  })

  const sections: string[] = [
    `# ${site?.site_name || 'Aries'}`,
    site?.site_description ? `\n> ${site.site_description}\n` : '',
  ]
  let totalChars = sections.join('\n').length

  for (const article of articles) {
    if (article.password_protected) continue
    try {
      const md = await $fetch<string>(`/articles/${encodeURIComponent(article.slug)}/markdown`, {
        baseURL: publicApiBase(),
        responseType: 'text',
      })
      const chunk = `\n---\n\nSource: ${siteUrl}/articles/${article.slug}\n\n${md.trim()}\n`
      if (totalChars + chunk.length > MAX_TOTAL_CHARS) break
      sections.push(chunk)
      totalChars += chunk.length
    }
    catch {
      // 单篇失败跳过，不影响其余公开文章汇总
    }
  }

  setResponseHeader(event, 'content-type', 'text/plain; charset=utf-8')
  return `${sections.join('\n')}\n`
})
