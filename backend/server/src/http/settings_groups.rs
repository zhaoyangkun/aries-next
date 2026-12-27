//! Admin 设置分组管理：appearance / email / integrations / ai / social / subscription 六组的读取与更新。
//! email / ai 组为部分合并语义：Patch 全部字段可选，省略或显式 null 的字段保持不变，
//! 只更新提交的字段；appearance / integrations / social 组为全量覆盖。
//! Secret 字段（smtp_password / api_key）为 write-only：GET 只回 `*_set: bool`；
//! PATCH 中省略/null 表示保持不变，空字符串表示清除，非空表示更新。

use std::str::FromStr;

use aries_core::{
    ai::AiSettings,
    auth::{AuditEvent, Permission, Role},
    settings::{
        AppearanceSettings, AssistantSettings, BackupSettings, CodeHighlightTheme,
        ColorSchemePreference, EmailSettings, IntegrationSettings, ListDensity,
        MediaProcessingSettings, MusicPlayerSettings, SettingError, SettingGroup,
        SettingGroupRecord, SettingGroupUpdate, SocialSettings,
    },
};
use axum::{
    Json, Router,
    extract::{Path, State},
    routing::get,
};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::state::AppState;

use super::{auth::CurrentUser, error::ApiError, extract::ApiJson};

/// 注册分组设置读写路由（挂载在 `/api/admin` 下）。
pub fn router() -> Router<AppState> {
    Router::new().route(
        "/settings/{group}",
        get(get_setting_group).put(update_setting_group),
    )
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
#[schema(
    title = "SettingGroupResponse",
    description = "分组设置与乐观锁版本；`settings` 结构按 group 分别为 `AppearanceSettings` / `EmailSettingsView` / `IntegrationSettings` / `AiSettingsView` / `SocialSettings`。"
)]
struct SettingGroupResponse {
    /// 分组名：`appearance` / `email` / `integrations` / `ai` / `social`。
    group: String,
    /// 乐观锁版本号，每次更新递增。
    version: i32,
    #[serde(with = "time::serde::rfc3339")]
    updated_at: OffsetDateTime,
    /// 分组设置内容，JSON 结构随 group 而不同。
    settings: serde_json::Value,
}

/// 第三方集成读取视图：`turnstile_secret_key` 永不回传明文，只回 `turnstile_secret_key_set`。
#[derive(Debug, Serialize, utoipa::ToSchema)]
struct IntegrationSettingsView {
    #[schema(value_type = Option<String>)]
    analytics_provider: Option<aries_core::settings::AnalyticsProvider>,
    analytics_id: Option<String>,
    analytics_script_url: Option<String>,
    site_verification_token: Option<String>,
    #[schema(value_type = Option<String>)]
    captcha_provider: Option<aries_core::settings::CaptchaProvider>,
    turnstile_site_key: Option<String>,
    turnstile_secret_key_set: bool,
    captcha_scopes: Vec<String>,
    honeypot_enabled: bool,
    min_submit_seconds: u32,
    comment_max_links: Option<u32>,
    spam_keywords: Vec<String>,
    spam_domains: Vec<String>,
}

impl From<IntegrationSettings> for IntegrationSettingsView {
    fn from(s: IntegrationSettings) -> Self {
        Self {
            analytics_provider: s.analytics_provider,
            analytics_id: s.analytics_id,
            analytics_script_url: s.analytics_script_url,
            site_verification_token: s.site_verification_token,
            captcha_provider: s.captcha_provider,
            turnstile_site_key: s.turnstile_site_key,
            turnstile_secret_key_set: s
                .turnstile_secret_key
                .as_deref()
                .is_some_and(|v| !v.is_empty()),
            captcha_scopes: s.captcha_scopes,
            honeypot_enabled: s.honeypot_enabled,
            min_submit_seconds: s.min_submit_seconds,
            comment_max_links: s.comment_max_links,
            spam_keywords: s.spam_keywords,
            spam_domains: s.spam_domains,
        }
    }
}

