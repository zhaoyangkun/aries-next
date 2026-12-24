import { describe, expect, it } from 'vitest'
import {
  buildBreadcrumbJsonLd,
  buildWebSiteJsonLd,
  normalizeSiteOrigin,
  serializeJsonLd,
} from '../../app/utils/seo'

describe('seo helpers', () => {
  it('normalizes trailing slashes on site origin', () => {
    expect(normalizeSiteOrigin('https://blog.example.com///')).toBe('https://blog.example.com')
    expect(normalizeSiteOrigin('  https://blog.example.com/  ')).toBe('https://blog.example.com')
  })

  it('escapes angle brackets in JSON-LD to prevent script breakout', () => {
    const output = serializeJsonLd({ headline: '</script><script>alert(1)</script>' })
    expect(output).not.toContain('<')
    expect(output).toContain('\\u003c/script>')
  })

  it('builds BreadcrumbList only when origin is available', () => {
    expect(buildBreadcrumbJsonLd('', [{ name: '首页', path: '/' }])).toBeUndefined()
    const ld = buildBreadcrumbJsonLd('https://blog.example.com/', [
      { name: '首页', path: '/' },
      { name: '分类', path: 'categories/rust' },
    ])
    expect(ld).toEqual({
      '@context': 'https://schema.org',
      '@type': 'BreadcrumbList',
      itemListElement: [
        { '@type': 'ListItem', position: 1, name: '首页', item: 'https://blog.example.com/' },
        { '@type': 'ListItem', position: 2, name: '分类', item: 'https://blog.example.com/categories/rust' },
      ],
    })
  })

  it('builds WebSite JSON-LD with SearchAction', () => {
    expect(buildWebSiteJsonLd('', 'Aries')).toBeUndefined()
    const ld = buildWebSiteJsonLd('https://blog.example.com/', 'Aries', '技术博客')
    expect(ld?.['@type']).toBe('WebSite')
    expect(ld?.url).toBe('https://blog.example.com/')
    expect((ld?.potentialAction as { target: { urlTemplate: string } }).target.urlTemplate)
      .toBe('https://blog.example.com/search?q={search_term_string}')
  })
})
