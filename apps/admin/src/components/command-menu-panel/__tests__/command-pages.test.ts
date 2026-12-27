import { describe, expect, it } from 'vitest'

import type { NavGroup, NavItem } from '@/components/app-sidebar/types'
import { navData } from '@/constants/sidebar-data'

import { buildCommandPageGroups, normalizeCommandPath } from '../command-pages'

function collectIcons(groups: NavGroup[]): NonNullable<NavItem['icon']>[] {
  const icons: NonNullable<NavItem['icon']>[] = []
  for (const group of groups) {
    for (const item of group.items) {
      if (item.icon)
        icons.push(item.icon)
      if (item.items) {
        for (const child of item.items) {
          if (child.icon)
            icons.push(child.icon)
        }
      }
    }
  }
  return icons
}

describe('command-pages', () => {
  it('assigns distinct icons across all sidebar navigation items', () => {
    const icons = collectIcons(navData)
    expect(icons.length).toBeGreaterThan(20)
    expect(new Set(icons).size).toBe(icons.length)
  })

  it('groups navigation items by section and promotes settings into its own group', () => {
    const groups = buildCommandPageGroups(navData, () => true)
    expect(groups.map(group => group.title)).toEqual(['工作台', '内容', '系统', '设置'])

    const contentGroup = groups.find(group => group.title === '内容')!
    const allArticles = contentGroup.items.find(item => item.url === '/articles')
    expect(allArticles?.parentTitle).toBe('文章管理')
    expect(allArticles?.tone).toBe('sky')

    const comments = contentGroup.items.find(item => item.url === '/comments')
    expect(comments?.parentTitle).toBe('互动')
    expect(comments?.tone).toBe('emerald')

    const settingsGroup = groups.find(group => group.title === '设置')!
    expect(settingsGroup.items.length).toBe(12)
    expect(settingsGroup.items.every(item => item.parentTitle === undefined)).toBe(true)
  })

  it('filters out unauthorized items and drops empty groups', () => {
    const groups = buildCommandPageGroups(navData, permission => permission === 'profile:manage')
    expect(groups.map(group => group.title)).toEqual(['设置'])
    expect(groups[0].items.map(item => item.url)).toEqual(['/settings/', '/settings/security', '/settings/appearance'])
  })

  it('normalizes trailing slashes when matching active routes', () => {
    expect(normalizeCommandPath('/settings/')).toBe('/settings')
    expect(normalizeCommandPath('/settings')).toBe('/settings')
    expect(normalizeCommandPath('/')).toBe('/')
  })
})
