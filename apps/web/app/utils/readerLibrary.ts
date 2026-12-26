/** 本地阅读库的条目快照；不保存正文或任何访客身份信息。 */
export interface ReaderEntry {
  article_id: number
  slug: string
  title: string
  cover_url: string | null
  published_at: string | null
  progress: number
  updated_at: string
}

export interface ReaderLibrary {
  favorites: ReaderEntry[]
  reading: ReaderEntry[]
}

export const READER_LIBRARY_KEY = 'aries:reader-library:v1'
const EMPTY_LIBRARY: ReaderLibrary = { favorites: [], reading: [] }

/** 严格解析并限制本地数据量；损坏数据回退为空库。 */
export function parseReaderLibrary(raw: string | null): ReaderLibrary {
  if (!raw) return { ...EMPTY_LIBRARY, favorites: [], reading: [] }
  try {
    const value = JSON.parse(raw) as { favorites?: unknown, reading?: unknown }
    return {
      favorites: parseEntries(value.favorites).slice(0, 200),
      reading: parseEntries(value.reading).slice(0, 20),
    }
  }
  catch {
    return { favorites: [], reading: [] }
  }
}

function parseEntries(value: unknown): ReaderEntry[] {
  if (!Array.isArray(value)) return []
  return value.flatMap((entry): ReaderEntry[] => {
    if (!entry || typeof entry !== 'object') return []
    const item = entry as Partial<ReaderEntry>
    if (!Number.isInteger(item.article_id) || !item.slug || !item.title || typeof item.slug !== 'string' || typeof item.title !== 'string') return []
    return [{
      article_id: Number(item.article_id),
      slug: item.slug,
      title: item.title,
      cover_url: typeof item.cover_url === 'string' ? item.cover_url : null,
      published_at: typeof item.published_at === 'string' ? item.published_at : null,
      progress: Math.max(0, Math.min(100, Number(item.progress) || 0)),
      updated_at: typeof item.updated_at === 'string' ? item.updated_at : new Date(0).toISOString(),
    }]
  })
}

/** 切换收藏并返回新的收藏状态；已有收藏始终允许移除。 */
export function toggleReaderFavorite(library: ReaderLibrary, entry: ReaderEntry, now: string) {
  const exists = library.favorites.some(item => item.article_id === entry.article_id)
  const favorites = exists
    ? library.favorites.filter(item => item.article_id !== entry.article_id)
    : [{ ...entry, progress: 0, updated_at: now }, ...library.favorites].slice(0, 200)
  return { library: { ...library, favorites }, favorite: !exists }
}

/** 更新继续阅读列表；相同文章保持最新位置，最多保留 20 篇。 */
export function updateReadingProgress(library: ReaderLibrary, entry: ReaderEntry, progress: number, now: string): ReaderLibrary {
  const next = {
    ...entry,
    progress: Math.max(0, Math.min(100, Math.round(progress))),
    updated_at: now,
  }
  return {
    ...library,
    reading: [next, ...library.reading.filter(item => item.article_id !== entry.article_id)].slice(0, 20),
  }
}

/** 读取浏览器阅读库；Storage 不可用或损坏时返回空库。 */
export function readReaderLibrary(storage: Storage): ReaderLibrary {
  try { return parseReaderLibrary(storage.getItem(READER_LIBRARY_KEY)) }
  catch { return { favorites: [], reading: [] } }
}

/** 写入浏览器阅读库；隐私模式或配额失败不打断阅读。 */
export function writeReaderLibrary(storage: Storage, library: ReaderLibrary) {
  try { storage.setItem(READER_LIBRARY_KEY, JSON.stringify(library)) }
  catch { /* 本地增强功能允许静默降级。 */ }
}
