import type { DashboardResponse, FailedJobResponse } from '@aries/api-client'
import { api } from '@/shared/api/client'
import type { Comment } from '@/modules/comments/api/comments'

export type DashboardArticles = DashboardResponse['articles']
export type DashboardComments = DashboardResponse['comments']
export type FailedJob = FailedJobResponse

export interface DashboardData {
  articles: DashboardArticles
  comments: DashboardComments
  recent_pending_comments: Comment[]
  recent_failed_jobs: FailedJob[]
}

export const dashboardApi = {
  /** 聚合仪表盘数据：文章/评论统计、最近待审评论与最近失败任务。 */
  async get() {
    const { data } = await api.get<DashboardData>('/api/admin/dashboard')
    return data
  },

  /** 将指定失败的后台任务重置为 Pending 并立即重新调度（仅 Owner 可执行）。 */
  async retryFailedJob(jobId: number) {
    await api.post(`/api/admin/dashboard/failed-jobs/${jobId}/retry`)
  },

  /** 忽略并删除指定失败的后台任务记录（仅 Owner 可执行）。 */
  async dismissFailedJob(jobId: number) {
    await api.delete(`/api/admin/dashboard/failed-jobs/${jobId}`)
  },
}
