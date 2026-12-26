import type { HomepageSectionResponse } from '@aries/api-client'
import { api } from '@/shared/api/client'

export type HomepageSection = HomepageSectionResponse
export type HomepageSectionKind = 'manual_articles' | 'latest_articles' | 'category_articles'
export interface HomepageSectionPayload {
  kind: HomepageSectionKind
  title: string
  subtitle: string
  article_ids: number[]
  category_id: number | null
  item_count: number
  enabled: boolean
}

/** 首页策划区块管理 API。 */
export const homepageApi = {
  /** 按当前策划顺序列出区块。 */
  async list() {
    const { data } = await api.get<HomepageSection[]>('/api/admin/homepage-sections')
    return data
  },
  /** 创建区块。 */
  async create(payload: HomepageSectionPayload) {
    const { data } = await api.post<HomepageSection>('/api/admin/homepage-sections', payload)
    return data
  },
  /** 完整更新区块。 */
  async update(id: number, payload: HomepageSectionPayload) {
    const { data } = await api.put<HomepageSection>(`/api/admin/homepage-sections/${id}`, payload)
    return data
  },
  /** 删除区块。 */
  async remove(id: number) {
    await api.delete(`/api/admin/homepage-sections/${id}`)
  },
  /** 提交完整的区块排序。 */
  async reorder(ids: number[]) {
    await api.put('/api/admin/homepage-sections/order', { section_ids: ids })
  },
}
