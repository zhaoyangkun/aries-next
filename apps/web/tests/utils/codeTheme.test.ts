import { describe, expect, it } from 'vitest'
import { CODE_THEME_PAIRS, DEFAULT_CODE_THEME_ID, resolveCodeThemes } from '../../app/utils/codeTheme'

describe('resolveCodeThemes', () => {
  it('falls back to the default github pair for empty or unknown values', () => {
    expect(resolveCodeThemes()).toEqual(CODE_THEME_PAIRS[DEFAULT_CODE_THEME_ID])
    expect(resolveCodeThemes(null)).toEqual(CODE_THEME_PAIRS.github)
    expect(resolveCodeThemes('')).toEqual(CODE_THEME_PAIRS.github)
    expect(resolveCodeThemes('unknown-theme')).toEqual(CODE_THEME_PAIRS.github)
    expect(resolveCodeThemes('__proto__')).toEqual(CODE_THEME_PAIRS.github)
  })

  it('maps every whitelisted theme id to its exact Shiki light/dark modules', () => {
    expect(Object.keys(CODE_THEME_PAIRS).sort()).toEqual([
      'atom',
      'ayu',
      'catppuccin',
      'github',
      'material',
      'rose_pine',
      'solarized',
      'vitesse',
    ])
    expect(resolveCodeThemes('github')).toEqual({ light: 'github-light', dark: 'github-dark' })
    expect(resolveCodeThemes('atom')).toEqual({ light: 'one-light', dark: 'one-dark-pro' })
    expect(resolveCodeThemes('rose_pine')).toEqual({ light: 'rose-pine-dawn', dark: 'rose-pine' })
    expect(resolveCodeThemes('catppuccin')).toEqual({ light: 'catppuccin-latte', dark: 'catppuccin-mocha' })
  })
})
