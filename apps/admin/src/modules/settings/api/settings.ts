import { api } from '@/shared/api/client'

export type CommentPolicySetting = 'closed' | 'moderated' | 'auto_approve'

export interface SiteSettings {
  site_name: string
  site_description: string
  site_url: string
  logo_url: string
  icp_text: string
  police_text: string
  default_cover_url: string
  page_size_index: number
  page_size_archive: number
  page_size_search: number
  comment_policy: CommentPolicySetting
  comments_per_page: number
  rss_full_text: boolean
  outdated_notice_days: number
  license_text: string
  license_url: string
  article_revision_limit: number
  updated_at: string
}

export type UpdateSiteSettingsPayload = Omit<SiteSettings, 'updated_at'>

// 站点基础信息沿用独立的 /api/admin/site-settings 端点（不在 setting_groups 三组之内）。
export const siteSettingsApi = {
  /** 读取站点基础信息（独立于 setting_groups 的端点）。 */
  async get() {
    const { data } = await api.get<SiteSettings>('/api/admin/site-settings')
    return data
  },

  /** 全量更新站点基础信息（ICP 备案号、网安备号、评论策略、分页大小等）。 */
  async update(payload: UpdateSiteSettingsPayload) {
    const { data } = await api.put<SiteSettings>('/api/admin/site-settings', payload)
    return data
  },
}

export type SettingGroupName =
  | 'appearance'
  | 'email'
  | 'integrations'
  | 'ai'
  | 'social'
  | 'subscription'
  | 'media'
  | 'backup'

export interface MediaProcessingSettings {
  strip_exif: boolean
  auto_webp: boolean
  jpeg_quality: number
  max_width: number | null
  pregenerate_thumbnails: boolean
  thumbnail_widths: number[]
}

export interface BackupSettingsView {
  schedule_enabled: boolean
  schedule_interval_hours: number
  schedule_hour_utc: number
  retention_count: number
  s3_enabled: boolean
  s3_endpoint: string | null
  s3_bucket: string | null
  s3_region: string
  s3_prefix: string
  s3_access_key: string | null
  s3_secret_key_set: boolean
  s3_path_style: boolean
  s3_retention_count: number
}

export interface BackupSettingsUpdate {
  schedule_enabled?: boolean
  schedule_interval_hours?: number
  schedule_hour_utc?: number
  retention_count?: number
  s3_enabled?: boolean
  s3_endpoint?: string | null
  s3_bucket?: string | null
  s3_region?: string
  s3_prefix?: string
  s3_access_key?: string | null
  s3_secret_key?: string | null
  s3_path_style?: boolean
  s3_retention_count?: number
}

export type ColorSchemePreference = 'system' | 'light' | 'dark'
export type ListDensity = 'comfortable' | 'compact'
export type CodeHighlightTheme = 'github' | 'vitesse' | 'atom' | 'catppuccin' | 'solarized' | 'rose_pine' | 'ayu' | 'material'
export type AssistantAvatarPreset = 'bubu' | 'cat' | 'robot' | 'sparkle'

export interface MusicTrackSetting {
  title: string
  artist: string | null
  url: string
  cover_url: string | null
}

export interface MusicPlayerSettings {
  enabled: boolean
  default_expanded: boolean
  tracks: MusicTrackSetting[]
}

export interface AssistantSettings {
  enabled: boolean
  name: string
  subtitle: string | null
  greeting: string
  avatar_preset: AssistantAvatarPreset
  avatar_url: string | null
  ai_qa_enabled: boolean
}

// 与 backend/core/src/settings.rs 的结构化字段一一对应；Optional 字段允许 jsonb 缺省。
export interface AppearanceSettings {
  logo_url: string | null
  favicon_url: string | null
  color_scheme: ColorSchemePreference | null
  list_density: ListDensity | null
  code_theme: CodeHighlightTheme | null
  code_theme_always_dark: boolean
  music_player?: MusicPlayerSettings
  assistant?: AssistantSettings
}

// 邮件设置的读取视图：smtp_password 永不回读，只回是否已设置。
export interface EmailSettingsView {
  enabled: boolean
  smtp_host: string | null
  smtp_port: number | null
  smtp_username: string | null
  smtp_password_set: boolean
  from_address: string | null
  from_name: string | null
}

// 邮件设置更新入参：smtp_password 三态——缺省/null 保持不变，空串清除，非空更新。
export interface EmailSettingsUpdate {
  enabled: boolean
  smtp_host: string | null
  smtp_port: number | null
  smtp_username: string | null
  smtp_password?: string | null
  from_address: string | null
  from_name: string | null
}

export type AnalyticsProvider = 'ga4' | 'umami' | 'plausible'
export type CaptchaProvider = 'none' | 'slider' | 'turnstile' | 'altcha'

