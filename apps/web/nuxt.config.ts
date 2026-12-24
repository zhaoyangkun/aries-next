import { cpSync, existsSync, mkdirSync, readdirSync } from 'node:fs'
import { resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import tailwindcss from '@tailwindcss/vite'

const webRoot = fileURLToPath(new URL('.', import.meta.url))

/** Copies resvg WASM and Noto Sans SC WOFF1 subsets into `.output/server/og-assets` without inflating JS chunks. */
function copyOgAssets(serverOutputDir: string) {
  const ogRoot = resolve(serverOutputDir, 'og-assets')
  const wasmSrc = resolve(webRoot, 'node_modules/@resvg/resvg-wasm/index_bg.wasm')
  const fontRoot = resolve(webRoot, 'node_modules/@fontsource/noto-sans-sc')
  const fontFilesSrc = resolve(fontRoot, 'files')

  if (existsSync(wasmSrc)) {
    mkdirSync(ogRoot, { recursive: true })
    cpSync(wasmSrc, resolve(ogRoot, 'index_bg.wasm'))
  }
  if (existsSync(fontRoot) && existsSync(fontFilesSrc)) {
    const targetFonts = resolve(ogRoot, 'fonts')
    const targetFiles = resolve(targetFonts, 'files')
    mkdirSync(targetFiles, { recursive: true })
    for (const cssName of ['400.css', '700.css']) {
      const cssSrc = resolve(fontRoot, cssName)
      if (existsSync(cssSrc)) cpSync(cssSrc, resolve(targetFonts, cssName))
    }
    for (const fileName of readdirSync(fontFilesSrc)) {
      if (fileName.endsWith('-400-normal.woff') || fileName.endsWith('-700-normal.woff')) {
        cpSync(resolve(fontFilesSrc, fileName), resolve(targetFiles, fileName))
      }
    }
  }
}

// 后端 Public API 地址：仅服务端（SSR 渲染与 sitemap/rss 等 Server Route）使用，
// 属于 Nuxt 私有 Runtime Config（不内联进客户端 Bundle），运行期由环境变量
// NUXT_INTERNAL_API_BASE 覆盖——镜像一次构建、任意域名部署；浏览器端请求固定走
// 同源 /api/public（生产由 Caddy 转发到后端，开发由下方 nitro devProxy 转发），
// 与域名无关。开发默认值指向本机后端。
const internalApiBase = process.env.NUXT_INTERNAL_API_BASE ?? 'http://localhost:8088/api/public'

const isDev = process.env.NODE_ENV === 'development' || process.argv.includes('dev')

export default defineNuxtConfig({
  compatibilityDate: '2026-08-01',
  devtools: { enabled: true },
  css: ['~/assets/css/main.css'],
  vite: {
    plugins: [tailwindcss()],
  },
  runtimeConfig: {
    // 私有段：绝不序列化到客户端，容器内用容器网络地址（compose 注入）
    internalApiBase,
    public: {
      // Canonical 绝对地址的兜底；优先使用站点设置里的 site_url
      siteUrl: process.env.NUXT_PUBLIC_SITE_URL ?? '',
    },
  },
  nitro: {
    // 开发环境把 /api 代理到后端：正文中的相对媒体 URL（/api/media/files/...）
    // 与密码文章的 HttpOnly Cookie 都需要同源访问（后端 CORS 只放行 Admin 来源）
    devProxy: {
      '/api': { target: `${new URL(internalApiBase).origin}/api`, changeOrigin: true },
    },
    // 动态 OG 图片（/og/[slug].png）资产在构建完成时按需复制到 .output/server/og-assets，
    // 避免 base64 内联进 JS chunk；运行期按标题字符只读取命中的 WOFF1 子集。
    hooks: {
      compiled(nitro) {
        copyOgAssets(nitro.options.output.serverDir)
      },
    },
  },
  routeRules: {
    '/**': {
      headers: {
        'X-Content-Type-Options': 'nosniff',
        'X-Frame-Options': 'DENY',
        'Referrer-Policy': 'strict-origin-when-cross-origin',
        'Permissions-Policy': 'camera=(), microphone=(), geolocation=(), payment=(), usb=()',
        'Cross-Origin-Opener-Policy': 'same-origin',
        // 使用兼容性无损的 4 条 CSP 指令：拦截框架嵌套、<base> 劫持、插件嵌入与跨站表单提交，
        // 不限制 Nuxt 内联 Hydration 脚本、第三方统计、Turnstile 或文章外链图片。
        'Content-Security-Policy': "frame-ancestors 'none'; base-uri 'self'; object-src 'none'; form-action 'self'",
      },
    },
    // 草稿预览链接含一次性秘密 Token：禁用 Referer 防止外链图片/链接泄露，并强制禁止索引与缓存。
    '/preview/**': {
      headers: {
        'Referrer-Policy': 'no-referrer',
        'X-Robots-Tag': 'noindex, nofollow',
        'Cache-Control': 'private, no-store',
      },
    },
    '/search': {
      headers: {
        'X-Robots-Tag': 'noindex, follow',
      },
    },
    // 匿名静态页 SWR（仅生产启用）：开发模式下 Nitro 会将 SWR 写入 .nuxt/cache/nitro/routes/，
    // 跨次启动残留旧模板 HTML 会引发 Hydration Mismatch 与字段缺失崩溃。
    // 文章详情（/articles/**）与搜索页（/search）始终排除缓存。
    ...(isDev
      ? {}
      : {
          '/': { swr: 60 },
          '/about': { swr: 300 },
          '/archives': { swr: 300 },
          '/categories': { swr: 300 },
          '/categories/**': { swr: 300 },
          '/tags': { swr: 300 },
          '/tags/**': { swr: 300 },
          '/journals': { swr: 300 },
          '/links': { swr: 300 },
          '/galleries': { swr: 300 },
          '/galleries/**': { swr: 300 },
          '/custom/**': { swr: 300 },
        }),
  },
  // 原生 View Transitions：整页截图交叉淡化 + 共享元素（文章封面）平滑变形；
  // true 表示 prefers-reduced-motion 用户自动跳过。
  experimental: {
    viewTransition: true,
  },
  app: {
    // 禁用 Vue <Transition> 页面过渡：默认并发模式会让离开页与进入页同时留在 DOM，
    // 与 experimental.viewTransition 叠加会触发 Unexpected duplicate view-transition-name；
    // 全站 async setup 页面搭配 Suspense 也不能使用 out-in，因此统一交由原生 View Transitions 负责。
    pageTransition: false,
    head: {
      htmlAttrs: { lang: 'zh-CN' },
      meta: [{ name: 'description', content: 'Aries blog' }],
    },
  },
})
