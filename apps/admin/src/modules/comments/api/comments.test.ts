import { afterEach, describe, expect, it, vi } from 'vitest'
import { api } from '@/shared/api/client'
import { commentsApi, type Comment, type CommentStatusCounts } from './comments'

const counts: CommentStatusCounts = {
  all: 4,
  pending: 1,
  approved: 2,
  rejected: 0,
  spam: 1,
  recycled: 0,
}

const comment: Comment = {
  id: 1,
  target_type: 'article',
  target_id: 42,
  target_title: 'Hello World',
  target_slug: 'hello-world',
  root_id: 1,
  parent_id: null,
  parent_author_name: null,
  parent_content_snippet: null,
  author_name: 'Alice',
  author_email: 'alice@example.com',
  avatar_url: 'https://cravatar.cn/avatar/abc?d=retro',
  author_url: 'https://alice.example.com',
  content_markdown: '**hello**',
  content_html: '<p><strong>hello</strong></p>',
  status: 'pending',
  is_admin_reply: false,
  is_pinned: false,
  like_count: 3,
  moderation_reason: null,
  ai_risk: 'safe',
  ai_reason: 'looks fine',
  ai_confidence: 0.98,
  moderated_at: null,
  created_at: '2026-09-06T12:00:00Z',
  updated_at: '2026-09-06T12:00:00Z',
}

afterEach(() => {
  vi.restoreAllMocks()
})

describe('commentsApi', () => {
  it('lists comments with filters, ai_risk, pagination, and status counts', async () => {
    const get = vi.spyOn(api, 'get').mockResolvedValue({
      data: { items: [comment], total: 1, page: 2, page_size: 50, counts },
    })

    const result = await commentsApi.list({
      page: 2,
      page_size: 50,
      status: 'pending',
      target_type: 'article',
      target_id: 42,
      ai_risk: 'safe',
      keyword: 'hello',
    })

    expect(result.items).toEqual([comment])
    expect(result.total).toBe(1)
    expect(result.counts).toEqual(counts)
    expect(get).toHaveBeenCalledWith('/api/admin/comments', {
      params: {
        page: 2,
        page_size: 50,
        status: 'pending',
        target_type: 'article',
        target_id: 42,
        ai_risk: 'safe',
        keyword: 'hello',
      },
    })
  })

  it('loads a single comment by id', async () => {
    const get = vi.spyOn(api, 'get').mockResolvedValue({ data: comment })

    const result = await commentsApi.get(1)

    expect(result).toEqual(comment)
    expect(get).toHaveBeenCalledWith('/api/admin/comments/1')
  })

  it('changes status with a moderation reason', async () => {
    const patch = vi
      .spyOn(api, 'patch')
      .mockResolvedValue({ data: { ...comment, status: 'rejected', moderation_reason: 'spam link' } })

    const result = await commentsApi.changeStatus(1, 'rejected', 'spam link')

    expect(result.status).toBe('rejected')
    expect(result.moderation_reason).toBe('spam link')
    expect(patch).toHaveBeenCalledWith('/api/admin/comments/1/status', {
      status: 'rejected',
      reason: 'spam link',
    })
  })

  it('omits the reason when it is empty', async () => {
    const patch = vi
      .spyOn(api, 'patch')
      .mockResolvedValue({ data: { ...comment, status: 'approved' } })

    await commentsApi.changeStatus(1, 'approved')

    expect(patch).toHaveBeenCalledWith('/api/admin/comments/1/status', {
      status: 'approved',
      reason: undefined,
    })
  })

  it('toggles comment pinned status', async () => {
    const patch = vi
      .spyOn(api, 'patch')
      .mockResolvedValue({ data: { ...comment, is_pinned: true } })

    const result = await commentsApi.pin(1, true)

    expect(result.is_pinned).toBe(true)
    expect(patch).toHaveBeenCalledWith('/api/admin/comments/1/pin', { is_pinned: true })
  })

  it('posts an admin reply with optional approve_parent flag', async () => {
    const post = vi.spyOn(api, 'post').mockResolvedValue({
      data: { ...comment, is_admin_reply: true, status: 'approved' },
    })

    const result = await commentsApi.reply(1, '**thanks**', true)

    expect(result.is_admin_reply).toBe(true)
    expect(post).toHaveBeenCalledWith('/api/admin/comments/1/reply', {
      content_markdown: '**thanks**',
      approve_parent: true,
    })
  })

  it('previews admin reply markdown', async () => {
    const post = vi.spyOn(api, 'post').mockResolvedValue({ data: { html: '<p>hi</p>' } })

    const result = await commentsApi.preview('hi')

    expect(result.html).toBe('<p>hi</p>')
    expect(post).toHaveBeenCalledWith('/api/admin/comments/preview', { content: 'hi' })
  })

  it('batch updates, batch deletes, and purges comments', async () => {
    const post = vi.spyOn(api, 'post')
      .mockResolvedValueOnce({ data: { affected: 2, skipped: 1 } })
      .mockResolvedValueOnce({ data: { affected: 2, skipped: 0 } })
      .mockResolvedValueOnce({ data: { deleted: 5 } })

    const batchStatus = await commentsApi.batchChangeStatus([1, 2, 3], 'approved', 'ok')
    expect(batchStatus).toEqual({ affected: 2, skipped: 1 })
    expect(post).toHaveBeenNthCalledWith(1, '/api/admin/comments/batch-status', {
      ids: [1, 2, 3],
      status: 'approved',
      reason: 'ok',
    })

    const batchDel = await commentsApi.batchDelete([4, 5])
    expect(batchDel).toEqual({ affected: 2, skipped: 0 })
    expect(post).toHaveBeenNthCalledWith(2, '/api/admin/comments/batch-delete', { ids: [4, 5] })

    const purged = await commentsApi.purge('spam')
    expect(purged).toEqual({ deleted: 5 })
    expect(post).toHaveBeenNthCalledWith(3, '/api/admin/comments/purge', { status: 'spam' })
  })

  it('deletes a comment without returning data', async () => {
    const del = vi.spyOn(api, 'delete').mockResolvedValue({ data: undefined })

    await expect(commentsApi.remove(1)).resolves.toBeUndefined()
    expect(del).toHaveBeenCalledWith('/api/admin/comments/1')
  })
})
