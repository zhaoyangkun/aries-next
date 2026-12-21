// 昼夜主题切换：偏好存 localStorage，未设置时跟随 prefers-color-scheme。
// 防 SSR 首屏闪烁的做法：在 <head> 内联一段同步执行的 init script，首帧绘制前
// 就给 <html> 挂上 dark class；因此图标显隐也直接由 html.dark 的 CSS 控制，
// 不经过 Vue 状态，避免 Hydration 前后不一致。
/** 生成防首屏闪烁的同步主题初始化脚本：用户本地偏好优先，未设置时采用站点默认 `color_scheme`。 */
function buildThemeInitScript(defaultScheme?: string | null): string {
  const fallback = defaultScheme === 'light' || defaultScheme === 'dark' ? defaultScheme : 'system'
  return `(function(){try{var t=localStorage.getItem('aries-theme');if(t!=='light'&&t!=='dark'){var d='${fallback}';t=(d==='light'||d==='dark')?d:(window.matchMedia('(prefers-color-scheme: dark)').matches?'dark':'light');}document.documentElement.classList.toggle('dark',t==='dark');}catch(e){}})();`
}

/** 主题切换 Composable：向 <head> 注入防首屏闪烁的同步 init script，返回 toggleTheme（明暗切换并持久化偏好）。 */
export function useTheme(defaultScheme?: MaybeRefOrGetter<string | null | undefined>) {
  useHead(
    computed(() => ({
      script: [{ key: 'theme-init', innerHTML: buildThemeInitScript(toValue(defaultScheme)) }],
    })),
  )

  function toggleTheme() {
    if (!import.meta.client) return
    const dark = !document.documentElement.classList.contains('dark')
    document.documentElement.classList.toggle('dark', dark)
    try {
      localStorage.setItem('aries-theme', dark ? 'dark' : 'light')
    }
    catch {
      // 隐私模式下 localStorage 可能不可用，主题仅在当前会话生效
    }
  }

  return { toggleTheme }
}
