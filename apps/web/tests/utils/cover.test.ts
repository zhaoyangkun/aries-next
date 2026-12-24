import { describe, expect, it } from 'vitest'
import { buildArticleCoverCandidates, DEFAULT_ARTICLE_COVER } from '../../app/utils/cover'

describe('buildArticleCoverCandidates', () => {
  it('orders article cover, site default cover, then built-in default cover', () => {
    expect(buildArticleCoverCandidates('/api/media/files/a.jpg', 'https://cdn.example.com/site.jpg'))
      .toEqual(['/api/media/files/a.jpg', 'https://cdn.example.com/site.jpg', DEFAULT_ARTICLE_COVER])
  })

  it('falls back to site default cover and built-in default when article cover is missing', () => {
    expect(buildArticleCoverCandidates(null, '/api/media/files/default.jpg'))
      .toEqual(['/api/media/files/default.jpg', DEFAULT_ARTICLE_COVER])
    expect(buildArticleCoverCandidates('   ', undefined))
      .toEqual([DEFAULT_ARTICLE_COVER])
  })

  it('deduplicates identical URLs across tiers', () => {
    expect(buildArticleCoverCandidates('/api/media/files/same.jpg', '/api/media/files/same.jpg'))
      .toEqual(['/api/media/files/same.jpg', DEFAULT_ARTICLE_COVER])
    expect(buildArticleCoverCandidates(DEFAULT_ARTICLE_COVER, ''))
      .toEqual([DEFAULT_ARTICLE_COVER])
  })
})
