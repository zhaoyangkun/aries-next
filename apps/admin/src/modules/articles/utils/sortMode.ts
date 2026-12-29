import type { ArticleSort, ArticleSortOrder } from '../api/articles'

export interface SortSelection {
  sort: ArticleSort
  order: ArticleSortOrder
}

const NORMAL_SORTS: readonly ArticleSort[] = ['updated_at', 'created_at', 'published_at', 'title']
const DEFAULT_NORMAL_SORT: SortSelection = { sort: 'updated_at', order: 'desc' }

/**
 * 判断排序字段是否处于自定义拖拽排序模式（按 `sort_order` 升序）。
 */
export function isCustomSortMode(sort: ArticleSort): boolean {
  return sort === 'sort_order'
}

/**
 * 返回进入自定义排序模式的排序参数（固定 `sort_order` 升序）。
 */
export function customSortSelection(): SortSelection {
  return { sort: 'sort_order', order: 'asc' }
}

/**
 * 退出自定义排序模式时恢复的普通排序参数：优先采用记忆的字段与方向，
 * 字段非法或为 `sort_order` 时整体回退 `updated_at` 降序，方向非法时仅回退方向为 `desc`。
 */
export function resolveNormalSortSelection(previous: Partial<SortSelection> | null | undefined): SortSelection {
  if (!previous?.sort || !NORMAL_SORTS.includes(previous.sort)) return { ...DEFAULT_NORMAL_SORT }
  const order: ArticleSortOrder = previous.order === 'asc' || previous.order === 'desc'
    ? previous.order
    : DEFAULT_NORMAL_SORT.order
  return { sort: previous.sort, order }
}
