// Dynamic Open Graph PNG image route for published articles (`/og/<slug>.png`).
// Only exposes public article metadata (never drafts or locked article body content).
import type { PublicArticleDetail } from '@aries/api-client'

export default defineEventHandler(async (event) => {
  // Nitro/radix3 binds `/og/:slug.png` under `slug.png` (rather than `slug`), so fall back to pathname parsing.
  const pathname = getRequestURL(event).pathname
  const rawParam = getRouterParam(event, 'slug')
    ?? getRouterParam(event, 'slug.png')
    ?? (pathname.startsWith('/og/') ? pathname.slice('/og/'.length) : '')
  let decoded = ''
  try {
    decoded = decodeURIComponent(rawParam.replace(/\.png$/i, '')).trim()
  }
  catch {
    throw createError({ statusCode: 404, statusMessage: 'Article not found' })
  }
  const slug = decoded
  if (!slug || slug.includes('/') || slug.length > 200) {
    throw createError({ statusCode: 404, statusMessage: 'Article not found' })
  }

  let article: PublicArticleDetail
  try {
    article = await $fetch<PublicArticleDetail>(`/articles/${encodeURIComponent(slug)}`, {
      baseURL: publicApiBase(),
    })
  }
  catch {
    throw createError({ statusCode: 404, statusMessage: 'Article not found' })
  }

  const site = await fetchPublicSite()
  const config = useRuntimeConfig()
  const siteUrl = (site?.site_url || (config.public.siteUrl as string) || getRequestURL(event).origin).replace(/\/+$/, '')
  let host = ''
  try {
    host = new URL(siteUrl).host
  }
  catch {
    host = ''
  }

  const locked = Boolean(article.password_protected && !article.rendered_html)
  const dateText = article.published_at ? article.published_at.slice(0, 10) : ''
  const siteName = site?.site_name || 'Aries'
  const cacheKey = JSON.stringify([article.slug, article.updated_at || '', siteName, locked])

  const png = await renderOgImagePng(cacheKey, {
    title: article.title,
    summary: article.summary,
    siteName,
    category: article.category?.name ?? null,
    authorName: article.author?.display_name ?? siteName,
    dateText,
    host,
    locked,
  })

  setResponseHeader(event, 'content-type', 'image/png')
  setResponseHeader(event, 'cache-control', 'public, max-age=3600, s-maxage=86400')
  return png
})
