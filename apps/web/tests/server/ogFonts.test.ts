import { describe, expect, it } from 'vitest'
import {
  parseFontfaceIndex,
  parseUnicodeRanges,
  selectFontSubsets,
  truncateCodePoints,
} from '../../server/utils/ogFonts'

describe('ogFonts helpers', () => {
  it('parses single code points and hex intervals', () => {
    expect(parseUnicodeRanges('U+0020, U+4e00-4e05, invalid')).toEqual([
      [0x20, 0x20],
      [0x4E00, 0x4E05],
    ])
  })

  it('indexes @font-face WOFF1 entries and picks minimal subsets for text', () => {
    const css = `
      @font-face {
        font-family: 'Noto Sans SC';
        src: url(./files/latin.woff2) format('woff2'), url(./files/latin.woff) format('woff');
        unicode-range: U+0000-00FF;
      }
      @font-face {
        font-family: 'Noto Sans SC';
        src: url(./files/cjk-a.woff2) format('woff2'), url(./files/cjk-a.woff) format('woff');
        unicode-range: U+4E00-4EFF;
      }
      @font-face {
        font-family: 'Noto Sans SC';
        src: url(./files/unused.woff2) format('woff2'), url(./files/unused.woff) format('woff');
        unicode-range: U+9000-90FF;
      }
    `
    const index = parseFontfaceIndex(css)
    expect(index).toHaveLength(3)
    expect(selectFontSubsets(index, 'Hello 世界').sort()).toEqual(['cjk-a.woff', 'latin.woff'])
  })

  it('orders dedicated latin subsets ahead of overlapping CJK ranges', () => {
    const css = `
      @font-face {
        font-family: 'Noto Sans SC';
        src: url(./files/noto-sans-sc-117-700-normal.woff) format('woff');
        unicode-range: U+004E, U+4ECE;
      }
      @font-face {
        font-family: 'Noto Sans SC';
        src: url(./files/noto-sans-sc-latin-700-normal.woff) format('woff');
        unicode-range: U+0000-00FF;
      }
    `
    const index = parseFontfaceIndex(css)
    const selected = selectFontSubsets(index, 'Next 从')
    expect(selected).toEqual([
      'noto-sans-sc-latin-700-normal.woff',
      'noto-sans-sc-117-700-normal.woff',
    ])
  })

  it('truncates long titles safely on Unicode code points', () => {
    expect(truncateCodePoints('  你好   世界  ', 10)).toBe('你好 世界')
    expect(truncateCodePoints('一二三四五六七八九十', 6)).toBe('一二三四五…')
  })
})
