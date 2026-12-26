import type {
  ArticleCategoryResponse,
  ArticlePageResponse,
  ArticlePreflightResponse,
  ArticleResponse,
  ArticleRevisionResponse,
  ArticleStatusCommand,
  ArticleTagResponse,
} from '@aries/api-client'
import { api } from '@/shared/api/client'

// Response DTO 直接派生自 @aries/api-client（由 docs/openapi.yaml 生成），避免与 Backend 漂移。
export type { ArticleStatusCommand }
export type ArticleStatus = 'draft' | 'scheduled' | 'published' | 'recycled'
export type ArticleCategory = ArticleCategoryResponse
export type ArticleTag = ArticleTagResponse
export type AdminArticle = Omit<ArticleResponse, 'status'> & { status: ArticleStatus }
export type ArticlePage = Omit<ArticlePageResponse, 'items'> & { items: AdminArticle[] }
export type ArticleRevision = ArticleRevisionResponse
export type ArticlePreflight = ArticlePreflightResponse

export interface ArticlePreviewLink {
  id: number
  article_id: number
  label: string
  expires_at: string
  revoked_at: string | null
  access_count: number
  last_accessed_at: string | null
  created_at: string
}

export interface CreatedArticlePreviewLink extends ArticlePreviewLink {
  token: string
  preview_path: string
}

// Query 参数与请求 Payload 暂无对应命名 Schema（sort/order 为内联枚举），保持手写。
export type ArticleSort = 'updated_at' | 'created_at' | 'published_at' | 'title' | 'sort_order'
export type ArticleSortOrder = 'asc' | 'desc'

// 待迁：与 CreateArticleRequest 的差异在于 summary/markdown_source 在编辑器里恒为必填，
// 且 access_password 三态由客户端组装；待 openapi.yaml 补充编辑器视角的 Schema 后再对齐。
export interface CreateArticlePayload {
  title: string
  slug?: string
  summary: string
  markdown_source: string
  category_id?: number | null
  cover_url?: string | null
  seo_keywords?: string[]
  seo_title?: string | null
  seo_description?: string | null
  canonical_url?: string | null
  noindex?: boolean
  // 三态语义：字段缺省表示不改动，显式 null 表示清除，字符串表示设置新密码。
  access_password?: string | null
  allow_comments?: boolean
  is_pinned?: boolean
  tag_ids?: number[]
  // AI 导读：空串按未设置处理，提交 null 清除已保存的导读。
  ai_brief?: string | null
}

