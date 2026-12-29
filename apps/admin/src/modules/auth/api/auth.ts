import { api } from '@/shared/api/client'

export { getApiError, isUnauthorized } from '@/shared/api/client'

export interface AuthUser {
  id: number
  username: string
  email: string
  display_name: string
  avatar_url: string | null
  role: 'owner' | 'editor' | 'moderator'
  permissions: PermissionName[]
}

export type PermissionName =
  | 'dashboard:view'
  | 'content:manage'
  | 'comments:moderate'
  | 'users:manage'
  | 'settings:manage'
  | 'profile:manage'

export interface SessionResponse {
  user: AuthUser
  expires_at: string
}

export interface LoginResponse {
  requires_totp: boolean
  user?: AuthUser
  expires_at?: string
  challenge_token?: string
  challenge_expires_at?: string
}

export type PatScope =
  | 'content:manage'
  | 'media:upload'
  | 'dashboard:view'
  | 'comments:moderate'
  | 'settings:manage'

export interface PersonalAccessTokenItem {
  id: number
  name: string
  token_prefix: string
  scopes: PatScope[]
  expires_at: string | null
  last_used_at: string | null
  revoked_at: string | null
  created_at: string
}

export interface CreatePatResponse {
  token: string
  item: PersonalAccessTokenItem
}

export interface TotpStatusResponse {
  enabled: boolean
  verified_at: string | null
  recovery_codes_remaining: number
}

export interface TotpSetupResponse {
  secret: string
  otpauth_uri: string
  issuer: string
  account: string
}

export interface TotpEnableResponse {
  enabled: boolean
  recovery_codes: string[]
}

export const authApi = {
  /** 一次性初始化：凭 BOOTSTRAP_SECRET 创建首个 Owner 并建立 Session。 */
  async bootstrap(payload: {
    bootstrap_secret: string
    username: string
    email: string
    display_name: string
    password: string
  }) {
    const { data } = await api.post<SessionResponse>('/api/admin/bootstrap', payload)
    return data
  },

  /** 查询系统是否已完成初始化（决定登录页展示登录还是初始化入口）。 */
  async bootstrapStatus() {
    const { data } = await api.get<{ initialized: boolean }>('/api/admin/bootstrap/status')
    return data
  },

  /** 登录：未开启 2FA 时直接签发 Session；开启 2FA 时返回短期挑战令牌；启用 login Captcha 时需带 captcha_token。 */
  async login(payload: { login: string; password: string; captcha_token?: string }) {
    const { data } = await api.post<LoginResponse>('/api/admin/auth/login', payload)
    return data
  },

  /** 登录第二步：提交 TOTP 6 位动态码或一次性恢复码完成登录。 */
  async verifyTotpLogin(payload: { challenge_token: string; code: string }) {
    const { data } = await api.post<SessionResponse>('/api/admin/auth/login/totp', payload)
    return data
  },

  /** 登出并撤销当前 Session。 */
  async logout() {
    await api.post('/api/admin/auth/logout')
  },

  /** 恢复会话：App 启动时校验 Cookie 中的 Session 是否仍然有效。 */
  async session() {
    const { data } = await api.get<SessionResponse>('/api/admin/auth/session')
    return data
  },

  /** 请求发送密码重置邮件。 */
  async forgotPassword(email: string) {
    const { data } = await api.post<{ message: string }>('/api/admin/auth/password/forgot', { email })
    return data
  },

  /** 凭重置 Token 设置新密码；成功后 Backend 撤销该用户全部 Session。 */
  async resetPassword(token: string, password: string) {
    await api.post('/api/admin/auth/password/reset', { token, password })
  },

  /** 读取当前用户资料。 */
  async getProfile() {
    const { data } = await api.get<AuthUser>('/api/admin/profile')
    return data
  },

  /** 更新当前用户资料（email/display_name/avatar_url）。 */
  async updateProfile(payload: { email: string; display_name: string; avatar_url: string | null }) {
    const { data } = await api.put<AuthUser>('/api/admin/profile', payload)
    return data
  },

  /** 修改密码：需提供当前密码；成功后 Backend 撤销该用户全部 Session。 */
  async updatePassword(current_password: string, new_password: string) {
    await api.put('/api/admin/profile/password', { current_password, new_password })
  },
}

/** 个人访问令牌（PAT）管理 API（仅浏览器 Session Cookie 可调用）。 */
export const tokensApi = {
  /** 列出当前用户的全部 PAT。 */
  async list() {
    const { data } = await api.get<PersonalAccessTokenItem[]>('/api/admin/tokens')
    return data
  },

  /** 创建 PAT；原始明文仅返回一次。 */
  async create(payload: { name: string; scopes: PatScope[]; expires_in_days: number | null }) {
    const { data } = await api.post<CreatePatResponse>('/api/admin/tokens', payload)
    return data
  },

  /** 吊销指定 PAT。 */
  async revoke(id: number) {
    await api.delete(`/api/admin/tokens/${id}`)
  },
}

/** TOTP 双因素认证（2FA）管理 API（仅浏览器 Session Cookie 可调用）。 */
export const totpApi = {
  /** 查询当前用户 2FA 启用状态与剩余恢复码数量。 */
  async status() {
    const { data } = await api.get<TotpStatusResponse>('/api/admin/profile/totp')
    return data
  },

  /** 校验当前密码并生成待绑定的 Base32 密钥与 otpauth URI。 */
  async setup(current_password: string) {
    const { data } = await api.post<TotpSetupResponse>('/api/admin/profile/totp/setup', {
      current_password,
    })
    return data
  },

  /** 提交 6 位动态码确认启用 2FA，并返回一次性 8 枚恢复码。 */
  async verify(code: string) {
    const { data } = await api.post<TotpEnableResponse>('/api/admin/profile/totp/verify', { code })
    return data
  },

  /** 校验密码与动态码/恢复码后禁用 2FA。 */
  async disable(current_password: string, code: string) {
    await api.post('/api/admin/profile/totp/disable', { current_password, code })
  },

  /** 校验密码与动态码后重置全部 8 枚恢复码。 */
  async regenerateRecoveryCodes(current_password: string, code: string) {
    const { data } = await api.post<{ recovery_codes: string[] }>(
      '/api/admin/profile/totp/recovery-codes',
      { current_password, code },
    )
    return data
  },
}
