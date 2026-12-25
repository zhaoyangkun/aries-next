// Client-only dual-theme Shiki highlighter using the pure-JS regex engine (no WASM download).
// Languages and non-default themes are dynamically imported on demand so pages only fetch what they render.
import type { HighlighterCore, LanguageInput, ShikiTransformer, ThemeInput } from 'shiki/core'
import { extractCodeDirectives, normalizeCodeLang, parseCodeMeta } from '~/utils/codeBlock'
import type { CodeThemePair } from '~/utils/codeTheme'
import { CODE_THEME_PAIRS } from '~/utils/codeTheme'

export interface HighlightedCodeResult {
  html: string
  cleanCode: string
  language: string
  title: string
}

const LANGUAGE_LOADERS: Record<string, () => Promise<LanguageInput>> = {
  bash: () => import('shiki/langs/bash.mjs').then(m => m.default),
  c: () => import('shiki/langs/c.mjs').then(m => m.default),
  cpp: () => import('shiki/langs/cpp.mjs').then(m => m.default),
  csharp: () => import('shiki/langs/csharp.mjs').then(m => m.default),
  css: () => import('shiki/langs/css.mjs').then(m => m.default),
  diff: () => import('shiki/langs/diff.mjs').then(m => m.default),
  docker: () => import('shiki/langs/docker.mjs').then(m => m.default),
  go: () => import('shiki/langs/go.mjs').then(m => m.default),
  graphql: () => import('shiki/langs/graphql.mjs').then(m => m.default),
  html: () => import('shiki/langs/html.mjs').then(m => m.default),
  ini: () => import('shiki/langs/ini.mjs').then(m => m.default),
  java: () => import('shiki/langs/java.mjs').then(m => m.default),
  javascript: () => import('shiki/langs/javascript.mjs').then(m => m.default),
  json: () => import('shiki/langs/json.mjs').then(m => m.default),
  jsonc: () => import('shiki/langs/jsonc.mjs').then(m => m.default),
  jsx: () => import('shiki/langs/jsx.mjs').then(m => m.default),
  kotlin: () => import('shiki/langs/kotlin.mjs').then(m => m.default),
  markdown: () => import('shiki/langs/markdown.mjs').then(m => m.default),
  nginx: () => import('shiki/langs/nginx.mjs').then(m => m.default),
  php: () => import('shiki/langs/php.mjs').then(m => m.default),
  powershell: () => import('shiki/langs/powershell.mjs').then(m => m.default),
  python: () => import('shiki/langs/python.mjs').then(m => m.default),
  regex: () => import('shiki/langs/regex.mjs').then(m => m.default),
  ruby: () => import('shiki/langs/ruby.mjs').then(m => m.default),
  rust: () => import('shiki/langs/rust.mjs').then(m => m.default),
  scss: () => import('shiki/langs/scss.mjs').then(m => m.default),
  sql: () => import('shiki/langs/sql.mjs').then(m => m.default),
  swift: () => import('shiki/langs/swift.mjs').then(m => m.default),
  toml: () => import('shiki/langs/toml.mjs').then(m => m.default),
  tsx: () => import('shiki/langs/tsx.mjs').then(m => m.default),
  typescript: () => import('shiki/langs/typescript.mjs').then(m => m.default),
  vue: () => import('shiki/langs/vue.mjs').then(m => m.default),
  xml: () => import('shiki/langs/xml.mjs').then(m => m.default),
  yaml: () => import('shiki/langs/yaml.mjs').then(m => m.default),
}

// 显式列出全部可选主题模块路径，确保 Vite 只打包这 16 个主题而不是 Shiki 全量主题目录。
const THEME_LOADERS: Record<string, () => Promise<ThemeInput>> = {
  'github-light': () => import('shiki/themes/github-light.mjs').then(m => m.default),
  'github-dark': () => import('shiki/themes/github-dark.mjs').then(m => m.default),
  'vitesse-light': () => import('shiki/themes/vitesse-light.mjs').then(m => m.default),
  'vitesse-dark': () => import('shiki/themes/vitesse-dark.mjs').then(m => m.default),
  'one-light': () => import('shiki/themes/one-light.mjs').then(m => m.default),
  'one-dark-pro': () => import('shiki/themes/one-dark-pro.mjs').then(m => m.default),
  'catppuccin-latte': () => import('shiki/themes/catppuccin-latte.mjs').then(m => m.default),
  'catppuccin-mocha': () => import('shiki/themes/catppuccin-mocha.mjs').then(m => m.default),
  'solarized-light': () => import('shiki/themes/solarized-light.mjs').then(m => m.default),
  'solarized-dark': () => import('shiki/themes/solarized-dark.mjs').then(m => m.default),
  'rose-pine-dawn': () => import('shiki/themes/rose-pine-dawn.mjs').then(m => m.default),
  'rose-pine': () => import('shiki/themes/rose-pine.mjs').then(m => m.default),
  'ayu-light': () => import('shiki/themes/ayu-light.mjs').then(m => m.default),
  'ayu-dark': () => import('shiki/themes/ayu-dark.mjs').then(m => m.default),
  'material-theme-lighter': () => import('shiki/themes/material-theme-lighter.mjs').then(m => m.default),
  'material-theme-ocean': () => import('shiki/themes/material-theme-ocean.mjs').then(m => m.default),
}