export const articlesApi = {
  /** 分页查询文章列表，支持状态/分类/标签/关键字筛选与排序。 */
  async list(params: {
    page: number
    page_size: number
    keyword?: string
    status?: ArticleStatus
    category_id?: number
    tag_id?: number
    sort?: ArticleSort
    order?: ArticleSortOrder
  }) {
    const { data } = await api.get<ArticlePage>('/api/admin/articles', { params })
    return data
  },

  /** 对当前编辑器快照执行发布预检，不保存文章。 */
  async preflight(articleId: number | null, payload: CreateArticlePayload) {
    const { data } = await api.post<ArticlePreflight>('/api/admin/articles/preflight', {
      article_id: articleId,
      ...payload,
    })
    return data
  },

  /** 新建文章；payload 的三态语义见 CreateArticlePayload。 */
  async create(payload: CreateArticlePayload) {
    const { data } = await api.post<AdminArticle>('/api/admin/articles', payload)
    return data
  },

  /** 构造单篇文章的 Markdown 附件下载地址。 */
  buildExportUrl(articleId: number) {
    return `/api/admin/articles/${articleId}/export`
  },

  /** 将所选文章导出为 ZIP Blob；服务端限制每批最多 100 篇。 */
  async exportBatch(articleIds: number[]) {
    const { data } = await api.post<Blob>(
      '/api/admin/articles/export',
      { article_ids: articleIds },
      { responseType: 'blob' },
    )
    return data
  },

  /** 读取单篇文章详情。 */
  async get(articleId: number) {
    const { data } = await api.get<AdminArticle>(`/api/admin/articles/${articleId}`)
    return data
  },

  /** 全量更新文章，携带 expected_version 乐观锁，冲突返回 409。 */
  async update(
    articleId: number,
    payload: CreateArticlePayload & { expected_version: number },
  ) {
    const { data } = await api.put<AdminArticle>(`/api/admin/articles/${articleId}`, payload)
    return data
  },

  /** 列出文章的历史版本。 */
  async listRevisions(articleId: number) {
    const { data } = await api.get<ArticleRevision[]>(
      `/api/admin/articles/${articleId}/revisions`,
    )
    return data
  },

  /** 回滚到指定历史版本（乐观锁），返回恢复后的文章。 */
  async restoreRevision(articleId: number, revisionNo: number, expectedVersion: number) {
    const { data } = await api.post<AdminArticle>(
      `/api/admin/articles/${articleId}/revisions/${revisionNo}/restore`,
      { expected_version: expectedVersion },
    )
    return data
  },

  // 物理删除：仅 recycled 状态的文章允许删除，其余状态 Backend 返回 409。
  async remove(articleId: number) {
    await api.delete(`/api/admin/articles/${articleId}`)
  },

  /**
   * 批量重排文章手动排序值（下锚语义）。ids 为当前可视列表按期望顺序全量提交
   * （典型：排序模式下当前页的完整有序 id）；幂等，重复提交同一列表结果一致。
   */
  async reorder(articleIds: number[]) {
    await api.put('/api/admin/articles/reorder', { article_ids: articleIds })
  },

  // 跨页边界移动一篇文章（排序模式下页首上移/页尾下移，top/bottom 移到所在置顶分组最前/最后）；
  // moved=false 表示文章已在置顶分组边界，位置未变（前端据此提示）。
  async move(articleId: number, direction: 'up' | 'down' | 'top' | 'bottom') {
    const { data } = await api.put<{ moved: boolean }>(`/api/admin/articles/${articleId}/move`, { direction })
    return data.moved
  },

  /** 文章状态流转（发布/下线/回收/还原等）；非法转换 Backend 返回 409。 */
  async changeStatus(
    articleId: number,
    command: ArticleStatusCommand,
    expected_version: number,
  ) {
    const { data } = await api.patch<AdminArticle>(`/api/admin/articles/${articleId}/status`, {
      command,
      expected_version,
    })
    return data
  },

  /** 定时发布（draft / scheduled → scheduled）。 */
  async schedule(articleId: number, scheduledAt: string, expectedVersion: number) {
    const { data } = await api.post<AdminArticle>(`/api/admin/articles/${articleId}/schedule`, {
      scheduled_at: scheduledAt,
      expected_version: expectedVersion,
    })
    return data
  },

  /** 取消定时发布（scheduled → draft）。 */
  async unschedule(articleId: number, expectedVersion: number) {
    const { data } = await api.post<AdminArticle>(`/api/admin/articles/${articleId}/unschedule`, {
      expected_version: expectedVersion,
    })
    return data
  },

  /** 列出文章临时预览分享链接。 */
  async listPreviewLinks(articleId: number) {
    const { data } = await api.get<ArticlePreviewLink[]>(`/api/admin/articles/${articleId}/preview-links`)
    return data
  },

  /** 创建草稿临时预览链接（明文 token 仅返回一次）。 */
  async createPreviewLink(articleId: number, payload: { label?: string; expires_in_hours?: number }) {
    const { data } = await api.post<CreatedArticlePreviewLink>(
      `/api/admin/articles/${articleId}/preview-links`,
      payload,
    )
    return data
  },

  /** 撤销草稿临时预览链接。 */
  async revokePreviewLink(articleId: number, linkId: number) {
    await api.delete(`/api/admin/articles/${articleId}/preview-links/${linkId}`)
  },

  /** Markdown 实时预览：返回 Backend 渲染并 Sanitize 后的 HTML。 */
  async preview(markdown_source: string) {
    const { data } = await api.post<{ rendered_html: string }>('/api/admin/articles/preview', {
      markdown_source,
    })
    return data
  },

  /** 分页查询文章分类（支持 keyword 匹配 name / slug）。 */
  async listCategories(params: { page?: number; page_size?: number; keyword?: string } = {}) {
    const { data } = await api.get<{
      items: ArticleCategory[]
      total: number
      page: number
      page_size: number
    }>('/api/admin/categories', { params })
    return data
  },

  /** 拉取全部文章分类（供筛选下拉、编辑器与导航目标选择器使用，自动翻页避免超过单页上限时截断）。 */
  async listAllCategories() {
    const items: ArticleCategory[] = []
    let page = 1
    while (true) {
      const result = await articlesApi.listCategories({ page, page_size: 100 })
      items.push(...result.items)
      if (items.length >= result.total || result.items.length === 0) break
      page += 1
    }
    return items
  },

  /** 新建分类。 */
  async createCategory(name: string) {
    const { data } = await api.post<ArticleCategory>('/api/admin/categories', { name })
    return data
  },

  /** 更新分类（name/slug）。 */
  async updateCategory(categoryId: number, payload: { name: string; slug?: string }) {
    const { data } = await api.put<ArticleCategory>(
      `/api/admin/categories/${categoryId}`,
      payload,
    )
    return data
  },

  /** 删除分类；存在文章引用时 Backend 拒绝。 */
  async deleteCategory(categoryId: number) {
    await api.delete(`/api/admin/categories/${categoryId}`)
  },

  /** 分页查询标签（支持 keyword 匹配 name / slug）。 */
  async listTags(params: { page?: number; page_size?: number; keyword?: string } = {}) {
    const { data } = await api.get<{
      items: ArticleTag[]
      total: number
      page: number
      page_size: number
    }>('/api/admin/tags', { params })
    return data
  },

  /** 拉取全部标签（供筛选下拉与编辑器选择，自动翻页避免截断）。 */
  async listAllTags() {
    const items: ArticleTag[] = []
    let page = 1
    while (true) {
      const result = await articlesApi.listTags({ page, page_size: 100 })
      items.push(...result.items)
      if (items.length >= result.total || result.items.length === 0) break
      page += 1
    }
    return items
  },

  /** 新建标签。 */
  async createTag(name: string) {
    const { data } = await api.post<ArticleTag>('/api/admin/tags', { name })
    return data
  },

  /** 更新标签（name/slug）。 */
  async updateTag(tagId: number, payload: { name: string; slug?: string }) {
    const { data } = await api.put<ArticleTag>(`/api/admin/tags/${tagId}`, payload)
    return data
  },

  /** 删除标签。 */
  async deleteTag(tagId: number) {
    await api.delete(`/api/admin/tags/${tagId}`)
  },
}
