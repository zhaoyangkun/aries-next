import type { Component } from 'vue'

import type { NavGroup } from '@/components/app-sidebar/types'
import { navData } from '@/constants/sidebar-data'

/** 单条导航路径解析结果：供顶栏面包屑与多页签栏复用。 */
export interface ResolvedNavRoute {
  title: string
  icon?: Component
  /** 从分组到当前页面的展示路径（例如 `['内容', '文章管理', '全部文章']`） */
  breadcrumbs: string[]
}

interface FlatNavEntry {
  url: string
  title: string
  icon?: Component
  breadcrumbs: string[]
}

interface NavWalkableItem {
  title: string
  url?: string
  icon?: Component
  items?: ReadonlyArray<NavWalkableItem>
}

/**
 * 归一化路径末尾斜杠（根路径 `/` 除外），避免 `/settings/` 与 `/settings` 匹配失败。
 */
export function normalizeAdminPath(path: string): string {
  const trimmed = path.trim()
  if (trimmed.length <= 1) return trimmed || '/'
  return trimmed.replace(/\/+$/, '')
}

function flattenNavGroups(groups: NavGroup[]): FlatNavEntry[] {
  const result: FlatNavEntry[] = []

  const walkItems = (items: ReadonlyArray<NavWalkableItem>, trail: string[]) => {
    for (const item of items) {
      if (item.items && item.items.length > 0) {
        walkItems(item.items, [...trail, item.title])
      }
      else if (item.url) {
        result.push({
          url: normalizeAdminPath(item.url),
          title: item.title,
          icon: item.icon,
          breadcrumbs: [...trail, item.title],
        })
      }
    }
  }

  for (const group of groups) {
    walkItems(group.items, [group.title])
  }
  return result
}

const defaultFlatEntries = flattenNavGroups(navData)

/**
 * 根据当前路由路径解析标题、图标与面包屑层级。
 * 优先精确匹配，其次最长前缀匹配（如 `/articles/new` 继承 `/articles` 的图标与分组）。
 */
export function resolveNavRoute(
  path: string,
  metaTitle?: unknown,
  groups?: NavGroup[],
): ResolvedNavRoute {
  const entries = groups ? flattenNavGroups(groups) : defaultFlatEntries
  const normalized = normalizeAdminPath(path)
  const explicitTitle = typeof metaTitle === 'string' && metaTitle.trim() ? metaTitle.trim() : ''

  const exact = entries.find(entry => entry.url === normalized)
  if (exact) {
    return {
      title: explicitTitle || exact.title,
      icon: exact.icon,
      breadcrumbs: exact.breadcrumbs,
    }
  }

  const prefixCandidates = entries
    .filter(entry => entry.url !== '/dashboard' && normalized.startsWith(`${entry.url}/`))
    .sort((a, b) => b.url.length - a.url.length)

  const parent = prefixCandidates[0]
  if (parent) {
    const leafTitle = explicitTitle || parent.title
    const breadcrumbs =
      explicitTitle && explicitTitle !== parent.title
        ? [...parent.breadcrumbs, explicitTitle]
        : parent.breadcrumbs
    return {
      title: leafTitle,
      icon: parent.icon,
      breadcrumbs,
    }
  }

  return {
    title: explicitTitle || '页面',
    breadcrumbs: explicitTitle ? [explicitTitle] : [],
  }
}