let highlighterPromise: Promise<HighlighterCore> | null = null
const loadedLangs = new Set<string>()
const loadingLangs = new Map<string, Promise<boolean>>()
const loadedThemes = new Set<string>(['github-light', 'github-dark'])
const loadingThemes = new Map<string, Promise<boolean>>()

function getHighlighter(): Promise<HighlighterCore> {
  if (!highlighterPromise) {
    highlighterPromise = (async () => {
      const [{ createHighlighterCore }, { createJavaScriptRegexEngine }, light, dark] = await Promise.all([
        import('shiki/core'),
        import('shiki/engine/javascript'),
        THEME_LOADERS['github-light']!(),
        THEME_LOADERS['github-dark']!(),
      ])
      return createHighlighterCore({
        themes: [light, dark],
        langs: [],
        // `forgiving` lets grammars using rare Oniguruma constructs degrade gracefully instead of crashing.
        engine: createJavaScriptRegexEngine({ forgiving: true }),
      })
    })()
  }
  return highlighterPromise
}

// 按需加载主题并去重并发请求；加载失败回退到指定的默认亮/暗主题名。
async function ensureTheme(
  highlighter: HighlighterCore,
  themeName: string,
  fallbackName: string,
): Promise<string> {
  if (loadedThemes.has(themeName)) return themeName
  const loader = THEME_LOADERS[themeName]
  if (!loader) return fallbackName

  let pending = loadingThemes.get(themeName)
  if (!pending) {
    pending = (async () => {
      try {
        const theme = await loader()
        await highlighter.loadTheme(theme)
        loadedThemes.add(themeName)
        return true
      }
      catch {
        return false
      }
      finally {
        loadingThemes.delete(themeName)
      }
    })()
    loadingThemes.set(themeName, pending)
  }

  return (await pending) ? themeName : fallbackName
}

async function ensureLanguage(highlighter: HighlighterCore, language: string): Promise<string> {
  if (!language || language === 'text') return 'text'
  if (loadedLangs.has(language)) return language
  const loader = LANGUAGE_LOADERS[language]
  if (!loader) return 'text'

  let pending = loadingLangs.get(language)
  if (!pending) {
    pending = (async () => {
      try {
        const grammar = await loader()
        await highlighter.loadLanguage(grammar)
        loadedLangs.add(language)
        return true
      }
      catch {
        return false
      }
      finally {
        loadingLangs.delete(language)
      }
    })()
    loadingLangs.set(language, pending)
  }

  return (await pending) ? language : 'text'
}

/**
 * Renders a dual-theme Shiki `<pre>` block with CSS variables (`--shiki-light` / `--shiki-dark`),
 * line highlight classes, and diff annotations. Unknown languages safely degrade to plain text.
 * 主题对按需加载；未传入 `themePair` 时保持默认 GitHub 亮/暗主题。
 */
export async function highlightCodeBlock(
  rawSource: string,
  rawLanguage: string,
  meta: string,
  themePair: CodeThemePair = CODE_THEME_PAIRS.github,
): Promise<HighlightedCodeResult> {
  const language = normalizeCodeLang(rawLanguage)
  const { title, highlightedLines } = parseCodeMeta(meta)
  const { cleanCode, lineKinds } = extractCodeDirectives(rawSource, language, highlightedLines)
  const hasDiff = Array.from(lineKinds.values()).some(kind => kind === 'diff-add' || kind === 'diff-remove')

  const highlighter = await getHighlighter()
  const [resolvedLang, lightTheme, darkTheme] = await Promise.all([
    ensureLanguage(highlighter, language),
    ensureTheme(highlighter, themePair.light, 'github-light'),
    ensureTheme(highlighter, themePair.dark, 'github-dark'),
  ])

  // Drop the single trailing newline so Shiki does not emit a phantom blank line at the bottom.
  const codeForRender = cleanCode.endsWith('\n') ? cleanCode.slice(0, -1) : cleanCode

  const transformer: ShikiTransformer = {
    pre(node) {
      if (hasDiff) this.addClassToHast(node, 'has-diff')
    },
    line(node, line) {
      const kind = lineKinds.get(line)
      if (kind === 'highlight') this.addClassToHast(node, 'highlighted')
      else if (kind === 'diff-add') this.addClassToHast(node, ['diff', 'add'])
      else if (kind === 'diff-remove') this.addClassToHast(node, ['diff', 'remove'])
    },
  }

  const html = highlighter.codeToHtml(codeForRender, {
    lang: resolvedLang,
    themes: {
      light: lightTheme,
      dark: darkTheme,
    },
    defaultColor: false,
    transformers: [transformer],
  })

  return {
    html,
    cleanCode,
    language,
    title,
  }
}
