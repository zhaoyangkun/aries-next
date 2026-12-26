import type { ContentSuggestionResponse, JobResponse, SuggestionPageResponse } from '@aries/api-client'
import { api } from '@/shared/api/client'

export type ContentSuggestion = ContentSuggestionResponse

/** AI 内链与内容巡检 API。 */
export const contentMaintenanceApi = {
  /** 为指定文章创建 AI 内链任务。 */
  async createInternalLinks(articleId: number) {
    const { data } = await api.post<JobResponse>(`/api/admin/articles/${articleId}/internal-links`)
    return data
  },
  /** 查询单篇文章的建议。 */
  async listArticleSuggestions(articleId: number) {
    const { data } = await api.get<SuggestionPageResponse>(`/api/admin/articles/${articleId}/suggestions`, { params: { page_size: 100 } })
    return data
  },
  /** 查询全局巡检建议。 */
  async listSuggestions(params: { page: number, page_size: number, kind?: string, status?: string }) {
    const { data } = await api.get<SuggestionPageResponse>('/api/admin/content-audits/suggestions', { params })
    return data
  },
  /** 创建单篇或全站巡检任务。 */
  async createAudit(articleId: number | null, includeAi: boolean) {
    const { data } = await api.post<JobResponse>('/api/admin/content-audits', { article_id: articleId, include_ai: includeAi })
    return data
  },
  /** 保存成功后接受建议。 */
  async accept(id: number) {
    const { data } = await api.post<ContentSuggestion>(`/api/admin/suggestions/${id}/accept`)
    return data
  },
  /** 忽略建议。 */
  async dismiss(id: number) {
    const { data } = await api.post<ContentSuggestion>(`/api/admin/suggestions/${id}/dismiss`)
    return data
  },
}
