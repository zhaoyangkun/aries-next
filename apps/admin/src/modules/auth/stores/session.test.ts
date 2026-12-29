import { beforeEach, describe, expect, it, vi } from 'vitest'
import { createPinia, setActivePinia } from 'pinia'

const api = vi.hoisted(() => ({
  session: vi.fn(),
  login: vi.fn(),
  verifyTotpLogin: vi.fn(),
  bootstrap: vi.fn(),
  logout: vi.fn(),
  unauthorized: vi.fn(),
}))

vi.mock('../api/auth', () => ({
  authApi: api,
  getApiError: () => 'request failed',
  isUnauthorized: api.unauthorized,
}))

import { useSessionStore } from './session'

const user = {
  id: 1,
  username: 'owner',
  email: 'owner@example.com',
  display_name: 'Aries Owner',
  avatar_url: null,
  role: 'owner' as const,
  permissions: ['dashboard:view' as const],
}

describe('session store', () => {
  beforeEach(() => {
    setActivePinia(createPinia())
    vi.clearAllMocks()
    api.unauthorized.mockReturnValue(true)
  })

  it('restores an authenticated session after refresh', async () => {
    api.session.mockResolvedValue({ user, expires_at: '2026-08-03T00:00:00Z' })
    const store = useSessionStore()

    await expect(store.restore()).resolves.toBe(true)
    expect(store.user).toEqual(user)
    expect(store.status).toBe('authenticated')
  })

  it('becomes anonymous when session restore fails', async () => {
    api.session.mockRejectedValue(new Error('unauthorized'))
    const store = useSessionStore()

    await expect(store.restore()).resolves.toBe(false)
    expect(store.user).toBeNull()
    expect(store.status).toBe('anonymous')
  })

  it('exposes service unavailability separately from an expired session', async () => {
    api.session.mockRejectedValue(new Error('offline'))
    api.unauthorized.mockReturnValue(false)
    const store = useSessionStore()

    await expect(store.restore()).resolves.toBe(false)
    expect(store.user).toBeNull()
    expect(store.status).toBe('unavailable')
  })

  it('clears local state even when the logout request fails', async () => {
    api.login.mockResolvedValue({ user, expires_at: '2026-08-03T00:00:00Z' })
    api.logout.mockRejectedValue(new Error('offline'))
    const store = useSessionStore()
    await store.login('owner', 'password')

    await expect(store.logout()).rejects.toThrow('offline')
    expect(store.user).toBeNull()
    expect(store.status).toBe('anonymous')
  })

  it('checks permissions from the restored session', async () => {
    api.session.mockResolvedValue({ user, expires_at: '2026-08-03T00:00:00Z' })
    const store = useSessionStore()

    await store.restore()

    expect(store.hasPermission('dashboard:view')).toBe(true)
    expect(store.hasPermission('content:manage')).toBe(false)
  })

  it('handles two-step TOTP challenge and completes login', async () => {
    api.login.mockResolvedValue({
      requires_totp: true,
      challenge_token: 'chal-123',
      challenge_expires_at: '2026-12-27T02:05:00Z',
    })
    api.verifyTotpLogin.mockResolvedValue({
      user,
      expires_at: '2026-12-27T14:00:00Z',
    })
    const store = useSessionStore()

    const step1 = await store.login('owner', 'password')
    expect(step1).toEqual({
      requiresTotp: true,
      challengeToken: 'chal-123',
      challengeExpiresAt: '2026-12-27T02:05:00Z',
    })
    expect(store.isAuthenticated).toBe(false)

    await store.verifyTotpLogin('chal-123', '123456')
    expect(store.isAuthenticated).toBe(true)
    expect(store.user).toEqual(user)
    expect(api.verifyTotpLogin).toHaveBeenCalledWith({
      challenge_token: 'chal-123',
      code: '123456',
    })
  })

  it('passes the captcha token to the login API when provided', async () => {
    api.login.mockResolvedValue({ user, expires_at: '2026-12-27T14:00:00Z' })
    const store = useSessionStore()

    await store.login('owner', 'password', 'captcha-token-1')

    expect(api.login).toHaveBeenCalledWith({
      login: 'owner',
      password: 'password',
      captcha_token: 'captcha-token-1',
    })
  })
})
