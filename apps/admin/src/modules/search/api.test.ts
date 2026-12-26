import { afterEach, describe, expect, it, vi } from 'vitest'
import { api } from '@/shared/api/client'
import { searchAdminContent } from './api'

afterEach(() => vi.restoreAllMocks())

describe('searchAdminContent', () => {
  it('passes keyword, limit and cancellation signal', async () => {
    const get = vi.spyOn(api, 'get').mockResolvedValue({ data: { items: [] } })
    const controller = new AbortController()
    await searchAdminContent('Rust', controller.signal)
    expect(get).toHaveBeenCalledWith('/api/admin/search', {
      params: { q: 'Rust', limit: 20 },
      signal: controller.signal,
    })
  })
})
