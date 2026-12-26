import type { JobPageResponse, JobResponse } from '@aries/api-client'
import { api } from '@/shared/api/client'

export type BackgroundJob = JobResponse

/** 后台任务中心 API。 */
export const jobsApi = {
  /** 按类型和状态分页查询任务。 */
  async list(params: { page: number, page_size: number, kind?: string, status?: string }) {
    const { data } = await api.get<JobPageResponse>('/api/admin/jobs', { params })
    return data
  },
  /** 查询单个任务状态。 */
  async get(jobId: number) {
    const { data } = await api.get<BackgroundJob>(`/api/admin/jobs/${jobId}`)
    return data
  },
  /** 重试一个失败任务。 */
  async retry(jobId: number) {
    await api.post(`/api/admin/jobs/${jobId}/retry`)
  },
  /** 忽略并删除一个失败任务。 */
  async dismiss(jobId: number) {
    await api.delete(`/api/admin/jobs/${jobId}`)
  },
}
