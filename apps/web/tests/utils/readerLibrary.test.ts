import { describe, expect, it } from 'vitest'
import { parseReaderLibrary, toggleReaderFavorite, updateReadingProgress, type ReaderEntry } from '../../app/utils/readerLibrary'

const entry: ReaderEntry = {
  article_id: 1, slug: 'first', title: 'First', cover_url: null, published_at: null,
  progress: 0, updated_at: '2026-01-01T00:00:00Z',
}

describe('reader library', () => {
  it('rejects malformed storage and clamps progress', () => {
    expect(parseReaderLibrary('{')).toEqual({ favorites: [], reading: [] })
    expect(parseReaderLibrary(JSON.stringify({ favorites: [{ nope: true }] })).favorites).toEqual([])
    expect(parseReaderLibrary(JSON.stringify({ reading: [{ ...entry, progress: 500 }] })).reading[0]?.progress).toBe(100)
  })

  it('toggles favorites and updates reading order without duplicates', () => {
    let library = { favorites: [], reading: [] }
    expect(toggleReaderFavorite(library, entry, '2026-01-02T00:00:00Z').favorite).toBe(true)
    library = toggleReaderFavorite(library, entry, '2026-01-02T00:00:00Z').library
    expect(toggleReaderFavorite(library, entry, '2026-01-03T00:00:00Z').favorite).toBe(false)
    library = updateReadingProgress(library, entry, 45, '2026-01-02T00:00:00Z')
    library = updateReadingProgress(library, entry, 50, '2026-01-03T00:00:00Z')
    expect(library.reading).toHaveLength(1)
    expect(library.reading[0]?.progress).toBe(50)
  })
})
