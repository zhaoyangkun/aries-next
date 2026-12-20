import type { Comment } from '@/modules/comments/api/comments'

/** 评论单行允许执行的状态操作键（与后端 CommentStatus::can_transition_to 对齐）。 */
export type CommentRowAction = 'approve' | 'reject' | 'spam' | 'recycle' | 'recover' | 'delete'

/** 判断评论是否为根评论（只有根评论允许置顶）。 */
export function isRootComment(comment: Pick<Comment, 'id' | 'parent_id' | 'root_id'>): boolean {
  return comment.parent_id == null && (comment.root_id == null || comment.root_id === comment.id)
}

/**
 * 按后端状态机返回当前评论可执行的状态变更操作列表。
 * 已审核状态（approved / rejected / spam）之间支持直接纠偏，避免 AI 误判必须绕道回收站。
 */
export function actionsForComment(status: Comment['status']): CommentRowAction[] {
  switch (status) {
    case 'pending':
      return ['approve', 'reject', 'spam']
    case 'approved':
      return ['reject', 'spam', 'recycle']
    case 'rejected':
      return ['approve', 'spam', 'recycle']
    case 'spam':
      return ['approve', 'reject', 'recycle']
    case 'recycled':
      return ['recover', 'delete']
    default:
      return []
  }
}

/** 目标类型中文标签。 */
export function targetTypeLabel(targetType: string): string {
  if (targetType === 'page') return '页面'
  if (targetType === 'link') return '友链'
  return '文章'
}

/** 评论所属目标的可读文案（优先显示真实文章/页面标题，缺失时回退类型 + ID）。 */
export function formatCommentTarget(
  comment: Pick<Comment, 'target_type' | 'target_id' | 'target_title'>,
): string {
  const kind = targetTypeLabel(comment.target_type)
  const title = comment.target_title?.trim()
  return title ? `${kind} · ${title}` : `${kind} #${comment.target_id}`
}

/** 管理端跳转目标编辑/管理页的路由路径。 */
export function commentTargetAdminRoute(
  comment: Pick<Comment, 'target_type' | 'target_id'>,
): string | null {
  if (comment.target_type === 'article') return `/articles/${comment.target_id}`
  if (comment.target_type === 'page') return '/pages'
  if (comment.target_type === 'link') return '/links'
  return null
}

/**
 * 前台直达评论锚点的完整 URL（基于站点设置 `site_url` 拼接）。
 * 必须具备合法的 `http://` 或 `https://` 站点地址，否则返回 null（隐藏入口），
 * 避免相对路径在管理端域名或端口（如 localhost:5173）下错误解析到 Admin SPA。
 */
export function commentPublicAnchorUrl(
  comment: Pick<Comment, 'id' | 'target_type' | 'target_slug'>,
  publicSiteUrl: string | null | undefined,
): string | null {
  const slug = comment.target_slug?.trim()
  const rawBase = publicSiteUrl?.trim()
  if (!slug || !rawBase || !/^https?:\/\//i.test(rawBase)) return null
  const base = rawBase.replace(/\/+$/, '')
  if (comment.target_type === 'article') return `${base}/articles/${slug}#comment-${comment.id}`
  if (comment.target_type === 'page') return `${base}/custom/${slug}#comment-${comment.id}`
  return null
}
