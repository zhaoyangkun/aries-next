/** 文章阅读偏好：字号、字体与正文宽度，仅保存在当前浏览器 localStorage。 */
export type ReadingFontSize = 'sm' | 'md' | 'lg'
export type ReadingFontFamily = 'sans' | 'serif'
export type ReadingWidth = 'normal' | 'wide'

export interface ReadingPrefs {
  fontSize: ReadingFontSize
  fontFamily: ReadingFontFamily
  width: ReadingWidth
}

const STORAGE_KEY = 'aries_reading_prefs'
const DEFAULT_PREFS: ReadingPrefs = {
  fontSize: 'md',
  fontFamily: 'sans',
  width: 'normal',
}

function sanitizePrefs(raw: unknown): ReadingPrefs {
  if (!raw || typeof raw !== 'object') return { ...DEFAULT_PREFS }
  const obj = raw as Record<string, unknown>
  return {
    fontSize: obj.fontSize === 'sm' || obj.fontSize === 'lg' ? obj.fontSize : 'md',
    fontFamily: obj.fontFamily === 'serif' ? 'serif' : 'sans',
    width: obj.width === 'wide' ? 'wide' : 'normal',
  }
}

export function useReadingPrefs() {
  const prefs = useState<ReadingPrefs>('reading-prefs', () => ({ ...DEFAULT_PREFS }))
  const loaded = useState('reading-prefs-loaded', () => false)

  function load() {
    if (!import.meta.client || loaded.value) return
    try {
      const saved = localStorage.getItem(STORAGE_KEY)
      if (saved) prefs.value = sanitizePrefs(JSON.parse(saved))
    } catch {
      prefs.value = { ...DEFAULT_PREFS }
    }
    loaded.value = true
  }

  function update(patch: Partial<ReadingPrefs>) {
    prefs.value = sanitizePrefs({ ...prefs.value, ...patch })
    if (!import.meta.client) return
    try {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(prefs.value))
    } catch {
      // 隐私模式禁用存储时仅保持当前会话生效
    }
  }

  function reset() {
    update({ ...DEFAULT_PREFS })
  }

  const contentClass = computed(() => ({
    'reading-size-sm': prefs.value.fontSize === 'sm',
    'reading-size-lg': prefs.value.fontSize === 'lg',
    'reading-font-serif': prefs.value.fontFamily === 'serif',
  }))

  const widthClass = computed(() => (prefs.value.width === 'wide' ? 'max-w-4xl' : 'max-w-3xl'))

  return { prefs, load, update, reset, contentClass, widthClass }
}
