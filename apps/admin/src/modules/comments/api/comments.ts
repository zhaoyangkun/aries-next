import type {
  AdminCommentPreviewResponse,
  BatchCommentActionResponse,
  CommentPageResponse,
  CommentResponse,
  CommentStatus,
  CommentStatusCountsResponse,
  CommentTargetType,
  PurgeCommentsResponse,
} from '@aries/api-client'
import { api } from '@/shared/api/client'

// Response DTO 直接派生自 @aries/api-client（由 docs/openapi.yaml 生成）。
export type { CommentStatus, CommentTargetType }
/** AI 审核风险结论（可空）：开启「评论自动审核」后由 Backend 在提交时写入。 */
export type CommentAiRisk = 'safe' | 'suspicious' | 'spam'
/** Admin 端评论 DTO：含访客 Email（审核判断依据）、目标标题与父评论上下文，Public API 永不返回敏感字段。 */
export type Comment = CommentResponse
export type CommentPage = CommentPageResponse
export type CommentStatusCounts = CommentStatusCountsResponse
export type BatchCommentAction = BatchCommentActionResponse
export type PurgeCommentsResult = PurgeCommentsResponse
export type AdminCommentPreview = AdminCommentPreviewResponse

export const commentsApi = {
  /** 分页查询评论，支持状态/目标类型/目标 ID/AI 风险/关键字筛选，并同步返回各状态计数。 */
  async list(params: {
    page: number
    page_size: number
    status?: CommentStatus
    target_type?: CommentTargetType
    target_id?: number
    ai_risk?: CommentAiRisk
    keyword?: string
  }) {
    const { data } = await api.get<CommentPage>('/api/admin/comments', { params })
    return data
  },

  /** 读取单条评论详情（Admin 视图含访客 Email 与父评论上下文）。 */
  async get(commentId: number) {
    const { data } = await api.get<Comment>(`/api/admin/comments/${commentId}`)
    return data
  },

  /** 审核操作：状态变更遵循 core 状态机（支持误判直转），非法转换 Backend 返回 409。 */
  async changeStatus(commentId: number, status: CommentStatus, reason?: string) {
    const { data } = await api.patch<Comment>(`/api/admin/comments/${commentId}/status`, {
      status,
      reason: reason || undefined,
    })
    return data
  },

  /** 置顶/取消置顶根评论（子回复由 Backend 返回 400）。 */
  async pin(commentId: number, isPinned: boolean) {
    const { data } = await api.patch<Comment>(`/api/admin/comments/${commentId}/pin`, {
      is_pinned: isPinned,
    })
    return data
  },

  /** 管理员回复：Markdown 渲染 + Sanitize 后返回 approved 评论；可选同时审核通过待审原评论。 */
  async reply(commentId: number, content_markdown: string, approveParent = false) {
    const { data } = await api.post<Comment>(`/api/admin/comments/${commentId}/reply`, {
      content_markdown,
      ...(approveParent ? { approve_parent: true } : {}),
    })
    return data
  },

  /** 管理员回复 Markdown 实时预览（走后端同源渲染与消毒管线）。 */
  async preview(content: string) {
    const { data } = await api.post<AdminCommentPreview>('/api/admin/comments/preview', {
      content,
    })
    return data
  },

  /** 批量变更评论状态（单次最多 100 条；状态不合法的条目由 Backend 计入 skipped）。 */
  async batchChangeStatus(ids: number[], status: CommentStatus, reason?: string) {
    const { data } = await api.post<BatchCommentAction>('/api/admin/comments/batch-status', {
      ids,
      status,
      reason: reason || undefined,
    })
    return data
  },

  /** 批量永久删除回收站评论（仅 recycled 条目生效，其余计入 skipped）。 */
  async batchDelete(ids: number[]) {
    const { data } = await api.post<BatchCommentAction>('/api/admin/comments/batch-delete', {
      ids,
    })
    return data
  },

  /** 一键清空垃圾评论或回收站。 */
  async purge(status: 'spam' | 'recycled') {
    const { data } = await api.post<PurgeCommentsResult>('/api/admin/comments/purge', {
      status,
    })
    return data
  },

  /** 物理删除：仅 recycled 状态允许，其余 Backend 返回 409。 */
  async remove(commentId: number) {
    await api.delete(`/api/admin/comments/${commentId}`)
  },
}
