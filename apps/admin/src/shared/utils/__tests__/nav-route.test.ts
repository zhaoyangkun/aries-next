import { describe, expect, it } from 'vitest'

import { normalizeAdminPath, resolveNavRoute } from '../nav-route'

describe('normalizeAdminPath', () => {
  it('strips trailing slashes except root', () => {
    expect(normalizeAdminPath('/settings/')).toBe('/settings')
    expect(normalizeAdminPath('/articles///')).toBe('/articles')
    expect(normalizeAdminPath('/')).toBe('/')
    expect(normalizeAdminPath('')).toBe('/')
  })
})

describe('resolveNavRoute', () => {
  it('resolves exact routes with icon and breadcrumbs', () => {
    const resolved = resolveNavRoute('/articles')
    expect(resolved.title).toBe('全部文章')
    expect(resolved.icon).toBeDefined()
    expect(resolved.breadcrumbs).toEqual(['内容', '文章管理', '全部文章'])
  })

  it('normalizes trailing slashes for settings index route', () => {
    const withSlash = resolveNavRoute('/settings/')
    const withoutSlash = resolveNavRoute('/settings')
    expect(withSlash.title).toBe('个人资料')
    expect(withoutSlash.title).toBe('个人资料')
    expect(withSlash.breadcrumbs).toEqual(['系统', '设置', '个人资料'])
    expect(withoutSlash.icon).toBe(withSlash.icon)
  })

  it('inherits parent icon and breadcrumbs on detail/create sub-routes', () => {
    const resolved = resolveNavRoute('/articles/new', '写文章')
    expect(resolved.title).toBe('写文章')
    expect(resolved.icon).toBeDefined()
    expect(resolved.breadcrumbs).toEqual(['内容', '文章管理', '全部文章', '写文章'])
  })

  it('falls back cleanly for unknown paths', () => {
    const resolved = resolveNavRoute('/unknown/path')
    expect(resolved.title).toBe('页面')
    expect(resolved.icon).toBeUndefined()
    expect(resolved.breadcrumbs).toEqual([])
  })
})
