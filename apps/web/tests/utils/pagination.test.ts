import { describe, expect, it } from 'vitest'
import { buildPaginationLink, normalizeAnchorHash } from '../../app/utils/pagination'

describe('normalizeAnchorHash', () => {
  it('空值与纯空白返回 undefined', () => {
    expect(normalizeAnchorHash()).toBeUndefined()
    expect(normalizeAnchorHash(null)).toBeUndefined()
    expect(normalizeAnchorHash('')).toBeUndefined()
    expect(normalizeAnchorHash('   ')).toBeUndefined()
  })

  it('自动补齐前导 # 并保留合法锚点', () => {
    expect(normalizeAnchorHash('comments')).toBe('#comments')
    expect(normalizeAnchorHash('#comments')).toBe('#comments')
    expect(normalizeAnchorHash('  #article-list  ')).toBe('#article-list')
  })
})

describe('buildPaginationLink', () => {
  it('第 1 页移除 page 参数，第 2 页及以上写入 page 参数', () => {
    expect(buildPaginationLink('/articles/hello', { page: '2' }, 1)).toEqual({
      path: '/articles/hello',
      query: { page: undefined },
    })
    expect(buildPaginationLink('/articles/hello', {}, 2)).toEqual({
      path: '/articles/hello',
      query: { page: 2 },
    })
  })

  it('保留其他查询参数（如搜索词 q）', () => {
    expect(buildPaginationLink('/search', { q: 'rust', page: '1' }, 3)).toEqual({
      path: '/search',
      query: { q: 'rust', page: 3 },
    })
  })

  it('传入 hash 时在首页与后续页均携带锚点，防止切换分页触发滚回页顶', () => {
    expect(buildPaginationLink('/articles/hello', {}, 2, '#comments')).toEqual({
      path: '/articles/hello',
      query: { page: 2 },
      hash: '#comments',
    })
    expect(buildPaginationLink('/articles/hello', { page: '2' }, 1, 'comments')).toEqual({
      path: '/articles/hello',
      query: { page: undefined },
      hash: '#comments',
    })
  })
})
