<script setup lang="ts">
// 站点设置驱动导航名称、页脚 ICP 备案与全局 Title 模板
import type { PublicNavigationNode } from '~/composables/usePublicApi'

const [site, navigation] = await Promise.all([useSite(), useNavigation()])
const { toggleTheme } = useTheme(() => site.value.color_scheme)
const { open: searchPaletteOpen, show: showSearchPalette } = useSearchPalette()
// 首次打开才下载组件；之后保留实例以完成关闭过渡并保留搜索状态
const searchPaletteLoaded = ref(false)
watch(searchPaletteOpen, (open) => {
  if (open) searchPaletteLoaded.value = true
})

// 移动端全屏导航抽屉的开关（AppNavDrawer 自管焦点/滚动锁/路由关闭）
const navOpen = ref(false)

// Ctrl/⌘+K：全局唤起搜索弹层（SearchPalette 自身管理关闭与焦点）
onMounted(() => {
  const onGlobalKey = (event: KeyboardEvent) => {
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'k') {
      event.preventDefault()
      showSearchPalette()
    }
  }
  window.addEventListener('keydown', onGlobalKey)
  onBeforeUnmount(() => window.removeEventListener('keydown', onGlobalKey))
})

// 冻结 SSR 与首帧 Hydration 的参考时间戳，避免跨午夜/跨年或时区差异导致运行天数与版权年份不一致
const hydratedNowMs = useState<number>('layout-current-ms', () => Date.now())
// 站点运行天数：created_at 缺失/非法时为 0，模板据此隐藏
const runDays = computed(() => siteRunDays(site.value.created_at, new Date(hydratedNowMs.value)))
const currentYear = computed(() => getDisplayYear(new Date(hydratedNowMs.value)))

// 公安备案链接：官方要求跳转到 beian.gov.cn 的 registerSystemInfo 并携带 recordcode 数字编号；
// 文本中无数字编号时退化为备案首页
const policeCode = computed(() => site.value.police_text.match(/\d{6,}/)?.[0] ?? '')
const policeHref = computed(() =>
  policeCode.value
    ? `http://www.beian.gov.cn/portal/registerSystemInfo?recordcode=${policeCode.value}`
    : 'http://www.beian.gov.cn/',
)

// header 滚动后加毛玻璃与细边框；SSR 初始不带该 class，挂载后再读滚动位置，保证 Hydration 一致
const scrolled = ref(false)
onMounted(() => {
  const onScroll = () => {
    scrolled.value = window.scrollY > 8
  }
  onScroll()
  window.addEventListener('scroll', onScroll, { passive: true })
  onBeforeUnmount(() => window.removeEventListener('scroll', onScroll))
})

// 内置默认菜单收纳为 5 个一级入口，避免 1024–1280px 顶栏拥挤，同时露出本地阅读库 /library；
// 后台配置的导航项追加其后，href 相同的后台项覆盖对应默认项（含子项去重）。
const DEFAULT_NAV: PublicNavigationNode[] = [
  { label: '首页', target_type: 'url', target_id: null, url: '/', href: '/', open_in_new_tab: false, children: [] },
  { label: '专栏', target_type: 'url', target_id: null, url: '/series', href: '/series', open_in_new_tab: false, children: [] },
  {
    label: '探索',
    target_type: 'url',
    target_id: null,
    url: '',
    href: '',
    open_in_new_tab: false,
    children: [
      { label: '分类', target_type: 'url', target_id: null, url: '/categories', href: '/categories', open_in_new_tab: false, children: [] },
      { label: '标签', target_type: 'url', target_id: null, url: '/tags', href: '/tags', open_in_new_tab: false, children: [] },
      { label: '归档', target_type: 'url', target_id: null, url: '/archives', href: '/archives', open_in_new_tab: false, children: [] },
      { label: '阅读库', target_type: 'url', target_id: null, url: '/library', href: '/library', open_in_new_tab: false, children: [] },
    ],
  },
  {
    label: '动态',
    target_type: 'url',
    target_id: null,
    url: '',
    href: '',
    open_in_new_tab: false,
    children: [
      { label: '日志', target_type: 'url', target_id: null, url: '/journals', href: '/journals', open_in_new_tab: false, children: [] },
      { label: '图库', target_type: 'url', target_id: null, url: '/galleries', href: '/galleries', open_in_new_tab: false, children: [] },
    ],
  },
  { label: '友链', target_type: 'url', target_id: null, url: '/links', href: '/links', open_in_new_tab: false, children: [] },
]