/// 第三方集成更新体：`turnstile_secret_key` 采用三态语义（缺省/null 保持，空串清除，非空更新）；
/// 反垃圾字段缺省保持不变，避免旧客户端保存统计配置时误覆盖规则。
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct IntegrationSettingsPatch {
    analytics_provider: Option<aries_core::settings::AnalyticsProvider>,
    analytics_id: Option<String>,
    analytics_script_url: Option<String>,
    site_verification_token: Option<String>,
    captcha_provider: Option<aries_core::settings::CaptchaProvider>,
    turnstile_site_key: Option<String>,
    turnstile_secret_key: Option<Option<String>>,
    captcha_scopes: Option<Vec<String>>,
    honeypot_enabled: Option<bool>,
    min_submit_seconds: Option<u32>,
    comment_max_links: Option<Option<u32>>,
    spam_keywords: Option<Vec<String>>,
    spam_domains: Option<Vec<String>>,
}

/// 邮件设置的公开视图：secret 不返回值，只回是否已设置。
#[derive(Debug, Serialize, utoipa::ToSchema)]
#[schema(
    title = "EmailSettingsView",
    description = "邮件设置的公开视图；`smtp_password` 永不回传，只回 `smtp_password_set`。"
)]
struct EmailSettingsView {
    enabled: bool,
    smtp_host: Option<String>,
    smtp_port: Option<u16>,
    smtp_username: Option<String>,
    /// 是否已配置 smtp_password（永不回传明文）。
    smtp_password_set: bool,
    from_address: Option<String>,
    from_name: Option<String>,
}

impl From<EmailSettings> for EmailSettingsView {
    /// 邮件设置领域对象 → 读取视图（smtp_password 永不回读，只回是否已设置）。
    fn from(settings: EmailSettings) -> Self {
        Self {
            enabled: settings.enabled,
            smtp_host: settings.smtp_host,
            smtp_port: settings.smtp_port,
            smtp_username: settings.smtp_username,
            smtp_password_set: settings
                .smtp_password
                .as_deref()
                .is_some_and(|value| !value.is_empty()),
            from_address: settings.from_address,
            from_name: settings.from_name,
        }
    }
}

/// `aries_core::ai::AiProtocol` 的 Schema 镜像（core 类型不能 derive ToSchema）。
#[allow(dead_code)]
#[derive(utoipa::ToSchema)]
#[schema(
    title = "AiProtocol",
    description = "Provider 协议；openai 走 `/chat/completions` 兼容协议，anthropic 走 Messages API。旧 payload 无此字段时按 openai 处理。"
)]
enum AiProtocolSchema {
    #[schema(rename = "openai")]
    OpenAi,
    #[schema(rename = "anthropic")]
    Anthropic,
}

/// `aries_core::ai::AiFeatureToggles` 的 Schema 镜像（core 类型不能 derive ToSchema）。
#[allow(dead_code)]
#[derive(utoipa::ToSchema)]
#[schema(
    title = "AiFeatureToggles",
    description = "AI 功能开关；`editor_assist` 控制编辑器助手端点；`comment_moderation` 控制评论 AI 审核；`smart_search` 控制相关文章推荐与站内 AI 问答（默认关闭，开启需配置 Embedding 端点）。"
)]
struct AiFeatureTogglesSchema {
    /// 编辑器助手（改写/摘要/元数据/标签/导读）。
    editor_assist: bool,
    /// 评论 AI 审核。
    comment_moderation: bool,
    /// 相关文章推荐与对话式搜索。
    smart_search: bool,
    /// AI 内链建议。
    editor_internal_links: bool,
    /// AI 内容巡检。
    content_audit: bool,
}

