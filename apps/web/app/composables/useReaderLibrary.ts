import type { ReaderEntry, ReaderLibrary } from '~/utils/readerLibrary'

function toEntry(article: Pick<ReaderEntry, 'article_id' | 'slug' | 'title' | 'cover_url' | 'published_at'>): ReaderEntry {
  return { ...article, progress: 0, updated_at: new Date().toISOString() }
}

/** 本地收藏与继续阅读共享状态；所有 Storage 访问都限制在 Client。 */
export function useReaderLibrary() {
  const library = useState<ReaderLibrary>('reader-library', () => ({ favorites: [], reading: [] }))
  const loaded = useState('reader-library-loaded', () => false)

  function load() {
    if (!import.meta.client || loaded.value) return
    library.value = readReaderLibrary(window.localStorage)
    loaded.value = true
  }

  function persist() {
    if (import.meta.client) writeReaderLibrary(window.localStorage, library.value)
  }

  function toggleFavorite(article: Parameters<typeof toEntry>[0]) {
    load()
    const result = toggleReaderFavorite(library.value, toEntry(article), new Date().toISOString())
    library.value = result.library
    persist()
    return result.favorite
  }

  function isFavorite(articleId: number) {
    return computed(() => library.value.favorites.some(item => item.article_id === articleId))
  }

  function recordProgress(article: Parameters<typeof toEntry>[0], progress: number) {
    load()
    const current = library.value.reading.find(item => item.article_id === article.article_id)
    const rounded = Math.round(progress)
    if (current && Math.abs(current.progress - rounded) < 5 && rounded < 100) return
    library.value = updateReadingProgress(library.value, toEntry(article), rounded, new Date().toISOString())
    persist()
  }

  function clear() {
    library.value = { favorites: [], reading: [] }
    persist()
  }

  if (import.meta.client) {
    const onStorage = (event: StorageEvent) => {
      if (event.key === READER_LIBRARY_KEY) {
        library.value = parseReaderLibrary(event.newValue)
        loaded.value = true
      }
    }
    window.addEventListener('storage', onStorage)
    onBeforeUnmount(() => window.removeEventListener('storage', onStorage))
  }

  return { library, loaded, load, toggleFavorite, isFavorite, recordProgress, clear }
}
