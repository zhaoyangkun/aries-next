import { afterEach, describe, expect, it, vi } from 'vitest'
import { api } from '@/shared/api/client'
import { jobsApi } from './api'

afterEach(() => vi.restoreAllMocks())

describe('jobsApi', () => {
  it('loads filtered pages without exposing a payload field', async () => {
    const get = vi.spyOn(api, 'get').mockResolvedValue({ data: { items: [], total: 0, page: 1, page_size: 20 } })
    await jobsApi.list({ page: 1, page_size: 20, kind: 'article_embed', status: 'failed' })
    expect(get).toHaveBeenCalledWith('/api/admin/jobs', {
      params: { page: 1, page_size: 20, kind: 'article_embed', status: 'failed' },
    })
  })

  it('retries and dismisses failed jobs', async () => {
    const post = vi.spyOn(api, 'post').mockResolvedValue({ data: null })
    const del = vi.spyOn(api, 'delete').mockResolvedValue({ data: null })
    await jobsApi.retry(8)
    await jobsApi.dismiss(8)
    expect(post).toHaveBeenCalledWith('/api/admin/jobs/8/retry')
    expect(del).toHaveBeenCalledWith('/api/admin/jobs/8')
  })
})