/// `aries_core::ai::CommentModerationAction` 的 Schema 镜像。
#[allow(dead_code)]
#[derive(utoipa::ToSchema)]
#[schema(
    title = "CommentModerationAction",
    description = "AI 判为高置信垃圾评论后的自动处置策略：`mark_spam`（默认，标记垃圾并跳过通知）、`auto_reject`（标为已拒绝并跳过通知）、`block`（置信 ≥ 0.9 直接 403 拦截不入库）。"
)]
enum CommentModerationActionSchema {
    #[schema(rename = "mark_spam")]
    MarkSpam,
    #[schema(rename = "auto_reject")]
    AutoReject,
    #[schema(rename = "block")]
    Block,
}

/// AI 设置的公开视图：api_key 不回明文，只回是否已设置。
#[derive(Debug, Serialize, utoipa::ToSchema)]
#[schema(
    title = "AiSettingsView",
    description = "AI 设置的读取视图；`api_key` 为 write-only，只回 `api_key_set`。"
)]
struct AiSettingsView {
    enabled: bool,
    /// Provider 协议。
    #[schema(value_type = AiProtocolSchema)]
    protocol: aries_core::ai::AiProtocol,
    /// Provider Base URL；anthropic 缺省为 `https://api.anthropic.com`。
    base_url: Option<String>,
    model: Option<String>,
    /// 是否已配置 api_key（永不回传明文）。
    api_key_set: bool,
    #[schema(value_type = AiFeatureTogglesSchema)]
    features: aries_core::ai::AiFeatureToggles,
    /// 评论 AI 审核命中高置信垃圾后的自动处置策略。
    #[schema(value_type = CommentModerationActionSchema)]
    comment_moderation_action: aries_core::ai::CommentModerationAction,
    /// Embedding 端点（OpenAI 兼容 `/embeddings`，Ollama 的 /v1 同样兼容）；未配置时 smart_search 相关能力不可用。
    embedding_base_url: Option<String>,
    /// Embedding 模型名，如 `bge-m3`。
    embedding_model: Option<String>,
}

impl From<AiSettings> for AiSettingsView {
    /// AI 设置领域对象 → 读取视图（api_key 永不回读，只回是否已设置）。
    fn from(settings: AiSettings) -> Self {
        Self {
            enabled: settings.enabled,
            protocol: settings.protocol,
            base_url: settings.base_url,
            model: settings.model,
            api_key_set: settings
                .api_key
                .as_deref()
                .is_some_and(|value| !value.is_empty()),
            features: settings.features,
            comment_moderation_action: settings.comment_moderation_action,
            embedding_base_url: settings.embedding_base_url,
            embedding_model: settings.embedding_model,
        }
    }
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[schema(
    title = "UpdateSettingGroupRequest",
    description = "分组设置更新体。`settings` 结构按 group 而不同：appearance / integrations / social 组全量覆盖（`AppearanceSettings` / `IntegrationSettings` / `SocialSettings`）；email / ai 组部分合并（`EmailSettingsPatch` / `AiSettingsPatch`），字段省略或 `null` 保持不变。乐观锁：`expected_version` 与当前版本不匹配返回 409 `SETTING_VERSION_CONFLICT`。"
)]
struct SettingUpdateRequest {
    /// 乐观锁版本号（先 GET 读取当前 version）。
    expected_version: i32,
    /// 分组设置内容，JSON 结构随 group 而不同（见 description）。
    settings: serde_json::Value,
}

/// AI 设置更新入参：全部字段可选——`None`（字段缺省或显式 null）表示保持不变，
/// 只合并 `Some` 字段，部分 PATCH 不会重置未提交字段。
/// `api_key` 双层 Option 三态语义同 email 的 smtp_password。
#[derive(Debug, Default, Deserialize, utoipa::ToSchema)]
#[serde(default)]
#[schema(
    title = "AiSettingsPatch",
    description = "AI 设置更新入参（部分合并语义）；所有字段可选，省略或 `null` 的字段保持当前值，只更新提交的字段。`api_key` 三态：省略或 `null` 保持不变、空字符串清除、非空字符串更新。"
)]
struct AiSettingsPatch {
    enabled: Option<bool>,
    /// Provider 协议。
    #[schema(value_type = Option<AiProtocolSchema>)]
    protocol: Option<aries_core::ai::AiProtocol>,
    base_url: Option<String>,
    model: Option<String>,
    api_key: Option<Option<String>>,
    #[schema(value_type = Option<AiFeatureTogglesSchema>)]
    features: Option<aries_core::ai::AiFeatureToggles>,
    #[schema(value_type = Option<CommentModerationActionSchema>)]
    comment_moderation_action: Option<aries_core::ai::CommentModerationAction>,
    embedding_base_url: Option<String>,
    embedding_model: Option<String>,
}

