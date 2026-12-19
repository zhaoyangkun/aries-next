import type { NavGroup, NavItem } from '@/components/app-sidebar/types'
import type { PermissionName } from '@/modules/auth/api/auth'

/** 命令面板图标底托的语义色调。 */
export type CommandIconTone = 'primary' | 'sky' | 'emerald' | 'amber' | 'indigo' | 'neutral'

export interface CommandPageItem {
  title: string
  url: string
  icon?: NavItem['icon']
  /** 所属父级菜单名称（仅二级页面有值，用于列表副标题与检索）。 */
  parentTitle?: string
  tone: CommandIconTone
  /** 聚合标题、父级与路径的搜索关键词。 */
  searchValue: string
}

export interface CommandPageGroup {
  title: string
  items: CommandPageItem[]
}

const SECTION_TONE_MAP: Record<string, CommandIconTone> = {
  工作台: 'primary',
  内容: 'sky',
  外观与展示: 'emerald',
  互动: 'emerald',
  系统: 'amber',
  设置: 'neutral',
}

function resolveTone(groupTitle: string, parentTitle?: string): CommandIconTone {
  if (parentTitle && SECTION_TONE_MAP[parentTitle])
    return SECTION_TONE_MAP[parentTitle]
  return SECTION_TONE_MAP[groupTitle] ?? 'neutral'
}

/** 规范化路由路径（去除尾部多余斜杠），用于匹配当前激活页面。 */
export function normalizeCommandPath(path: string): string {
  if (!path || path === '/')
    return '/'
  return path.replace(/\/+$/, '')
}

/**
 * 将侧边栏导航树整理为命令面板的分组列表：
 * - 按权限过滤，并排除外部链接；
 * - 保留顶层模块分组，并将含子项的「设置」拆分为独立分组，避免 20+ 页面拍平堆积；
 * - 二级页面保留父级标题以便辨识与搜索。
 */
export function buildCommandPageGroups(
  groups: NavGroup[],
  canAccess: (permission?: PermissionName) => boolean,
): CommandPageGroup[] {
  const result: CommandPageGroup[] = []

  for (const group of groups) {
    const directItems: CommandPageItem[] = []
    const promotedGroups: CommandPageGroup[] = []

    for (const item of group.items) {
      if (item.permission && !canAccess(item.permission))
        continue

      if (item.items) {
        // 「设置」子项数量较多，在命令面板中独立成组以降低扫描成本。
        const shouldPromote = item.title === '设置'
        const targetList: CommandPageItem[] = shouldPromote ? [] : directItems

        for (const child of item.items) {
          if (!child.url || !child.url.startsWith('/'))
            continue
          if (child.permission && !canAccess(child.permission))
            continue

          const tone = resolveTone(shouldPromote ? item.title : group.title, shouldPromote ? undefined : item.title)
          targetList.push({
            title: child.title,
            url: child.url,
            icon: child.icon ?? item.icon,
            parentTitle: shouldPromote ? undefined : item.title,
            tone,
            searchValue: [child.title, item.title, group.title, child.url].join(' '),
          })
        }

        if (shouldPromote && targetList.length > 0) {
          promotedGroups.push({ title: item.title, items: targetList })
        }
      }
      else if (item.url && item.url.startsWith('/')) {
        directItems.push({
          title: item.title,
          url: item.url,
          icon: item.icon,
          tone: resolveTone(group.title),
          searchValue: [item.title, group.title, item.url].join(' '),
        })
      }
    }

    if (directItems.length > 0) {
      result.push({ title: group.title, items: directItems })
    }
    result.push(...promotedGroups)
  }

  return result
}
