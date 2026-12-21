// 共享 Feed 数据结构与构建工具（供 rss.xml / atom.xml / feed.json / 分类与标签 Feed 复用）
export interface PublicFeedArticle {
  slug: string
  title: string
  summary: string
  cover_url: string | null
  category_name: string | null
  category_slug: string | null
  tags: string[]
  author_name: string | null
  password_protected: boolean
  rendered_html?: string | null
  published_at: string | null
  updated_at: string
}

/** 绝对化站内/相对媒体 URL（Feed 要求绝对 URL）。 */
export function absoluteFeedUrl(url: string | null | undefined, siteUrl: string): string | null {
  if (!url) return null
  if (/^https?:\/\//.test(url)) return url
  if (!siteUrl) return null
  return `${siteUrl.replace(/\/+$/, '')}${url.startsWith('/') ? '' : '/'}${url}`
}

/** 安全包裹 XML CDATA，避免正文出现 `]]>` 截断标签。 */
export function wrapCdata(html: string): string {
  return `<![CDATA[${html.replace(/\]\]>/g, ']]]]><![CDATA[>')}]]>`
}

/** 生成 RSS 2.0 XML 文档（含 XSL 样式表、atom:link、category、enclosure 与可选全文）。 */
export function renderRssXml(params: {
  siteUrl: string
  selfPath: string
  title: string
  description: string
  articles: PublicFeedArticle[]
}): string {
  const { siteUrl, selfPath, title, description, articles } = params
  const selfUrl = `${siteUrl}${selfPath}`
  const items = articles
    .map((article) => {
      const link = `${siteUrl}/articles/${article.slug}`
      const pubDate = article.published_at ? new Date(article.published_at).toUTCString() : ''
      const cover = absoluteFeedUrl(article.cover_url, siteUrl)
      const categories = [
        ...(article.category_name ? [article.category_name] : []),
        ...article.tags,
      ]
        .map(name => `      <category>${escapeXml(name)}</category>`)
        .join('\n')
      return [
        '    <item>',
        `      <title>${escapeXml(article.title)}</title>`,
        `      <link>${escapeXml(link)}</link>`,
        `      <guid isPermaLink="true">${escapeXml(link)}</guid>`,
        pubDate ? `      <pubDate>${pubDate}</pubDate>` : '',
        article.author_name ? `      <author>${escapeXml(article.author_name)}</author>` : '',
        categories,
        article.summary ? `      <description>${escapeXml(article.summary)}</description>` : '',
        cover ? `      <enclosure url="${escapeXml(cover)}" length="0" type="image/jpeg" />` : '',
        article.rendered_html ? `      <content:encoded>${wrapCdata(article.rendered_html)}</content:encoded>` : '',
        '    </item>',
      ]
        .filter(Boolean)
        .join('\n')
    })
    .join('\n')

  return `<?xml version="1.0" encoding="UTF-8"?>
<?xml-stylesheet type="text/xsl" href="/rss.xsl"?>
<rss version="2.0" xmlns:atom="http://www.w3.org/2005/Atom" xmlns:content="http://purl.org/rss/1.0/modules/content/">
  <channel>
    <title>${escapeXml(title)}</title>
    <link>${escapeXml(siteUrl)}</link>
    <atom:link href="${escapeXml(selfUrl)}" rel="self" type="application/rss+xml" />
    <description>${escapeXml(description)}</description>
    <language>zh-CN</language>
${items}
  </channel>
</rss>
`
}
