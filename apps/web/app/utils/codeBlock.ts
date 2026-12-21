/** Pure helpers for parsing fenced code block metadata, diff/highlight markers, and language aliases. */

export type CodeLineKind = 'highlight' | 'diff-add' | 'diff-remove'

export interface ParsedCodeMeta {
  title: string
  highlightedLines: Set<number>
}

export interface ExtractedCodeDirectives {
  cleanCode: string
  lineKinds: Map<number, CodeLineKind>
}

const LANG_ALIASES: Record<string, string> = {
  js: 'javascript',
  mjs: 'javascript',
  cjs: 'javascript',
  ts: 'typescript',
  mts: 'typescript',
  cts: 'typescript',
  rs: 'rust',
  py: 'python',
  sh: 'bash',
  shell: 'bash',
  zsh: 'bash',
  console: 'bash',
  ps1: 'powershell',
  pwsh: 'powershell',
  yml: 'yaml',
  md: 'markdown',
  dockerfile: 'docker',
  golang: 'go',
  'c++': 'cpp',
  cc: 'cpp',
  h: 'c',
  hpp: 'cpp',
  cs: 'csharp',
  kt: 'kotlin',
  rb: 'ruby',
  svg: 'xml',
  conf: 'nginx',
  dotenv: 'ini',
  env: 'ini',
  txt: 'text',
  plaintext: 'text',
  plain: 'text',
}

// Trailing notation comments recognized by Shiki-style blocks, e.g. `// [!code ++]`.
const DIRECTIVE_PATTERN = /\s*(?:\/\/|#|--|\/\*|<!--)\s*\[!code\s+(\+\+|--|highlight)\]\s*(?:\*\/|-->)?\s*$/

/** Normalizes a raw `language-*` class token into a canonical Shiki language ID. */
export function normalizeCodeLang(rawLang: string): string {
  const cleaned = rawLang.trim().toLowerCase()
  if (!cleaned) return ''
  return LANG_ALIASES[cleaned] ?? cleaned
}

/** Parses `title=...` and `{1,3-5}` highlight line ranges from a code block's `data-meta` string. */
export function parseCodeMeta(meta: string): ParsedCodeMeta {
  const titleMatch = meta.match(/(?:^|\s)title=(?:"([^"]+)"|'([^']+)'|(\S+))/)
  const title = titleMatch?.[1] ?? titleMatch?.[2] ?? titleMatch?.[3] ?? ''
  const highlightedLines = new Set<number>()

  const rangeBlock = meta.match(/\{([\d,\s-]+)\}/)?.[1]
  if (rangeBlock) {
    for (const part of rangeBlock.split(',')) {
      const token = part.trim()
      if (!token) continue
      const bounds = token.match(/^(\d+)\s*-\s*(\d+)$/)
      if (bounds) {
        const start = Number(bounds[1])
        const end = Number(bounds[2])
        if (Number.isFinite(start) && Number.isFinite(end) && end >= start && end - start <= 500) {
          for (let line = start; line <= end; line++) {
            if (line >= 1) highlightedLines.add(line)
          }
        }
      }
      else {
        const num = Number(token)
        if (Number.isInteger(num) && num >= 1) highlightedLines.add(num)
      }
    }
  }

  return { title, highlightedLines }
}

/**
 * Extracts `[!code ++]`, `[!code --]`, and `[!code highlight]` markers (plus `diff` language lines)
 * into 1-based line metadata while returning clean source text for rendering and clipboard copy.
 */
export function extractCodeDirectives(
  source: string,
  language: string,
  metaHighlighted: Set<number> = new Set(),
): ExtractedCodeDirectives {
  const lineKinds = new Map<number, CodeLineKind>()
  for (const line of metaHighlighted) {
    lineKinds.set(line, 'highlight')
  }

  // Keep trailing newline handling consistent with raw <pre><code> textContent.
  const hasTrailingNewline = source.endsWith('\n')
  const rawLines = (hasTrailingNewline ? source.slice(0, -1) : source).split('\n')
  const isDiffLang = language === 'diff'

  const cleanLines = rawLines.map((line, index) => {
    const lineNo = index + 1
    const directiveMatch = line.match(DIRECTIVE_PATTERN)
    if (directiveMatch) {
      const marker = directiveMatch[1]
      if (marker === '++') lineKinds.set(lineNo, 'diff-add')
      else if (marker === '--') lineKinds.set(lineNo, 'diff-remove')
      else lineKinds.set(lineNo, 'highlight')
      return line.slice(0, directiveMatch.index)
    }

    if (isDiffLang) {
      if (line.startsWith('+') && !line.startsWith('+++')) {
        lineKinds.set(lineNo, 'diff-add')
      }
      else if (line.startsWith('-') && !line.startsWith('---')) {
        lineKinds.set(lineNo, 'diff-remove')
      }
    }

    return line
  })

  return {
    cleanCode: cleanLines.join('\n') + (hasTrailingNewline ? '\n' : ''),
    lineKinds,
  }
}