/// 备份设置的公开视图：`s3_secret_key` 永不回传明文，只回 `s3_secret_key_set`。
#[derive(Debug, Serialize, utoipa::ToSchema)]
#[schema(
    title = "BackupSettingsView",
    description = "整站备份调度与 S3 异地同步设置视图；`s3_secret_key` 永不回传，只回 `s3_secret_key_set`。"
)]
struct BackupSettingsView {
    schedule_enabled: bool,
    schedule_interval_hours: u32,
    schedule_hour_utc: u8,
    retention_count: u32,
    s3_enabled: bool,
    s3_endpoint: Option<String>,
    s3_bucket: Option<String>,
    s3_region: String,
    s3_prefix: String,
    s3_access_key: Option<String>,
    s3_secret_key_set: bool,
    s3_path_style: bool,
    s3_retention_count: u32,
}

impl From<BackupSettings> for BackupSettingsView {
    fn from(settings: BackupSettings) -> Self {
        Self {
            schedule_enabled: settings.schedule_enabled,
            schedule_interval_hours: settings.schedule_interval_hours,
            schedule_hour_utc: settings.schedule_hour_utc,
            retention_count: settings.retention_count,
            s3_enabled: settings.s3_enabled,
            s3_endpoint: settings.s3_endpoint,
            s3_bucket: settings.s3_bucket,
            s3_region: settings.s3_region,
            s3_prefix: settings.s3_prefix,
            s3_access_key: settings.s3_access_key,
            s3_secret_key_set: settings
                .s3_secret_key
                .as_deref()
                .is_some_and(|v| !v.is_empty()),
            s3_path_style: settings.s3_path_style,
            s3_retention_count: settings.s3_retention_count,
        }
    }
}

/// 外观设置更新体：基础外观字段沿用覆盖语义；`music_player` / `assistant` 缺省时保留原值，
/// 避免旧客户端保存基础外观时误清空歌单或助手形象配置。
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct AppearanceSettingsPatch {
    logo_url: Option<String>,
    favicon_url: Option<String>,
    color_scheme: Option<ColorSchemePreference>,
    list_density: Option<ListDensity>,
    code_theme: Option<CodeHighlightTheme>,
    code_theme_always_dark: bool,
    music_player: Option<MusicPlayerSettings>,
    assistant: Option<AssistantSettings>,
}

/// 备份设置更新体（部分合并语义）；`s3_secret_key` 三态：省略/null 保持，空串清除，非空更新。
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct BackupSettingsPatch {
    schedule_enabled: Option<bool>,
    schedule_interval_hours: Option<u32>,
    schedule_hour_utc: Option<u8>,
    retention_count: Option<u32>,
    s3_enabled: Option<bool>,
    s3_endpoint: Option<Option<String>>,
    s3_bucket: Option<Option<String>>,
    s3_region: Option<String>,
    s3_prefix: Option<String>,
    s3_access_key: Option<Option<String>>,
    s3_secret_key: Option<Option<String>>,
    s3_path_style: Option<bool>,
    s3_retention_count: Option<u32>,
}

