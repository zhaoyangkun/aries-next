// Serves raw YAML Frontmatter + Markdown for `/articles/{slug}.md` via middleware instead of
// `server/routes/articles/[slug].md.ts`, because Nitro/radix3 matches `:slug.md` against all
// `/articles/*` paths and would hijack normal article SSR requests with 404.
export default defineEventHandler(async (event) => {
  const pathname = getRequestURL(event).pathname
  if (!pathname.startsWith('/articles/') || !pathname.toLowerCase().endsWith('.md')) return

  const rawSegment = pathname.slice('/articles/'.length, -3)
  let slug = ''
  try {
    slug = decodeURIComponent(rawSegment).trim()
  }
  catch {
    throw createError({ statusCode: 404, statusMessage: 'Article not found' })
  }
  if (!slug || slug.includes('/') || slug.length > 200) {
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
