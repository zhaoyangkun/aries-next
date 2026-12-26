import type { AdminSearchResponse } from '@aries/api-client'
import { api } from '@/shared/api/client'

export type AdminSearchItem = AdminSearchResponse['items'][number]

/** 搜索后台内容；调用方负责防抖与空关键词过滤。 */
export async function searchAdminContent(keyword: string, signal?: AbortSignal) {
  const { data } = await api.get<AdminSearchResponse>('/api/admin/search', {
    params: { q: keyword, limit: 20 },
    signal,
  })
  return data.items
}
