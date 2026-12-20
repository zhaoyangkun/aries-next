import { describe, expect, it } from 'vitest'
import {
  actionsForComment,
  commentPublicAnchorUrl,
  commentTargetAdminRoute,
  formatCommentTarget,
  isRootComment,
} from '../comment-helpers'

describe('comment-helpers', () => {
  it('identifies root comments vs replies', () => {
    expect(isRootComment({ id: 10, parent_id: null, root_id: 10 })).toBe(true)
    expect(isRootComment({ id: 10, parent_id: null, root_id: null })).toBe(true)
    expect(isRootComment({ id: 11, parent_id: 10, root_id: 10 })).toBe(false)
    expect(isRootComment({ id: 12, parent_id: 11, root_id: 10 })).toBe(false)
  })

  it('maps state machine transitions including direct verdict corrections', () => {
    expect(actionsForComment('pending')).toEqual(['approve', 'reject', 'spam'])
    expect(actionsForComment('approved')).toEqual(['reject', 'spam', 'recycle'])
    expect(actionsForComment('rejected')).toEqual(['approve', 'spam', 'recycle'])
    expect(actionsForComment('spam')).toEqual(['approve', 'reject', 'recycle'])
    expect(actionsForComment('recycled')).toEqual(['recover', 'delete'])
  })

  it('formats article and page targets with fallback to id', () => {
    expect(formatCommentTarget({ target_type: 'article', target_id: 5, target_title: 'Rust 指南' }))
      .toBe('文章 · Rust 指南')
    expect(formatCommentTarget({ target_type: 'page', target_id: 2, target_title: '关于我' }))
      .toBe('页面 · 关于我')
    expect(formatCommentTarget({ target_type: 'page', target_id: 2, target_title: null }))
      .toBe('页面 #2')
  })

  it('builds admin routes and absolute public anchor URLs from site_url', () => {
    expect(commentTargetAdminRoute({ target_type: 'article', target_id: 7 })).toBe('/articles/7')
    expect(commentTargetAdminRoute({ target_type: 'page', target_id: 2 })).toBe('/pages')

    expect(
      commentPublicAnchorUrl(
        { id: 9, target_type: 'article', target_slug: 'hello' },
        'https://blog.example.com/',
      ),
    ).toBe('https://blog.example.com/articles/hello#comment-9')

    expect(
      commentPublicAnchorUrl(
        { id: 12, target_type: 'page', target_slug: 'about' },
        'http://localhost:3000',
      ),
    ).toBe('http://localhost:3000/custom/about#comment-12')

    // 未配置 site_url 或非 http(s) 地址时返回 null，避免误跳管理端自身地址
    expect(commentPublicAnchorUrl({ id: 9, target_type: 'article', target_slug: 'hello' }, '')).toBeNull()
    expect(commentPublicAnchorUrl({ id: 9, target_type: 'article', target_slug: 'hello' }, '/')).toBeNull()
    expect(
      commentPublicAnchorUrl({ id: 12, target_type: 'article', target_slug: null }, 'https://blog.example.com'),
    ).toBeNull()
  })
})
