// robots.txt：放行公开页面，屏蔽 API、后台、草稿预览与站内搜索，声明 Sitemap 绝对地址
export default defineEventHandler(async (event) => {
  const siteUrl = await resolveSiteUrl(getRequestURL(event).origin)
  setResponseHeader(event, 'content-type', 'text/plain; charset=utf-8')
  setResponseHeader(event, 'cache-control', 'public, max-age=300, stale-while-revalidate=600')
  return `User-agent: *
Allow: /
Disallow: /api/
Disallow: /admin/
Disallow: /preview/
Disallow: /search

Sitemap: ${siteUrl}/sitemap.xml
`
})
