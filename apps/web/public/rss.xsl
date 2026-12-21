<?xml version="1.0" encoding="utf-8"?>
<xsl:stylesheet version="3.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:atom="http://www.w3.org/2005/Atom">
  <xsl:output method="html" version="1.0" encoding="UTF-8" indent="yes"/>
  <xsl:template match="/">
    <html lang="zh-CN">
      <head>
        <title><xsl:value-of select="/rss/channel/title"/> — RSS 订阅源</title>
        <meta name="viewport" content="width=device-width, initial-scale=1"/>
        <style>
          body { font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", "Noto Sans SC", sans-serif; max-width: 760px; margin: 0 auto; padding: 2.5rem 1.25rem 4rem; line-height: 1.65; color: #1f2937; background: #f9fafb; }
          .banner { border: 1px solid #e5e7eb; background: #ffffff; border-radius: 12px; padding: 1.25rem 1.5rem; margin-bottom: 2rem; }
          .banner p { margin: 0.35rem 0 0; font-size: 0.9rem; color: #4b5563; }
          h1 { margin: 0 0 0.25rem; font-size: 1.75rem; color: #111827; }
          .desc { margin: 0; color: #6b7280; }
          .home-link { display: inline-block; margin-top: 0.75rem; font-size: 0.9rem; color: #2563eb; text-decoration: none; }
          .home-link:hover { text-decoration: underline; }
          .item { border-top: 1px solid #e5e7eb; padding: 1.25rem 0; }
          .item h2 { margin: 0; font-size: 1.15rem; }
          .item h2 a { color: #111827; text-decoration: none; }
          .item h2 a:hover { color: #2563eb; }
          .meta { font-size: 0.8rem; color: #6b7280; margin-top: 0.25rem; }
          .summary { margin: 0.5rem 0 0; font-size: 0.95rem; color: #374151; }
          @media (prefers-color-scheme: dark) {
            body { background: #0f172a; color: #e2e8f0; }
            .banner { background: #1e293b; border-color: #334155; }
            .banner p, .desc, .meta { color: #94a3b8; }
            h1, .item h2 a { color: #f8fafc; }
            .item { border-color: #334155; }
            .summary { color: #cbd5e1; }
            .home-link, .item h2 a:hover { color: #60a5fa; }
          }
        </style>
      </head>
      <body>
        <div class="banner">
          <strong>这是一个 RSS 订阅源</strong>
          <p>请复制当前页面地址，粘贴到 Feedly、Inoreader、NetNewsWire、Follow 等阅读器中即可持续订阅更新。</p>
        </div>
        <h1><xsl:value-of select="/rss/channel/title"/></h1>
        <p class="desc"><xsl:value-of select="/rss/channel/description"/></p>
        <a class="home-link" href="{/rss/channel/link}">访问站点首页 →</a>
        <div style="margin-top: 1.5rem;">
          <xsl:for-each select="/rss/channel/item">
            <article class="item">
              <h2><a href="{link}"><xsl:value-of select="title"/></a></h2>
              <div class="meta">
                <xsl:value-of select="pubDate"/>
                <xsl:if test="category"> · <xsl:value-of select="category"/></xsl:if>
              </div>
              <xsl:if test="description">
                <p class="summary"><xsl:value-of select="description"/></p>
              </xsl:if>
            </article>
          </xsl:for-each>
        </div>
      </body>
    </html>
  </xsl:template>
</xsl:stylesheet>
