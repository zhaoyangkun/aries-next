<script setup lang="ts">
// 正文容器：SSR 输出后端已消毒的 HTML，客户端挂载后对代码块做增强：
// Shiki 亮/暗双主题语法高亮（CSS 变量即时切换，主题对取自站点外观设置 code_theme）+
// 窗口栏（圆点/标题/语言名）+ 纯 CSS 行号 + 行高亮 / diff 标记 + 一键复制（复制不含指令注释的原始源码）。
// 高亮放客户端的原因：ammonia 消毒会剥离内联样式，服务端内联颜色无法存活到浏览器。
// 数学公式（KaTeX）与 Mermaid 图表同样只在客户端渲染。
import type { LightboxImage } from '~/components/AppImageLightbox.vue'
import type { PublicSite } from '~/composables/usePublicApi'
import { highlightCodeBlock } from '~/utils/shiki'
import type { CodeThemePair } from '~/utils/codeTheme'
import { resolveCodeThemes } from '~/utils/codeTheme'

// 多根节点（正文 div + 灯箱），调用方传入的 class（如 comment-content）需手动落到正文 div 上
defineOptions({ inheritAttrs: false })

// html 可空：加密文章未解锁时后端不返回正文
const props = defineProps<{ html: string | null }>()
const root = ref<HTMLElement | null>(null)

// 同步读取 useSite 缓存的公开站点状态（布局已预取），避免本组件变成 async setup 影响 Suspense
const siteState = useState<PublicSite | null>('public-site')
const codeThemes = computed(() => resolveCodeThemes(siteState.value?.code_theme))
// 开启「代码块始终深色」时通过根节点 class 让 CSS 固定消费暗色变量，无需重新执行 Shiki 渲染
const codeThemeAlwaysDark = computed(() => Boolean(siteState.value?.code_theme_always_dark))

// 正文图片灯箱：通过事件委托即时响应点击，避免被 Shiki / Mermaid / KaTeX 异步渲染阻塞
const zoomImages = ref<LightboxImage[]>([])
const lightboxOpen = ref(false)
const lightboxIndex = ref(0)

type Mermaid = (typeof import('mermaid'))['default']

const COPY_ICON_SVG =
  '<svg xmlns="http://www.w3.org/2000/svg" width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect width="14" height="14" x="8" y="8" rx="2" ry="2"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/></svg>'
const CHECK_ICON_SVG =
  '<svg xmlns="http://www.w3.org/2000/svg" width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M20 6 9 17l-5-5"/></svg>'

function setCopyButtonState(button: HTMLButtonElement, state: 'idle' | 'copied' | 'error') {
  button.classList.toggle('is-copied', state === 'copied')
  button.classList.toggle('is-error', state === 'error')
  if (state === 'copied') {
    button.innerHTML = `${CHECK_ICON_SVG}<span>已复制</span>`
  }
  else if (state === 'error') {
    button.textContent = '复制失败'
  }
  else {
    button.innerHTML = `${COPY_ICON_SVG}<span>复制</span>`
  }
}

// 复制使用剥离 `[!code ...]` 指令注释后的干净源码；行号由纯 CSS counter 渲染，不会混入剪贴板
async function copyCode(rawText: string, button: HTMLButtonElement) {
  try {
    await navigator.clipboard.writeText(rawText)
    setCopyButtonState(button, 'copied')
  }
  catch {
    setCopyButtonState(button, 'error')
  }
  setTimeout(() => {
    setCopyButtonState(button, 'idle')
  }, 1500)
}

interface CodeBlockSource {
  rawText: string
  rawLang: string
  meta: string
}

// 以代码窗口 DOM 节点为键保存原始源码（保留 `[!code]` 指令），供切换高亮主题时重渲染；
// 在 enhance / 主题切换时清理已脱离文档的节点，避免跨路由保留旧 DOM。
const enhancedBlocks = new Map<HTMLElement, CodeBlockSource>()
let themeRenderSeq = 0

const SHIKI_WINDOW_VARS = ['--shiki-light', '--shiki-dark', '--shiki-light-bg', '--shiki-dark-bg'] as const

// 把 Shiki 生成的主题变量透传到外层 .code-window，供窗口背景/顶栏/边框与代码区配色协调
function syncWindowThemeVars(wrap: HTMLElement, pre: HTMLElement, themed: boolean) {
  for (const name of SHIKI_WINDOW_VARS) {
    const value = themed ? pre.style.getPropertyValue(name) : ''
    if (value) wrap.style.setProperty(name, value)
    else wrap.style.removeProperty(name)
  }
  wrap.toggleAttribute('data-shiki-themed', themed)
}