function collectHrefs(nodes: PublicNavigationNode[], target: Set<string>) {
  for (const node of nodes) {
    if (node.href) target.add(node.href)
    if (node.children.length > 0) collectHrefs(node.children, target)
  }
}

const navItems = computed(() => {
  const configured = navigation.value
  if (configured.length === 0) return DEFAULT_NAV
  const configuredHrefs = new Set<string>()
  collectHrefs(configured, configuredHrefs)
  const defaults = DEFAULT_NAV
    .map((item) => {
      if (item.children.length === 0) {
        return item.href && configuredHrefs.has(item.href) ? null : item
      }
      const remainingChildren = item.children.filter((child) => !child.href || !configuredHrefs.has(child.href))
      if (remainingChildren.length === 0 && !item.href) return null
      return { ...item, children: remainingChildren }
    })
    .filter((item): item is PublicNavigationNode => item !== null)
  return [...defaults, ...configured]
})

// 页脚仅展示可点击的叶子链接，避免纯分组标题（无 href）在页脚变成不可点文本
const footerNavItems = computed(() => {
  const leaves: PublicNavigationNode[] = []
  for (const item of navItems.value) {
    if (item.href) leaves.push(item)
    for (const child of item.children) {
      if (child.href) leaves.push(child)
    }
  }
  return leaves
})

function scrollToTop() {
  window.scrollTo({ top: 0, behavior: 'smooth' })
}

useHead(
  computed(() => {
    const favicon = site.value.favicon_url || site.value.logo_url
    const meta = [
      { name: 'description', content: site.value.site_description || 'Aries blog' },
      ...(site.value.site_verification_token
        ? [{ name: 'google-site-verification', content: site.value.site_verification_token }]
        : []),
    ]
    const analytics = site.value.analytics
    // 仅允许受控白名单服务商与结构化 ID/URL，绝不执行任意自定义脚本片段
    const script = analytics?.id
      ? analytics.provider === 'ga4'
        ? [
            { key: 'analytics-ga-src', src: `https://www.googletagmanager.com/gtag/js?id=${encodeURIComponent(analytics.id)}`, async: true as const },
            {
              key: 'analytics-ga-init',
              innerHTML: `window.dataLayer=window.dataLayer||[];function gtag(){dataLayer.push(arguments);}gtag('js',new Date());gtag('config',${JSON.stringify(analytics.id)});`,
            },
          ]
        : analytics.provider === 'umami' && analytics.script_url
          ? [
              {
                key: 'analytics-umami',
                src: analytics.script_url,
                defer: true as const,
                'data-website-id': analytics.id,
              },
            ]
          : analytics.provider === 'plausible'
            ? [
                {
                  key: 'analytics-plausible',
                  src: analytics.script_url || 'https://plausible.io/js/script.js',
                  defer: true as const,
                  'data-domain': analytics.id,
                },
              ]
            : []
      : []
    return {
      // 对齐旧版规则：{副标题} - {站点名}
      titleTemplate: (title?: string) =>
        title ? `${title} - ${site.value.site_name}` : site.value.site_name,
      meta,
      script,
      // RSS / Atom / JSON Feed 自动发现：阅读器与爬虫经此找到订阅源
      link: [
        ...(favicon
          ? [{ key: 'site-favicon', rel: 'icon' as const, href: favicon }]
          : []),
        {
          rel: 'alternate',
          type: 'application/rss+xml',
          title: `${site.value.site_name} RSS`,
          href: '/rss.xml',
        },
        {
          rel: 'alternate',
          type: 'application/atom+xml',
          title: `${site.value.site_name} Atom`,
          href: '/atom.xml',
        },
        {
          rel: 'alternate',
          type: 'application/feed+json',
          title: `${site.value.site_name} JSON Feed`,
          href: '/feed.json',
        },
      ],
    }
  }),
)
</script>

