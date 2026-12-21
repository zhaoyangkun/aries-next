import { api } from '@/shared/api/client'

export type LinkStatus = 'pending' | 'active' | 'inactive' | 'rejected'
export type LinkHealthStatus = 'unknown' | 'healthy' | 'unreachable'

export interface Link {
  id: number
  category_id: number | null
  title: string
  url: string
  icon_url: string | null
  feed_url?: string | null
  owner_email?: string | null
  description: string
  status: LinkStatus
  health_status?: LinkHealthStatus
  last_http_status?: number | null
  last_checked_at?: string | null
  sort_order: number
  created_at: string
  updated_at: string
}

export interface LinkPage {
  items: Link[]
  total: number
  page: number
  page_size: number
}

export interface UpsertLinkPayload {
  category_id?: number | null
  title: string
  url: string
  icon_url?: string | null
  feed_url?: string | null
  owner_email?: string | null
  description?: string
  status?: LinkStatus
  sort_order?: number
}

// 友链分类复用 categories 表（kind = link）。
export interface LinkCategory {
  id: number
  parent_id: number | null
  kind: string
  name: string
  slug: string
  description: string
}

export const linksApi = {
  /** 分页查询友链，支持状态/分类/关键字筛选。 */
  async list(params: {
    page: number
    page_size: number
    status?: LinkStatus
    category_id?: number
    keyword?: string
  }) {
    const { data } = await api.get<LinkPage>('/api/admin/links', { params })
    return data
  },

  /** 读取单个友链详情。 */
  async get(linkId: number) {
    const { data } = await api.get<Link>(`/api/admin/links/${linkId}`)
    return data
  },

  // URL 仅允许 http/https，Backend 会二次校验。
  async create(payload: UpsertLinkPayload) {
    const { data } = await api.post<Link>('/api/admin/links', payload)
    return data
  },

  /** 更新友链。 */
  async update(linkId: number, payload: UpsertLinkPayload) {
    const { data } = await api.put<Link>(`/api/admin/links/${linkId}`, payload)
    return data
  },

  /** 删除友链。 */
  async remove(linkId: number) {
    await api.delete(`/api/admin/links/${linkId}`)
  },

  /** 手动入队活跃友链探活任务。 */
  async triggerHealthCheck() {
    await api.post('/api/admin/links/health-check')
  },

  /** 手动入队友链朋友圈 RSS 同步任务。 */
  async triggerFeedSync() {
    await api.post('/api/admin/links/sync-feeds')
  },

  /** 分页查询友链分类列表（复用 categories 表 kind=link）。 */
  async listCategories(params: { page?: number, page_size?: number, keyword?: string } = {}) {
    const { data } = await api.get<{
      items: LinkCategory[]
      total: number
      page: number
      page_size: number
    }>('/api/admin/links/categories', { params })
    return data
  },

  /** 拉取全部友链分类（供筛选与表单下拉使用，自动翻页避免截断）。 */
  async listAllCategories() {
    const items: LinkCategory[] = []
    let page = 1
    while (true) {
      const result = await linksApi.listCategories({ page, page_size: 100 })
      items.push(...result.items)
      if (items.length >= result.total || result.items.length === 0) break
      page += 1
    }
    return items
  },

  /** 新建友链分类。 */
  async createCategory(payload: { name: string, slug?: string }) {
    const { data } = await api.post<LinkCategory>('/api/admin/links/categories', payload)
    return data
  },

  /** 更新友链分类。 */
  async updateCategory(categoryId: number, payload: { name: string, slug?: string }) {
    const { data } = await api.put<LinkCategory>(`/api/admin/links/categories/${categoryId}`, payload)
    return data
  },

  /** 删除友链分类。 */
  async removeCategory(categoryId: number) {
    await api.delete(`/api/admin/links/categories/${categoryId}`)
  },
}