async function renderShikiPre(
  source: CodeBlockSource,
  pair: CodeThemePair,
): Promise<{ pre: HTMLElement | null, cleanCode: string, displayLabel: string }> {
  const { rawText, rawLang, meta } = source
  try {
    const result = await highlightCodeBlock(rawText, rawLang, meta, pair)
    const holder = document.createElement('div')
    holder.innerHTML = result.html
    const nextPre = holder.querySelector('pre')
    if (nextPre instanceof HTMLElement) {
      nextPre.setAttribute('data-code-enhanced', '')
      const displayLabel = result.title
        ? (result.language ? `${result.title} · ${result.language}` : result.title)
        : result.language
      return { pre: nextPre, cleanCode: result.cleanCode, displayLabel }
    }
  }
  catch {
    // 高亮失败时返回 null，由调用方保留原始 pre 并继续包窗口栏与复制按钮
  }
  return { pre: null, cleanCode: rawText, displayLabel: rawLang }
}

async function enhancePre(pre: HTMLElement) {
  pre.setAttribute('data-code-enhanced', '')
  const code = pre.querySelector('code')
  const source: CodeBlockSource = {
    rawText: code?.textContent ?? '',
    rawLang: code?.className.match(/language-([\w+-]+)/)?.[1] ?? '',
    meta: code?.getAttribute('data-meta') ?? '',
  }

  let pairAtStart = codeThemes.value
  let rendered = await renderShikiPre(source, pairAtStart)
  // 首次高亮异步加载期间主题已变化时，用最新主题再渲染一次，避免新旧主题混排
  const currentPair = codeThemes.value
  if (pairAtStart.light !== currentPair.light || pairAtStart.dark !== currentPair.dark) {
    pairAtStart = currentPair
    rendered = await renderShikiPre(source, pairAtStart)
  }

  const renderedPre = rendered.pre ?? pre
  const copyText = rendered.cleanCode
  const displayLabel = rendered.displayLabel

  const wrap = document.createElement('div')
  wrap.className = 'code-window'
  const header = document.createElement('div')
  header.className = 'code-window-header'
  const dots = document.createElement('div')
  dots.className = 'code-window-dots'
  for (const color of ['#ff5f57', '#febc2e', '#28c840']) {
    const dot = document.createElement('span')
    dot.className = 'code-window-dot'
    dot.style.backgroundColor = color
    dots.append(dot)
  }
  header.append(dots)
  if (displayLabel) {
    const lang = document.createElement('span')
    lang.className = 'code-window-lang'
    lang.textContent = displayLabel
    header.append(lang)
  }
  const button = document.createElement('button')
  button.type = 'button'
  button.className = 'code-copy'
  button.setAttribute('aria-label', '复制代码')
  setCopyButtonState(button, 'idle')
  button.addEventListener('click', () => copyCode(copyText, button))
  header.append(button)

  // 路由切换可能在高亮异步完成前卸载原 DOM 节点，挂载前确认仍在文档中
  if (!pre.isConnected) return
  syncWindowThemeVars(wrap, renderedPre, rendered.pre !== null)
  pre.parentNode?.insertBefore(wrap, pre)
  wrap.append(header, renderedPre)
  if (renderedPre !== pre) pre.remove()
  enhancedBlocks.set(wrap, source)
}

// 站点 code_theme 改变时仅替换代码区 <pre>，保留窗口栏、复制按钮事件与原始行高亮/diff 结构
async function rehighlightCodeBlocks(pair: CodeThemePair) {
  const seq = ++themeRenderSeq
  for (const wrap of enhancedBlocks.keys()) {
    if (!wrap.isConnected) enhancedBlocks.delete(wrap)
  }
  await Promise.all(Array.from(enhancedBlocks.entries()).map(async ([wrap, source]) => {
    if (!wrap.isConnected) return
    const rendered = await renderShikiPre(source, pair)
    if (seq !== themeRenderSeq || !wrap.isConnected || !rendered.pre) return
    const oldPre = wrap.querySelector('pre')
    if (!oldPre) return
    wrap.replaceChild(rendered.pre, oldPre)
    syncWindowThemeVars(wrap, rendered.pre, true)
  }))
}

// ---------- 数学公式（KaTeX） ----------