export interface IntegrationSettings {
  analytics_provider?: AnalyticsProvider | null
  analytics_id: string | null
  analytics_script_url?: string | null
  site_verification_token: string | null
  captcha_provider?: CaptchaProvider | null
  turnstile_site_key?: string | null
  turnstile_secret_key?: string | null
  turnstile_secret_key_set?: boolean
  captcha_scopes?: string[]
  honeypot_enabled?: boolean
  min_submit_seconds?: number
  comment_max_links?: number | null
  spam_keywords?: string[]
  spam_domains?: string[]
}

// 社交链接：公开端 footer 展示的外部站点链接；全量覆盖更新，展示顺序即数组顺序。
export type SocialIconKey =
  | 'github'
  | 'gitee'
  | 'gitlab'
  | 'weibo'
  | 'zhihu'
  | 'x'
  | 'bilibili'
  | 'wechat'
  | 'qq'
  | 'telegram'
  | 'link'

export interface SocialLink {
  name: string
  url: string
  icon: SocialIconKey | (string & {})
}

export interface SocialSettings {
  links: SocialLink[]
}

export interface SubscriptionSettings {
  enabled: boolean
  notify_on_publish: boolean
}

// AI Provider 协议：anthropic 时 base_url 可省略（Backend 默认 https://api.anthropic.com）。
export type AiProtocol = 'openai' | 'anthropic'

// AI 功能开关：editor_assist 控制 rewrite/summary/metadata/tags/brief，comment_moderation 控制评论自动审核，
// smart_search 控制相关文章推荐与站内 AI 问答（依赖 Embedding 配置）。
export interface AiFeatureToggles {
  editor_assist: boolean
  comment_moderation: boolean
  smart_search: boolean
  editor_internal_links: boolean
  content_audit: boolean
}

// AI 评论审核命中高置信垃圾后的处置策略
export type CommentModerationAction = 'mark_spam' | 'auto_reject' | 'block'

// AI 设置的读取视图：api_key 永不回读，只回是否已设置；embedding 字段非 secret，正常回传。
export interface AiSettingsView {
  enabled: boolean
  protocol: AiProtocol
  base_url: string | null
  model: string | null
  api_key_set: boolean
  features: AiFeatureToggles
  comment_moderation_action?: CommentModerationAction
  embedding_base_url: string | null
  embedding_model: string | null
}

// AI 设置更新入参：api_key 三态——缺省/null 保持不变，空串清除，非空更新；
// embedding_base_url / embedding_model 语义同 base_url：省略或 null 保持不变。
export interface AiSettingsUpdate {
  enabled: boolean
  protocol: AiProtocol
  base_url: string | null
  model: string | null
  api_key?: string | null
  features: AiFeatureToggles
  comment_moderation_action?: CommentModerationAction
  embedding_base_url?: string | null
  embedding_model?: string | null
}

export interface SettingGroupResponse<T> {
  group: SettingGroupName
  version: number
  updated_at: string
  settings: T
}

// 邮件投递记录：@aries/api-client 尚未再生成，先按契约在本地定义。
export type EmailDeliveryStatus = 'pending' | 'sent' | 'failed' | 'bounced'

export interface EmailDelivery {
  id: number
  comment_id: number | null
  recipient_email: string
  subject: string
  template: string
  status: EmailDeliveryStatus
  attempts: number
  max_attempts: number
  last_error: string | null
  created_at: string
  updated_at: string
}

export interface EmailDeliveryListParams {
  page: number
  page_size: number
  status?: EmailDeliveryStatus
}

export interface EmailDeliveryListResponse {
  items: EmailDelivery[]
  total: number
  page: number
  page_size: number
}

// 测试邮件：成功仅回 status，失败时错误结构走统一 ApiErrorResponse（见 shared/api/client）。
export interface EmailTestResponse {
  status: 'sent'
}

// 邮件投递（测试发信 + 投递记录查询，仅 owner 可用）。
export const emailDeliveryApi = {
  /** 发送测试邮件；失败时错误结构走统一 ApiErrorResponse。 */
  async sendTest(recipient: string) {
    const { data } = await api.post<EmailTestResponse>('/api/admin/settings/email/test', { recipient })
    return data
  },

  /** 分页查询邮件投递记录（测试发信 + 评论通知的投递审计，仅 owner 可用）。 */
  async list(params: EmailDeliveryListParams) {
    const { data } = await api.get<EmailDeliveryListResponse>('/api/admin/email-deliveries', { params })
    return data
  },
}