<template>
  <div class="site-shell" :class="{ 'density-compact': site.list_density === 'compact' }">
    <ReadingProgress />
    <header class="site-header" :class="{ 'is-scrolled': scrolled }">
      <div class="site-header-inner">
        <NuxtLink class="site-name" to="/">
          <SiteLogo :url="site.logo_url" />
          <span>{{ site.site_name }}</span>
        </NuxtLink>
        <div class="flex min-w-0 items-center gap-1">
          <nav aria-label="主导航">
            <template v-for="(item, index) in navItems" :key="index">
              <!-- 桌面端：含子菜单的节点用 group hover/focus-within 纯 CSS 下拉，不引依赖；
                   lg 以下整条 nav 被 CSS 隐藏，导航走 AppNavDrawer 抽屉 -->
              <div v-if="item.children.length > 0" class="nav-group hidden lg:block">
                <AppNavLink v-if="item.href" :node="item" />
                <span
                  v-else
                  class="nav-trigger"
                  tabindex="0"
                  role="button"
                  aria-haspopup="true"
                >
                  {{ item.label }}
                  <svg xmlns="http://www.w3.org/2000/svg" width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                    <path d="m6 9 6 6 6-6" />
                  </svg>
                </span>
                <div class="nav-dropdown">
                  <AppNavLink
                    v-for="(child, childIndex) in item.children"
                    :key="childIndex"
                    :node="child"
                  />
                </div>
              </div>
              <AppNavLink v-else :node="item" />
            </template>
          </nav>
          <!-- 桌面端顶栏搜索框（移动端经抽屉里的搜索项进 SearchPalette） -->
          <AppSearchBox />
          <!-- 昼夜切换：内联 SVG 太阳/月亮，显隐由 html.dark 的 CSS 控制 -->
          <button
            type="button"
            class="theme-toggle"
            aria-label="切换亮色 / 暗色主题"
            @click="toggleTheme"
          >
            <svg
              class="icon-sun"
              xmlns="http://www.w3.org/2000/svg"
              width="18"
              height="18"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="2"
              stroke-linecap="round"
              stroke-linejoin="round"
              aria-hidden="true"
            >
              <circle cx="12" cy="12" r="4" />
              <path d="M12 2v2" />
              <path d="M12 20v2" />
              <path d="m4.93 4.93 1.41 1.41" />
              <path d="m17.66 17.66 1.41 1.41" />
              <path d="M2 12h2" />
              <path d="M20 12h2" />
              <path d="m6.34 17.66-1.41 1.41" />
              <path d="m19.07 4.93-1.41 1.41" />
            </svg>
            <svg
              class="icon-moon"
              xmlns="http://www.w3.org/2000/svg"
              width="18"
              height="18"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="2"
              stroke-linecap="round"
              stroke-linejoin="round"
              aria-hidden="true"
            >
              <path d="M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z" />
            </svg>
          </button>
          <!-- 汉堡按钮：仅 sm 以下显示（.nav-toggle 控制），打开全屏导航抽屉 -->
          <button
            id="site-nav-toggle"
            type="button"
            class="theme-toggle nav-toggle"
            aria-label="打开导航菜单"
            :aria-expanded="navOpen"
            aria-controls="site-nav-drawer"
            @click="navOpen = true"
          >
            <svg
              xmlns="http://www.w3.org/2000/svg"
              width="18"
              height="18"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="2"
              stroke-linecap="round"
              stroke-linejoin="round"
              aria-hidden="true"
            >
              <path d="M4 6h16" />
              <path d="M4 12h16" />
              <path d="M4 18h16" />
            </svg>
          </button>
        </div>
      </div>
    </header>
    <main class="site-main"><slot /></main>
    <!-- 右下角浮动工具栏 + 布布 AI 导航助手 + 左下角迷你音乐播放器 + 全局搜索弹层 + 移动端导航抽屉 -->
    <AppToolbar />
    <BubuAssistant />
    <MiniMusicPlayer />
    <LazySearchPalette v-if="searchPaletteLoaded" />
    <AppNavDrawer
      v-model:open="navOpen"
      :items="navItems"
      :site-name="site.site_name"
      :logo-url="site.logo_url"
    />
    <footer class="site-footer">
      <div class="site-footer-inner">
        <!-- 品牌区：站名 + 简介 + 运行天数胶囊 -->
        <div class="site-footer-brand">
          <NuxtLink class="site-footer-name" to="/">{{ site.site_name }}</NuxtLink>
          <p v-if="site.site_description" class="site-footer-desc">{{ site.site_description }}</p>
          <p v-if="runDays > 0" class="site-footer-days">
            <span class="site-footer-days-dot" aria-hidden="true" />
            已稳定运行 {{ runDays }} 天
          </p>
          <!-- 社交链接（后台「设置 → 社交链接」配置，顺序即展示顺序）；空数组不渲染 -->
          <div v-if="(site.social_links?.length ?? 0) > 0" class="site-footer-social">
            <a
              v-for="(link, index) in site.social_links"
              :key="index"
              :href="link.url"
              target="_blank"
              rel="noopener noreferrer"
              class="site-footer-social-btn"
              :aria-label="link.name"
            >
              <svg
                viewBox="0 0 24 24"
                fill="none"
                stroke="currentColor"
                stroke-width="2"
                stroke-linecap="round"
                stroke-linejoin="round"
                class="size-4"
                aria-hidden="true"
                v-html="socialIconMarkup(link.icon)"
              />
            </a>
          </div>
        </div>
        <!-- 链接区：页脚复用同一导航数据，只展示一级节点，避免页脚过重 -->
        <div class="site-footer-links">
          <nav v-if="footerNavItems.length > 0" class="site-footer-group" aria-label="页脚导航">
            <h2 class="site-footer-heading">导航</h2>
            <AppNavLink
              v-for="(item, index) in footerNavItems"
              :key="index"
              :node="item"
            />
            <NuxtLink to="/search">搜索</NuxtLink>
          </nav>
          <div class="site-footer-group">
            <h2 class="site-footer-heading">订阅</h2>
            <!-- RSS / Sitemap 是 Nitro Server Route，用普通 a 走完整文档加载 -->
            <a href="/rss.xml">RSS</a>
            <a href="/sitemap.xml">Sitemap</a>
          </div>
        </div>
      </div>
      <div class="site-footer-bottom">
        <div class="site-footer-copy">
          <span>© {{ currentYear }} {{ site.site_name }}</span>
          <a
            v-if="site.icp_text"
            href="https://beian.miit.gov.cn/"
            target="_blank"
            rel="noopener noreferrer nofollow"
          >{{ site.icp_text }}</a>
          <a
            v-if="site.police_text"
            :href="policeHref"
            target="_blank"
            rel="noopener noreferrer nofollow"
            class="site-footer-police"
          >
            <svg
              xmlns="http://www.w3.org/2000/svg"
              width="14"
              height="14"
              viewBox="0 0 24 24"
              aria-hidden="true"
            >
              <path
                fill="#005bac"
                d="M12 2 20 5v6c0 5-3.5 9.3-8 11-4.5-1.7-8-6-8-11V5Z"
              />
              <path
                fill="#fff"
                d="m12 7 1.06 3.04 3.22.07-2.57 1.95.94 3.08L12 13.3l-2.65 1.84.94-3.08-2.57-1.95 3.22-.07Z"
              />
            </svg>
            {{ site.police_text }}
          </a>
        </div>
        <button
          type="button"
          class="site-footer-top-btn"
          aria-label="返回顶部"
          @click="scrollToTop"
        >
          <svg
            xmlns="http://www.w3.org/2000/svg"
            width="15"
            height="15"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
            stroke-linejoin="round"
            aria-hidden="true"
          >
            <path d="m18 15-6-6-6 6" />
          </svg>
        </button>
      </div>
    </footer>
  </div>
</template>