/// 邮件设置更新入参：全部字段可选——`None`（字段缺省或显式 null）表示保持不变，
/// 只合并 `Some` 字段，部分 PATCH 不会重置未提交字段。
/// `smtp_password` 用双层 Option 表达三种语义——
/// 字段缺省/null（`None`/`Some(None)`）保持不变，空字符串清除，非空更新。
#[derive(Debug, Default, Deserialize, utoipa::ToSchema)]
#[serde(default)]
#[schema(
    title = "EmailSettingsPatch",
    description = "邮件设置更新入参（部分合并语义）；所有字段可选，省略或 `null` 的字段保持当前值，只更新提交的字段。`smtp_password` 三态：省略或 `null` 保持不变、空字符串清除、非空字符串更新。"
)]
struct EmailSettingsPatch {
    enabled: Option<bool>,
    smtp_host: Option<String>,
    smtp_port: Option<u16>,
    smtp_username: Option<String>,
    smtp_password: Option<Option<String>>,
    from_address: Option<String>,
    from_name: Option<String>,
}

/// 把分组 payload 反序列化为指定类型；结构不合法统一映射为 400 `INVALID_SETTING_PAYLOAD`。
fn parse_payload<T: serde::de::DeserializeOwned>(
    payload: serde_json::Value,
) -> Result<T, ApiError> {
    serde_json::from_value(payload).map_err(|_| SettingError::Validation.into())
}

/// 分组设置的公开视图：email / ai 组在此把 secret 明文替换为 `*_set` 布尔位。
fn settings_view(record: &SettingGroupRecord) -> Result<serde_json::Value, ApiError> {
    match record.group {
        SettingGroup::Appearance => {
            let parsed: AppearanceSettings = parse_payload(record.payload.clone())?;
            serde_json::to_value(parsed).map_err(|_| SettingError::Validation.into())
        }
        SettingGroup::Email => {
            let parsed: EmailSettings = parse_payload(record.payload.clone())?;
            serde_json::to_value(EmailSettingsView::from(parsed))
                .map_err(|_| SettingError::Validation.into())
        }
        SettingGroup::Integrations => {
            let parsed: IntegrationSettings = parse_payload(record.payload.clone())?;
            serde_json::to_value(IntegrationSettingsView::from(parsed))
                .map_err(|_| SettingError::Validation.into())
        }
        SettingGroup::Ai => {
            let parsed: AiSettings = parse_payload(record.payload.clone())?;
            serde_json::to_value(AiSettingsView::from(parsed))
                .map_err(|_| SettingError::Validation.into())
        }
        SettingGroup::Social => {
            let parsed: SocialSettings = parse_payload(record.payload.clone())?;
            serde_json::to_value(parsed).map_err(|_| SettingError::Validation.into())
        }
        SettingGroup::Subscription => {
            let parsed: aries_core::subscriptions::SubscriptionSettings =
                parse_payload(record.payload.clone())?;
            serde_json::to_value(parsed).map_err(|_| SettingError::Validation.into())
        }
        SettingGroup::Media => {
            let parsed: MediaProcessingSettings = parse_payload(record.payload.clone())?;
            serde_json::to_value(parsed).map_err(|_| SettingError::Validation.into())
        }
        SettingGroup::Backup => {
            let parsed: BackupSettings = parse_payload(record.payload.clone())?;
            serde_json::to_value(BackupSettingsView::from(parsed))
                .map_err(|_| SettingError::Validation.into())
        }
    }
}

/// 记录转响应：附上公开视图后的 settings。
fn to_response(record: SettingGroupRecord) -> Result<SettingGroupResponse, ApiError> {
    Ok(SettingGroupResponse {
        group: record.group.as_str().to_owned(),
        version: record.version,
        updated_at: record.updated_at,
        settings: settings_view(&record)?,
    })
}

