import { describe, expect, it } from 'vitest'
import {
  customSortSelection,
  isCustomSortMode,
  resolveNormalSortSelection,
} from './sortMode'

describe('article sortMode utils', () => {
  it('识别自定义排序模式', () => {
    expect(isCustomSortMode('sort_order')).toBe(true)
    expect(isCustomSortMode('updated_at')).toBe(false)
    expect(isCustomSortMode('published_at')).toBe(false)
  })

  it('进入自定义排序固定返回 sort_order 升序且返回新对象', () => {
    const a = customSortSelection()
    const b = customSortSelection()
    expect(a).toEqual({ sort: 'sort_order', order: 'asc' })
    expect(a).not.toBe(b)
  })

  it('退出自定义排序时恢复记忆的普通排序字段与方向', () => {
    expect(resolveNormalSortSelection({ sort: 'published_at', order: 'asc' }))
      .toEqual({ sort: 'published_at', order: 'asc' })
    expect(resolveNormalSortSelection({ sort: 'title', order: 'desc' }))
      .toEqual({ sort: 'title', order: 'desc' })
  })

  it('记忆字段为空或仍为 sort_order 时回退按更新时间降序', () => {
    expect(resolveNormalSortSelection(null)).toEqual({ sort: 'updated_at', order: 'desc' })
    expect(resolveNormalSortSelection(undefined)).toEqual({ sort: 'updated_at', order: 'desc' })
    expect(resolveNormalSortSelection({ sort: 'sort_order', order: 'asc' }))
      .toEqual({ sort: 'updated_at', order: 'desc' })
    expect(resolveNormalSortSelection({ sort: 'unknown' as never, order: 'asc' }))
      .toEqual({ sort: 'updated_at', order: 'desc' })
  })

  it('方向缺失或非法时回退 desc，但保留合法排序字段', () => {
    expect(resolveNormalSortSelection({ sort: 'created_at' }))
      .toEqual({ sort: 'created_at', order: 'desc' })
    expect(resolveNormalSortSelection({ sort: 'created_at', order: 'bad' as never }))
      .toEqual({ sort: 'created_at', order: 'desc' })
  })
})
