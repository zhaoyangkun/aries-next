// Markdown 代码块高亮主题配对映射：键与后端 CodeHighlightTheme 枚举字符串一一对应。
// 前端只从固定映射表解析 Shiki 主题名，杜绝把后端字符串当作任意模块路径加载。

export type CodeThemeId =
  | 'github'
  | 'vitesse'
  | 'atom'
  | 'catppuccin'
  | 'solarized'
  | 'rose_pine'
  | 'ayu'
  | 'material'

export interface CodeThemePair {
  light: string
  dark: string
}

export const DEFAULT_CODE_THEME_ID: CodeThemeId = 'github'

export const CODE_THEME_PAIRS: Record<CodeThemeId, CodeThemePair> = {
  github: { light: 'github-light', dark: 'github-dark' },
  vitesse: { light: 'vitesse-light', dark: 'vitesse-dark' },
  atom: { light: 'one-light', dark: 'one-dark-pro' },
  catppuccin: { light: 'catppuccin-latte', dark: 'catppuccin-mocha' },
  solarized: { light: 'solarized-light', dark: 'solarized-dark' },
  rose_pine: { light: 'rose-pine-dawn', dark: 'rose-pine' },
  ayu: { light: 'ayu-light', dark: 'ayu-dark' },
  material: { light: 'material-theme-lighter', dark: 'material-theme-ocean' },
}

/**
 * 把后端 `/api/public/site` 下发的 `code_theme` 解析为 Shiki 亮/暗主题模块名。
 * 未配置（null/undefined/空串）或未知值统一回退默认 GitHub 亮暗配对。
 */
export function resolveCodeThemes(raw?: string | null): CodeThemePair {
  if (raw && Object.prototype.hasOwnProperty.call(CODE_THEME_PAIRS, raw))
    return CODE_THEME_PAIRS[raw as CodeThemeId]
  return CODE_THEME_PAIRS[DEFAULT_CODE_THEME_ID]
}
