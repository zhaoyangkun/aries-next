/**
 * SEO 结构化数据（JSON-LD）安全序列化与面包屑构建工具。
 * 统一转义 `<`，避免动态标题或分类名意外闭合 `<script>` 标签引发 XSS。
 */

export interface BreadcrumbItem {
  name: string
  path: string
}

/** 去除站点根地址末尾斜杠，避免拼接出现双斜杠。 */
export function normalizeSiteOrigin(siteUrl: string): string {
  return siteUrl.trim().replace(/\/+$/, '')
}

/** 安全序列化 JSON-LD 字符串，防止 `<` 提前截断 `<script>` 标签。 */
export function serializeJsonLd(data: unknown): string {
  return JSON.stringify(data).replace(/</g, '\\u003c')
}

/** 生成 Schema.org `BreadcrumbList` 结构化数据；未配置站点绝对地址时返回 undefined。 */
export function buildBreadcrumbJsonLd(
  siteUrl: string,
  items: BreadcrumbItem[],
): Record<string, unknown> | undefined {
  const origin = normalizeSiteOrigin(siteUrl)
  if (!origin || items.length === 0) return undefined
  return {
    '@context': 'https://schema.org',
    '@type': 'BreadcrumbList',
    itemListElement: items.map((item, idx) => ({
      '@type': 'ListItem',
      position: idx + 1,
      name: item.name,
      item: `${origin}${item.path.startsWith('/') ? item.path : `/${item.path}`}`,
    })),
  }
}

/** 生成首页 `WebSite` + `SearchAction` 结构化数据；未配置站点绝对地址时返回 undefined。 */
export function buildWebSiteJsonLd(
  siteUrl: string,
  siteName: string,
  description?: string,
): Record<string, unknown> | undefined {
  const origin = normalizeSiteOrigin(siteUrl)
  if (!origin) return undefined
  return {
    '@context': 'https://schema.org',
    '@type': 'WebSite',
    name: siteName,
    url: `${origin}/`,
    ...(description ? { description } : {}),
    potentialAction: {
      '@type': 'SearchAction',
      target: {
        '@type': 'EntryPoint',
        urlTemplate: `${origin}/search?q={search_term_string}`,
      },
      'query-input': 'required name=search_term_string',
    },
  }
}
