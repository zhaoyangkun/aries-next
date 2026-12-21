/** Pure helpers for mapping Unicode text to the minimal `@fontsource/noto-sans-sc` WOFF subset files. */

export interface FontSubsetEntry {
  file: string
  ranges: Array<[number, number]>
}

/** Parses a CSS `unicode-range` value (e.g. `U+0000-00FF, U+4E00`) into inclusive code-point intervals. */
export function parseUnicodeRanges(raw: string): Array<[number, number]> {
  const ranges: Array<[number, number]> = []
  for (const part of raw.split(',')) {
    const match = part.trim().match(/^U\+([0-9a-f]+)(?:-([0-9a-f]+))?$/i)
    if (!match) continue
    const start = Number.parseInt(match[1]!, 16)
    const end = match[2] ? Number.parseInt(match[2], 16) : start
    if (Number.isFinite(start) && Number.isFinite(end) && end >= start) {
      ranges.push([start, end])
    }
  }
  return ranges
}

/** Extracts WOFF1 subset entries and their Unicode ranges from a `@fontsource` weight CSS file. */
export function parseFontfaceIndex(css: string): FontSubsetEntry[] {
  const entries: FontSubsetEntry[] = []
  const blocks = css.split('@font-face').slice(1)
  for (const block of blocks) {
    const file = block.match(/url\(\.\/files\/([^)]+\.woff)\)/)?.[1]
    const rawRanges = block.match(/unicode-range:\s*([^;]+)/)?.[1]
    if (!file || !rawRanges) continue
    const ranges = parseUnicodeRanges(rawRanges)
    if (ranges.length > 0) entries.push({ file, ranges })
  }
  return entries
}

/** Returns the deduplicated list of WOFF subset filenames required to cover all characters in `text`.
 *  `latin` subsets are placed first so ASCII glyphs always prefer dedicated Latin metrics over CJK fallback ranges. */
export function selectFontSubsets(entries: FontSubsetEntry[], text: string): string[] {
  const codePoints = new Set<number>()
  for (const char of text) {
    const cp = char.codePointAt(0)
    if (cp !== undefined) codePoints.add(cp)
  }

  const needed = new Set<string>()
  for (const cp of codePoints) {
    // Check all matching entries instead of stopping at the first, because some CJK subsets overlap ASCII ranges.
    for (const entry of entries) {
      if (entry.ranges.some(([start, end]) => cp >= start && cp <= end)) {
        needed.add(entry.file)
      }
    }
  }

  return Array.from(needed).sort((a, b) => {
    const aLatin = a.includes('-latin-') ? 0 : 1
    const bLatin = b.includes('-latin-') ? 0 : 1
    return aLatin - bLatin || a.localeCompare(b)
  })
}

/** Truncates text safely on Unicode code points so emoji/CJK characters are never split mid-pair. */
export function truncateCodePoints(text: string, maxLength: number): string {
  const normalized = text.replace(/\s+/g, ' ').trim()
  const chars = Array.from(normalized)
  if (chars.length <= maxLength) return normalized
  return `${chars.slice(0, Math.max(0, maxLength - 1)).join('')}…`
}
