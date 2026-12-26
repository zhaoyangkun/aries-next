import { describe, expect, it } from 'vitest'
import { applyInternalLink } from './internalLinks'

describe('applyInternalLink', () => {
  it('replaces one exact anchor and preserves surrounding markdown', () => {
    expect(applyInternalLink('前文 正文 Rust 后文', {
      source_excerpt: '正文 Rust', suggested_anchor: 'Rust', target_slug: 'rust-guide',
    })).toBe('前文 正文 [Rust](/articles/rust-guide) 后文')
  })

  it('rejects ambiguous or stale evidence', () => {
    const suggestion = { source_excerpt: 'Rust', suggested_anchor: 'Rust', target_slug: 'guide' }
    expect(applyInternalLink('Rust 与 Rust', suggestion)).toBeNull()
    expect(applyInternalLink('没有对应内容', suggestion)).toBeNull()
  })
})
