import type { SubscriberPageResponse } from '@aries/api-client'
import { api } from '@/shared/api/client'

export type Subscriber = SubscriberPageResponse['items'][number]

/** 邮件订阅者管理 API。 */
export const subscribersApi = {
  /** 按状态分页查询订阅者。 */
  async list(params: { page: number, page_size: number, status?: string }) {
    const { data } = await api.get<SubscriberPageResponse>('/api/admin/subscriptions', { params })
    return data
  },
  /** 为隐私请求永久删除订阅者。 */
  async remove(id: number) {
    await api.delete(`/api/admin/subscriptions/${id}`)
  },
}