// 分组设置（appearance/email/integrations/ai，仅 owner 可写）：
// 更新必须携带 expected_version 做乐观锁，过期提交 Backend 返回 409。
export const settingsGroupApi = {
  /** 读取外观分组设置（含乐观锁 version）。 */
  async getAppearance() {
    const { data } = await api.get<SettingGroupResponse<AppearanceSettings>>('/api/admin/settings/appearance')
    return data
  },

  /** 更新外观分组设置，携带 expected_version 乐观锁，过期提交 Backend 返回 409。 */
  async updateAppearance(expectedVersion: number, settings: AppearanceSettings) {
    const { data } = await api.put<SettingGroupResponse<AppearanceSettings>>('/api/admin/settings/appearance', {
      expected_version: expectedVersion,
      settings,
    })
    return data
  },

  /** 读取邮件分组设置（smtp_password 永不回读，只回是否已设置）。 */
  async getEmail() {
    const { data } = await api.get<SettingGroupResponse<EmailSettingsView>>('/api/admin/settings/email')
    return data
  },

  /** 更新邮件分组设置（smtp_password 三态语义见 EmailSettingsUpdate），携带 expected_version 乐观锁。 */
  async updateEmail(expectedVersion: number, settings: EmailSettingsUpdate) {
    const { data } = await api.put<SettingGroupResponse<EmailSettingsView>>('/api/admin/settings/email', {
      expected_version: expectedVersion,
      settings,
    })
    return data
  },

  /** 读取集成分组设置（统计 ID / 站点验证 Token）。 */
  async getIntegrations() {
    const { data } = await api.get<SettingGroupResponse<IntegrationSettings>>('/api/admin/settings/integrations')
    return data
  },

  /** 更新集成分组设置，携带 expected_version 乐观锁。 */
  async updateIntegrations(expectedVersion: number, settings: IntegrationSettings) {
    const { data } = await api.put<SettingGroupResponse<IntegrationSettings>>('/api/admin/settings/integrations', {
      expected_version: expectedVersion,
      settings,
    })
    return data
  },

  /** 读取社交链接分组设置（公开端 footer 展示的外部站点链接）。 */
  async getSocial() {
    const { data } = await api.get<SettingGroupResponse<SocialSettings>>('/api/admin/settings/social')
    return data
  },

  /** 全量覆盖更新社交链接（展示顺序即数组顺序），携带 expected_version 乐观锁。 */
  async updateSocial(expectedVersion: number, settings: SocialSettings) {
    const { data } = await api.put<SettingGroupResponse<SocialSettings>>('/api/admin/settings/social', {
      expected_version: expectedVersion,
      settings,
    })
    return data
  },

  /** 读取邮件订阅设置。 */
  async getSubscriptions() {
    const { data } = await api.get<SettingGroupResponse<SubscriptionSettings>>('/api/admin/settings/subscription')
    return data
  },

  /** 更新邮件订阅设置，携带 expected_version 乐观锁。 */
  async updateSubscriptions(expectedVersion: number, settings: SubscriptionSettings) {
    const { data } = await api.put<SettingGroupResponse<SubscriptionSettings>>('/api/admin/settings/subscription', {
      expected_version: expectedVersion, settings,
    })
    return data
  },

  /** 读取 AI 分组设置（api_key 永不回读，只回是否已设置）。 */
  async getAi() {
    const { data } = await api.get<SettingGroupResponse<AiSettingsView>>('/api/admin/settings/ai')
    return data
  },

  /** 更新 AI 分组设置（api_key / embedding 字段三态语义见 AiSettingsUpdate），携带 expected_version 乐观锁。 */
  async updateAi(expectedVersion: number, settings: AiSettingsUpdate) {
    const { data } = await api.put<SettingGroupResponse<AiSettingsView>>('/api/admin/settings/ai', {
      expected_version: expectedVersion,
      settings,
    })
    return data
  },

  /** 读取媒体自动处理设置（EXIF 剥离 / 智能 WebP / 大图限宽 / 缩略图预生成）。 */
  async getMedia() {
    const { data } = await api.get<SettingGroupResponse<MediaProcessingSettings>>('/api/admin/settings/media')
    return data
  },

  /** 更新媒体自动处理设置，携带 expected_version 乐观锁。 */
  async updateMedia(expectedVersion: number, settings: MediaProcessingSettings) {
    const { data } = await api.put<SettingGroupResponse<MediaProcessingSettings>>('/api/admin/settings/media', {
      expected_version: expectedVersion,
      settings,
    })
    return data
  },

  /** 读取整站备份调度与 S3 异地同步设置（仅 Owner，s3_secret_key 永不回读明文）。 */
  async getBackup() {
    const { data } = await api.get<SettingGroupResponse<BackupSettingsView>>('/api/admin/settings/backup')
    return data
  },

  /** 更新整站备份调度与 S3 异地同步设置（部分合并语义 + secret 三态），携带 expected_version 乐观锁。 */
  async updateBackup(expectedVersion: number, settings: BackupSettingsUpdate) {
    const { data } = await api.put<SettingGroupResponse<BackupSettingsView>>('/api/admin/settings/backup', {
      expected_version: expectedVersion,
      settings,
    })
    return data
  },
}
