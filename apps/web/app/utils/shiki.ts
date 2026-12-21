// Client-only dual-theme Shiki highlighter using the pure-JS regex engine (no WASM download).
// Languages are dynamically imported on demand so pages only fetch grammars they actually render.
import type { HighlighterCore, LanguageInput, ShikiTransformer } from 'shiki/core'
import { extractCodeDirectives, normalizeCodeLang, parseCodeMeta } from '~/utils/codeBlock'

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

let highlighterPromise: Promise<HighlighterCore> | null = null
const loadedLangs = new Set<string>()
const loadingLangs = new Map<string, Promise<boolean>>()

function getHighlighter(): Promise<HighlighterCore> {
  if (!highlighterPromise) {
    highlighterPromise = (async () => {
      const [{ createHighlighterCore }, { createJavaScriptRegexEngine }, light, dark] = await Promise.all([
        import('shiki/core'),
        import('shiki/engine/javascript'),
        import('shiki/themes/github-light.mjs').then(m => m.default),
        import('shiki/themes/github-dark.mjs').then(m => m.default),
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
 */
export async function highlightCodeBlock(
  rawSource: string,
  rawLanguage: string,
  meta: string,
): Promise<HighlightedCodeResult> {
  const language = normalizeCodeLang(rawLanguage)
  const { title, highlightedLines } = parseCodeMeta(meta)
  const { cleanCode, lineKinds } = extractCodeDirectives(rawSource, language, highlightedLines)
  const hasDiff = Array.from(lineKinds.values()).some(kind => kind === 'diff-add' || kind === 'diff-remove')

  const highlighter = await getHighlighter()
  const resolvedLang = await ensureLanguage(highlighter, language)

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
      light: 'github-light',
      dark: 'github-dark',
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
