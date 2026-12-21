// /articles/{slug}.md：代理公开非加密文章的 YAML Frontmatter + Markdown 原文
export default defineEventHandler(async (event) => {
  const rawSlug = String(getRouterParam(event, 'slug') ?? '').trim()
  const slug = rawSlug.endsWith('.md') ? rawSlug.slice(0, -3) : rawSlug
  if (!slug) {
    throw createError({ statusCode: 404, statusMessage: 'Article not found' })
  }
  try {
    const md = await $fetch<string>(`/articles/${encodeURIComponent(slug)}/markdown`, {
      baseURL: publicApiBase(),
      responseType: 'text',
    })
    setResponseHeader(event, 'content-type', 'text/markdown; charset=utf-8')
    return md
  }
  catch (err: unknown) {
    const status = (err as { response?: { status?: number }, statusCode?: number }).response?.status
      ?? (err as { statusCode?: number }).statusCode
      ?? 500
    if (status === 403) {
      throw createError({ statusCode: 403, statusMessage: 'Article is password protected' })
    }
    if (status === 404) {
      throw createError({ statusCode: 404, statusMessage: 'Article not found' })
    }
    throw createError({ statusCode: 502, statusMessage: 'Upstream error' })
  }
})