async function renderMath() {
  if (!root.value) return
  // comrak math_dollars 产物：span 内容是剥离 $ 定界符后的原始 TeX
  const spans = Array.from(
    root.value.querySelectorAll<HTMLElement>('[data-math-style]:not([data-math-rendered])'),
  )
  // comrak math_code 产物：```math 代码块，按展示公式渲染并整体替换掉代码块
  const mathCodes = Array.from(
    root.value.querySelectorAll<HTMLElement>('pre:not([data-code-enhanced]) > code.language-math'),
  )
  if (spans.length === 0 && mathCodes.length === 0) return

  const [katexModule] = await Promise.all([
    import('katex'),
    import('katex/dist/katex.min.css'),
  ])
  const katex = katexModule.default

  for (const el of spans) {
    if (!el.isConnected) continue
    // throwOnError: false 时语法错误渲染为红色错误文本，保持可读
    katex.render(el.textContent ?? '', el, {
      displayMode: el.dataset.mathStyle === 'display',
      throwOnError: false,
    })
    el.setAttribute('data-math-rendered', '')
  }
  for (const code of mathCodes) {
    const pre = code.parentElement
    if (!(pre instanceof HTMLElement) || !pre.isConnected) continue
    const container = document.createElement('div')
    katex.render(code.textContent ?? '', container, { displayMode: true, throwOnError: false })
    pre.replaceWith(container)
  }
}

// ---------- Mermaid 图表 ----------

// mermaid.render 要求每次调用 id 全局唯一，用模块级递增种子保证跨组件实例不重复
let mermaidIdSeed = 0
// 全站共享单个 MutationObserver，避免文章页大量评论实例各自监听 <html> class 变化
const mermaidThemeListeners = new Set<() => void>()
let sharedThemeObserver: MutationObserver | null = null

function subscribeMermaidTheme(listener: () => void) {
  mermaidThemeListeners.add(listener)
  if (!sharedThemeObserver && typeof MutationObserver !== 'undefined') {
    sharedThemeObserver = new MutationObserver(() => {
      mermaidThemeListeners.forEach(cb => cb())
    })
    sharedThemeObserver.observe(document.documentElement, { attributes: true, attributeFilter: ['class'] })
  }
}

function unsubscribeMermaidTheme(listener: () => void) {
  mermaidThemeListeners.delete(listener)
  if (mermaidThemeListeners.size === 0 && sharedThemeObserver) {
    sharedThemeObserver.disconnect()
    sharedThemeObserver = null
  }
}

function isDarkTheme() {
  return document.documentElement.classList.contains('dark')
}

async function loadMermaid(): Promise<Mermaid> {
  const mermaid = (await import('mermaid')).default
  // securityLevel 保持 strict：评论等用户内容也可能携带 mermaid 代码块
  mermaid.initialize({
    startOnLoad: false,
    theme: isDarkTheme() ? 'dark' : 'default',
    securityLevel: 'strict',
  })
  return mermaid
}

async function renderMermaidDiagrams() {
  if (!root.value) return
  const codes = Array.from(
    root.value.querySelectorAll('pre:not([data-code-enhanced]) > code.language-mermaid'),
  )
  if (codes.length === 0) return
  const mermaid = await loadMermaid()

  for (const code of codes) {
    const pre = code.parentElement
    if (!(pre instanceof HTMLElement)) continue
    const source = code.textContent ?? ''
    const container = document.createElement('div')
    container.className = 'mermaid'
    // 原始源码存 data 属性，主题切换时据此重渲染
    container.dataset.source = source
    try {
      const { svg } = await mermaid.render(`mermaid-${mermaidIdSeed++}`, source)
      if (!pre.isConnected) continue
      container.innerHTML = svg
      pre.replaceWith(container)
    }
    catch {
      // 渲染失败：保留原始 pre，交由 Shiki 降级为普通代码块展示
    }
  }
  if (root.value?.querySelector('.mermaid[data-source]')) {
    subscribeMermaidTheme(rerenderMermaidForTheme)
  }
  else {
    unsubscribeMermaidTheme(rerenderMermaidForTheme)
  }
}

// 主题切换（html.dark 翻转）时用对应主题重渲染已有图表
async function rerenderMermaidForTheme() {
  if (!root.value) return
  const diagrams = Array.from(root.value.querySelectorAll<HTMLElement>('.mermaid[data-source]'))
  if (diagrams.length === 0) return
  const mermaid = await loadMermaid()
  for (const container of diagrams) {
    if (!container.isConnected) continue
    try {
      const { svg } = await mermaid.render(`mermaid-${mermaidIdSeed++}`, container.dataset.source ?? '')
      container.innerHTML = svg
    }
    catch {
      // 重渲染失败保留旧 SVG，不影响阅读
    }
  }
}