/// 读取分组设置（secret 不回明文）；需要 `settings:manage` 权限。
#[utoipa::path(
    get,
    path = "/api/admin/settings/{group}",
    tag = "Admin Settings Groups",
    operation_id = "getSettingGroup",
    summary = "读取分组设置",
    description = "读取分组设置，需要 `settings:manage` 权限。email 组的 `smtp_password`、ai 组的 `api_key` 为 write-only，响应只携带 `*_set` 表示是否已设置。",
    security(("cookieAuth" = [])),
    params(("group" = String, Path, description = "分组名：appearance / email / integrations / ai / social / subscription / media / backup")),
    responses(
        (status = 200, description = "分组设置与乐观锁版本", body = SettingGroupResponse),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无 settings:manage 权限", body = crate::openapi::ErrorResponse),
        (status = 404, description = "分组名非法（SETTING_GROUP_NOT_FOUND）", body = crate::openapi::ErrorResponse),
    )
)]
async fn get_setting_group(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(group): Path<String>,
) -> Result<Json<SettingGroupResponse>, ApiError> {
    current.require(Permission::ManageSettings)?;
    let group = SettingGroup::from_str(&group)?;
    if group == SettingGroup::Backup {
        current.require_session()?;
        if current.user.role != Role::Owner {
            return Err(ApiError::forbidden(
                "PERMISSION_DENIED",
                "Permission denied",
            ));
        }
    }
    let record = state.settings.get_group(group).await?;
    Ok(Json(to_response(record)?))
}