async function enhance() {
  if (!root.value) return
  // 先同步处理图片渐入与外链属性，确保不被异步的 Mermaid / KaTeX / Shiki 加载阻塞
  enhanceBodyImages()
  enhanceExternalLinks()
  // mermaid / ```math 与公式互不重叠，先并行替换，剩余 pre 再进 Shiki 流程
  await Promise.all([renderMermaidDiagrams(), renderMath()])
  if (!root.value) return
  const pres = Array.from(root.value.querySelectorAll('pre:not([data-code-enhanced])'))
  await Promise.all(
    pres.map(pre => (pre instanceof HTMLElement ? enhancePre(pre) : Promise.resolve())),
  )
}

// 给外链统一补充新标签页打开、安全属性与提示样式类（排除锚点链接与同站链接）
function enhanceExternalLinks() {
  if (!root.value) return
  const origin = window.location.origin
  const anchors = root.value.querySelectorAll<HTMLAnchorElement>('a[href]')
  anchors.forEach((a) => {
    const rawHref = a.getAttribute('href') ?? ''
    if (!rawHref.startsWith('http://') && !rawHref.startsWith('https://')) return
    try {
      const target = new URL(rawHref)
      if (target.origin === origin) return
      a.target = '_blank'
      a.rel = 'noopener noreferrer'
      a.classList.add('external-link')
    }
    catch {
      // 非法 URL 忽略
    }
  })
}

/** 归一化正文图片预览地址：本站缩略图去除 ?w= 参数，灯箱始终预览原图。 */
function resolveFullImageUrl(img: HTMLImageElement): string {
  const raw = img.getAttribute('src') || img.currentSrc || img.src
  if (!raw) return ''
  if (raw.startsWith('/api/media/files/')) {
    return raw.replace(/([?&])w=\d+(&|$)/, (_, prefix: string, suffix: string) =>
      suffix === '&' ? prefix : '',
    )
  }
  return img.currentSrc || img.src || raw
}

/** 仅给尚未完成解码的正文大图挂平滑渐入，已缓存图片保持直接可见避免闪烁。 */
function enhanceBodyImages() {
  if (!root.value) return
  const imgs = Array.from(root.value.querySelectorAll('img'))
  imgs.forEach((img) => {
    if (img.dataset.fadeBound) return
    img.dataset.fadeBound = '1'
    if (img.complete) return
    img.classList.add('img-fade-ready', 'img-pending')
    const reveal = () => {
      const finish = () => img.classList.remove('img-pending')
      if (typeof img.decode === 'function') {
        img.decode().then(finish, finish)
      }
      else {
        finish()
      }
    }
    img.addEventListener('load', reveal, { once: true })
    img.addEventListener('error', () => img.classList.remove('img-pending'), { once: true })
  })
}

/** 正文点击事件委托：点击任意正文图片即时打开灯箱（不依赖增强脚本是否已跑完）。 */
function onContentClick(event: MouseEvent) {
  const target = event.target
  if (!(target instanceof HTMLImageElement) || !root.value?.contains(target)) return

  // 若图片包裹在指向其它页面的 <a> 中，保持跳转语义；指向图片本身或普通图片则打开灯箱
  const anchor = target.closest('a[href]')
  if (anchor instanceof HTMLAnchorElement) {
    const href = anchor.getAttribute('href') ?? ''
    const imgSrc = target.getAttribute('src') ?? ''
    const pointsToImage = href === imgSrc || /\.(?:avif|webp|png|jpe?g|gif|svg)(?:[?#].*)?$/i.test(href)
    if (!pointsToImage) return
    event.preventDefault()
  }

  const imgs = Array.from(root.value.querySelectorAll('img'))
  const clickedIndex = imgs.indexOf(target)
  if (clickedIndex < 0) return

  zoomImages.value = imgs.map((img) => ({
    url: resolveFullImageUrl(img),
    alt: img.alt || '',
  }))
  lightboxIndex.value = clickedIndex
  lightboxOpen.value = true
}

onMounted(() => {
  enhance()
})
onBeforeUnmount(() => unsubscribeMermaidTheme(rerenderMermaidForTheme))
// 客户端路由切换复用组件实例时 html 会变，需要重新增强
watch(() => props.html, async () => {
  await nextTick()
  await enhance()
})

watch(codeThemes, (pair, prev) => {
  if (pair.light === prev.light && pair.dark === prev.dark) return
  void rehighlightCodeBlocks(pair)
})
</script>

<template>
  <div
    ref="root"
    class="article-content"
    :class="{ 'code-always-dark': codeThemeAlwaysDark }"
    v-bind="$attrs"
    @click="onContentClick"
    v-html="html ?? ''"
  />
  <AppImageLightbox
    v-model:open="lightboxOpen"
    v-model:index="lightboxIndex"
    :images="zoomImages"
  />
</template>