/// 更新分组设置：按组合并语义（全量覆盖或部分合并），乐观锁防并发丢失，写审计。
#[utoipa::path(
    put,
    path = "/api/admin/settings/{group}",
    tag = "Admin Settings Groups",
    operation_id = "updateSettingGroup",
    summary = "更新分组设置",
    description = "更新分组设置，需要 `settings:manage` 权限。乐观锁：`expected_version` 与当前版本不匹配返回 409 `SETTING_VERSION_CONFLICT`，成功后 `version` 递增。appearance / integrations / social 组为全量覆盖；email / ai 组为部分合并（PATCH 语义）：字段省略或 `null` 保持不变。email 组 `smtp_password`、ai 组 `api_key` 三态：省略或 `null` 保持不变、空字符串清除、非空字符串更新。",
    security(("cookieAuth" = [])),
    params(("group" = String, Path, description = "分组名：appearance / email / integrations / ai / social / subscription / media / backup")),
    request_body(content = SettingUpdateRequest, content_type = "application/json", description = "分组设置更新体"),
    responses(
        (status = 200, description = "返回更新后的分组设置", body = SettingGroupResponse),
        (status = 400, description = "Payload 结构不合法（INVALID_SETTING_PAYLOAD）", body = crate::openapi::ErrorResponse),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无 settings:manage 权限", body = crate::openapi::ErrorResponse),
        (status = 404, description = "分组名非法（SETTING_GROUP_NOT_FOUND）", body = crate::openapi::ErrorResponse),
        (status = 409, description = "乐观锁版本冲突（SETTING_VERSION_CONFLICT）", body = crate::openapi::ErrorResponse),
    )
)]
async fn update_setting_group(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(group): Path<String>,
    ApiJson(request): ApiJson<SettingUpdateRequest>,
) -> Result<Json<SettingGroupResponse>, ApiError> {
    current.require(Permission::ManageSettings)?;
    let group = SettingGroup::from_str(&group)?;
    if group == SettingGroup::Backup {
        current.require_session()?;
        if current.user.role != Role::Owner {
            return Err(ApiError::forbidden(
                "PERMISSION_DENIED",
                "Permission denied",
            ));
        }
    }

    // email / ai 组的合并需要读取当前值：只覆盖 Patch 中提交的字段，
    // secret 三态——null/缺省保持，空串清除，非空覆盖。
    let payload = match group {
        SettingGroup::Appearance => {
            let patch: AppearanceSettingsPatch = parse_payload(request.settings)?;
            let current_record = state.settings.get_group(group).await?;
            let existing: AppearanceSettings = parse_payload(current_record.payload)?;
            let mut merged = AppearanceSettings {
                logo_url: patch.logo_url,
                favicon_url: patch.favicon_url,
                color_scheme: patch.color_scheme,
                list_density: patch.list_density,
                code_theme: patch.code_theme,
                code_theme_always_dark: patch.code_theme_always_dark,
                music_player: patch.music_player.unwrap_or(existing.music_player),
                assistant: patch.assistant.unwrap_or(existing.assistant),
            };
            merged.normalize();
            merged.validate()?;
            serde_json::to_value(merged).map_err(|_| ApiError::internal())?
        }
        SettingGroup::Email => {
            let patch: EmailSettingsPatch = parse_payload(request.settings)?;
            let current_record = state.settings.get_group(group).await?;
            let mut merged: EmailSettings = parse_payload(current_record.payload)?;
            // 只合并提交的字段：未提交字段（None）保持当前值，避免部分 PATCH 静默重置。
            if let Some(enabled) = patch.enabled {
                merged.enabled = enabled;
            }
            if let Some(smtp_host) = patch.smtp_host {
                merged.smtp_host = Some(smtp_host);
            }
            if let Some(smtp_port) = patch.smtp_port {
                merged.smtp_port = Some(smtp_port);
            }
            if let Some(smtp_username) = patch.smtp_username {
                merged.smtp_username = Some(smtp_username);
            }
            if let Some(from_address) = patch.from_address {
                merged.from_address = Some(from_address);
            }
            if let Some(from_name) = patch.from_name {
                merged.from_name = Some(from_name);
            }
            if let Some(secret) = patch.smtp_password {
                merged.smtp_password = secret.filter(|value| !value.is_empty());
            }
            serde_json::to_value(merged).map_err(|_| ApiError::internal())?
        }
        SettingGroup::Integrations => {
            let patch: IntegrationSettingsPatch = parse_payload(request.settings)?;
            let current_record = state.settings.get_group(group).await?;
            let mut merged: IntegrationSettings = parse_payload(current_record.payload)?;
            merged.analytics_provider = patch.analytics_provider;
            merged.analytics_id = patch.analytics_id;
            merged.analytics_script_url = patch.analytics_script_url;
            merged.site_verification_token = patch.site_verification_token;
            merged.captcha_provider = patch.captcha_provider;
            merged.turnstile_site_key = patch.turnstile_site_key;
            if let Some(secret) = patch.turnstile_secret_key {
                merged.turnstile_secret_key = secret.filter(|v| !v.is_empty());
            }
            if let Some(scopes) = patch.captcha_scopes {
                merged.captcha_scopes = scopes;
            }
            if let Some(honeypot_enabled) = patch.honeypot_enabled {
                merged.honeypot_enabled = honeypot_enabled;
            }
            if let Some(min_submit_seconds) = patch.min_submit_seconds {
                merged.min_submit_seconds = min_submit_seconds;
            }
            if let Some(comment_max_links) = patch.comment_max_links {
                merged.comment_max_links = comment_max_links;
            }
            if let Some(spam_keywords) = patch.spam_keywords {
                merged.spam_keywords = spam_keywords
                    .into_iter()
                    .map(|k| k.trim().to_owned())
                    .filter(|k| !k.is_empty())
                    .collect();
            }
            if let Some(spam_domains) = patch.spam_domains {
                merged.spam_domains = spam_domains
                    .into_iter()
                    .map(|d| d.trim().to_owned())
                    .filter(|d| !d.is_empty())
                    .collect();
            }
            merged.validate()?;
            serde_json::to_value(merged).map_err(|_| ApiError::internal())?
        }
        SettingGroup::Ai => {
            let patch: AiSettingsPatch = parse_payload(request.settings)?;
            let current_record = state.settings.get_group(group).await?;
            let mut merged: AiSettings = parse_payload(current_record.payload)?;
            // 只合并提交的字段：未提交字段（None）保持当前值，避免部分 PATCH 静默重置。
            if let Some(enabled) = patch.enabled {
                merged.enabled = enabled;
            }
            if let Some(protocol) = patch.protocol {
                merged.protocol = protocol;
            }
            if let Some(base_url) = patch.base_url {
                merged.base_url = Some(base_url);
            }
            if let Some(model) = patch.model {
                merged.model = Some(model);
            }
            if let Some(features) = patch.features {
                merged.features = features;
            }
            if let Some(action) = patch.comment_moderation_action {
                merged.comment_moderation_action = action;
            }
            if let Some(embedding_base_url) = patch.embedding_base_url {
                merged.embedding_base_url = Some(embedding_base_url);
            }
            if let Some(embedding_model) = patch.embedding_model {
                merged.embedding_model = Some(embedding_model);
            }
            if let Some(secret) = patch.api_key {
                merged.api_key = secret.filter(|value| !value.is_empty());
            }
            serde_json::to_value(merged).map_err(|_| ApiError::internal())?
        }
        SettingGroup::Social => {
            // 全量覆盖语义（同 appearance）：提交体即新状态，写入前校验。
            let parsed: SocialSettings = parse_payload(request.settings)?;
            parsed.validate()?;
            serde_json::to_value(parsed).map_err(|_| ApiError::internal())?
        }
        SettingGroup::Subscription => {
            let parsed: aries_core::subscriptions::SubscriptionSettings =
                parse_payload(request.settings)?;
            serde_json::to_value(parsed).map_err(|_| ApiError::internal())?
        }
        SettingGroup::Media => {
            let mut parsed: MediaProcessingSettings = parse_payload(request.settings)?;
            parsed.normalize();
            parsed.validate()?;
            serde_json::to_value(parsed).map_err(|_| ApiError::internal())?
        }
        SettingGroup::Backup => {
            let patch: BackupSettingsPatch = parse_payload(request.settings)?;
            let current_record = state.settings.get_group(group).await?;
            let mut merged: BackupSettings = parse_payload(current_record.payload)?;
            if let Some(v) = patch.schedule_enabled {
                merged.schedule_enabled = v;
            }
            if let Some(v) = patch.schedule_interval_hours {
                merged.schedule_interval_hours = v;
            }
            if let Some(v) = patch.schedule_hour_utc {
                merged.schedule_hour_utc = v;
            }
            if let Some(v) = patch.retention_count {
                merged.retention_count = v;
            }
            if let Some(v) = patch.s3_enabled {
                merged.s3_enabled = v;
            }
            if let Some(v) = patch.s3_endpoint {
                merged.s3_endpoint = v;
            }
            if let Some(v) = patch.s3_bucket {
                merged.s3_bucket = v;
            }
            if let Some(v) = patch.s3_region {
                merged.s3_region = v;
            }
            if let Some(v) = patch.s3_prefix {
                merged.s3_prefix = v;
            }
            if let Some(v) = patch.s3_access_key {
                merged.s3_access_key = v;
            }
            if let Some(secret) = patch.s3_secret_key {
                merged.s3_secret_key = secret.filter(|v| !v.is_empty());
            }
            if let Some(v) = patch.s3_path_style {
                merged.s3_path_style = v;
            }
            if let Some(v) = patch.s3_retention_count {
                merged.s3_retention_count = v;
            }
            merged.normalize();
            merged.validate()?;
            serde_json::to_value(merged).map_err(|_| ApiError::internal())?
        }
    };

    let record = state
        .settings
        .update_group(
            group,
            SettingGroupUpdate {
                payload,
                expected_version: request.expected_version,
                updated_by: current.user.id,
            },
        )
        .await?;
    state
        .auth
        .write_audit(AuditEvent {
            actor_user_id: Some(current.user.id),
            action: format!("settings.{group}.updated"),
            target_type: "setting_group".to_owned(),
            target_id: Some(group.as_str().to_owned()),
            metadata: serde_json::json!({ "version": record.version }),
        })
        .await?;
    Ok(Json(to_response(record)?))
}
