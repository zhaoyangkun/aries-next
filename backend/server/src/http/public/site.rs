//! 公开站点信息：site_settings 的公开投影，绝不暴露任何内部字段或 Secret。

use axum::{Router, extract::State, response::Response, routing::get};
use serde::Serialize;

use aries_core::{
    ai::AiSettings,
    settings::{
        AnalyticsProvider, AppearanceSettings, ColorSchemePreference, IntegrationSettings,
        ListDensity, SettingGroup, SocialSettings,
    },
};

use crate::state::AppState;

use super::{CACHE_AGGREGATE, json_with_cache};
use crate::http::error::ApiError;

/// 注册公开站点信息路由（挂载在 `/api/public` 下）。
pub fn router() -> Router<AppState> {
    Router::new().route("/site", get(get_public_site))
}

/// 社交链接公开投影：Owner 在设置中配置，公开展示在 footer。
#[derive(Debug, Serialize, utoipa::ToSchema)]
#[schema(
    title = "PublicSocialLink",
    description = "社交链接条目；`icon` 为前端图标键，未知值前端退化为通用链接图标。"
)]
struct PublicSocialLink {
    name: String,
    url: String,
    icon: Option<String>,
}

/// 公开人机验证配置投影（严禁暴露 `turnstile_secret_key`）。
#[derive(Debug, Serialize, utoipa::ToSchema)]
#[schema(title = "PublicCaptchaConfig", description = "公开人机验证配置。")]
struct PublicCaptchaConfig {
    /// `none` / `turnstile` / `altcha` / `slider`。
    provider: String,
    /// Turnstile Site Key（仅 provider = turnstile 时有值）。
    site_key: Option<String>,
    /// 启用作用域（如 `["comment", "link_apply"]`）。
    scopes: Vec<String>,
}

/// 公开统计配置投影：仅暴露结构化服务商、衡量 ID 与可选脚本 URL。
#[derive(Debug, Serialize, utoipa::ToSchema)]
#[schema(
    title = "PublicAnalyticsConfig",
    description = "公开端受控统计配置；不含任何任意 HTML/JS 片段。"
)]
struct PublicAnalyticsConfig {
    /// 服务商：`ga4` / `umami` / `plausible`。
    provider: String,
    /// 衡量 ID / Website ID / Domain。
    id: String,
    /// 自建实例脚本绝对 URL（可选）。
    script_url: Option<String>,
}

/// 公开迷你音乐播放器预设曲目投影。
#[derive(Debug, Serialize, utoipa::ToSchema)]
#[schema(
    title = "PublicMusicTrack",
    description = "公开迷你音乐播放器曲目条目。"
)]
struct PublicMusicTrack {
    title: String,
    artist: Option<String>,
    url: String,
    cover_url: Option<String>,
}

/// 公开迷你音乐播放器配置投影。
#[derive(Debug, Serialize, utoipa::ToSchema)]
#[schema(
    title = "PublicMusicPlayerConfig",
    description = "公开站左下角迷你音乐播放器配置；绝不自动播放。"
)]
struct PublicMusicPlayerConfig {
    enabled: bool,
    default_expanded: bool,
    tracks: Vec<PublicMusicTrack>,
}

/// 公开 AI 虚拟导航助手配置投影。
#[derive(Debug, Serialize, utoipa::ToSchema)]
#[schema(
    title = "PublicAssistantConfig",
    description = "公开站右下角 AI 虚拟导航助手配置。"
)]
struct PublicAssistantConfig {
    enabled: bool,
    name: String,
    subtitle: Option<String>,
    greeting: String,
    /// 内置形象预设：`bubu` / `cat` / `robot` / `sparkle`。
    avatar_preset: String,
    /// 自定义头像 URL（优先于内置形象预设）。
    avatar_url: Option<String>,
    /// 助手是否可调用 AI RAG 问答（后台开关与底层 Embedding/AI 均就绪时为 true）。
    ai_qa_enabled: bool,
}

/// 只投影公开安全的字段；`site_settings` 表未来新增的内部配置默认不出现在这里。
#[derive(Debug, Serialize, utoipa::ToSchema)]
#[schema(
    title = "PublicSiteResponse",
    description = "站点公开信息；只含公开安全的站点配置、外观偏好、受控统计配置与社交链接，绝不返回任何内部配置或 Secret。"
)]
struct PublicSiteResponse {
    site_name: String,
    site_description: String,
    site_url: String,
    logo_url: String,
    /// 独立 Favicon URL（来自 `appearance` 设置组，未配置时回退 `logo_url`）。
    favicon_url: Option<String>,
    /// 默认颜色模式偏好：`system` / `light` / `dark`。
    color_scheme: Option<String>,
    /// 默认列表密度：`comfortable` / `compact`。
    list_density: Option<String>,
    /// Markdown 代码高亮主题配对标识（未配置时为 null，前端回退默认 `github` 配对）。
    code_theme: Option<String>,
    /// 代码块是否始终使用暗色高亮主题（不随站点亮色模式切换为浅色子主题）。
    code_theme_always_dark: bool,
    icp_text: String,
    police_text: String,
    default_cover_url: String,
    /// 社交链接（footer 展示）；未配置或读取失败时为空数组，不影响站点信息可用性。
    social_links: Vec<PublicSocialLink>,
    /// 受控统计配置（未配置时为 null）。
    analytics: Option<PublicAnalyticsConfig>,
    /// 搜索引擎站点验证 Token（未配置时为 null）。
    site_verification_token: Option<String>,
    /// 人机验证公开配置（未启用时为 null，不含任何 Secret）。
    captcha: Option<PublicCaptchaConfig>,
    /// 站点评论策略：`closed` / `moderated` / `auto_approve`（展示端据此控制评论区显示与审核提示）。
    comment_policy: String,
    /// RSS / Atom / JSON Feed 是否输出全文。
    rss_full_text: bool,
    /// 相关文章推荐是否可用（仅当 AI 总开关、`smart_search` 与 Embedding 均已就绪时为 true；不含任何配置细节）。
    related_articles_enabled: bool,
    /// 文章过时提示天数阈值（0 表示关闭）。
    outdated_notice_days: i32,
    /// 文章文末版权许可文案。
    license_text: String,
    /// 文章文末版权许可协议链接。
    license_url: String,
    /// 邮件订阅与 SMTP 均已就绪时为 true。
    subscription_enabled: bool,
    /// 公开站左下角迷你音乐播放器配置。
    music_player: PublicMusicPlayerConfig,
    /// 公开站右下角 AI 虚拟导航助手配置。
    assistant: PublicAssistantConfig,
    /// 建站时间（展示端 footer「本站已运行 X 天」）。
    #[serde(with = "time::serde::rfc3339")]
    created_at: time::OffsetDateTime,
}

/// 站点公开信息端点：site_settings 的白名单投影 + 社交链接（降级为空列表）。
/// 匿名可访问，带聚合缓存头；新增内部配置默认不出现在此响应。
#[utoipa::path(
    get,
    path = "/api/public/site",
    tag = "Public Site",
    operation_id = "getPublicSite",
    summary = "公开站点信息",
    description = "site_settings 的公开投影；只含站点名称、描述、URL、Logo、ICP 备案号、公安备案号、社交链接与默认封面，绝不返回任何内部配置。可匿名访问并带 CDN 缓存头。",
    responses(
        (status = 200, description = "公开站点信息", body = PublicSiteResponse),
    )
)]
async fn get_public_site(State(state): State<AppState>) -> Result<Response, ApiError> {
    let settings = state.site_settings.get().await?;
    // 社交链接是锦上添花：分组行缺失或读取失败时降级为空列表，
    // 不让站点信息整体 500（Migration 预插行，正常路径不会走到降级）。
    let social_links = match state.settings.get_group(SettingGroup::Social).await {
        Ok(record) => {
            let parsed: SocialSettings =
                serde_json::from_value(record.payload).map_err(|_| ApiError::internal())?;
            parsed
                .links
                .into_iter()
                .map(|link| PublicSocialLink {
                    name: link.name.trim().to_owned(),
                    url: link.url.trim().to_owned(),
                    icon: link.icon,
                })
                .collect()
        }
        Err(error) => {
            tracing::warn!(error = %error, "social settings unavailable; projecting empty links");
            Vec::new()
        }
    };
    let appearance = match state.settings.get_group(SettingGroup::Appearance).await {
        Ok(record) => serde_json::from_value::<AppearanceSettings>(record.payload)
            .inspect_err(|error| {
                tracing::warn!(error = %error, "appearance settings payload invalid; using defaults");
            })
            .unwrap_or_default(),
        Err(error) => {
            tracing::warn!(error = %error, "appearance settings unavailable; using defaults");
            AppearanceSettings::default()
        }
    };
    let integrations = match state.settings.get_group(SettingGroup::Integrations).await {
        Ok(record) => serde_json::from_value::<IntegrationSettings>(record.payload)
            .inspect_err(|error| {
                tracing::warn!(error = %error, "integrations settings payload invalid; using defaults");
            })
            .unwrap_or_default(),
        Err(error) => {
            tracing::warn!(error = %error, "integrations settings unavailable; using defaults");
            IntegrationSettings::default()
        }
    };
    let favicon_url = appearance
        .favicon_url
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    let color_scheme = appearance.color_scheme.map(|pref| match pref {
        ColorSchemePreference::System => "system".to_owned(),
        ColorSchemePreference::Light => "light".to_owned(),
        ColorSchemePreference::Dark => "dark".to_owned(),
    });
    let list_density = appearance.list_density.map(|density| match density {
        ListDensity::Comfortable => "comfortable".to_owned(),
        ListDensity::Compact => "compact".to_owned(),
    });
    let analytics = integrations
        .analytics_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|id| PublicAnalyticsConfig {
            provider: integrations
                .analytics_provider
                .unwrap_or(AnalyticsProvider::Ga4)
                .as_str()
                .to_owned(),
            id: id.to_owned(),
            script_url: integrations
                .analytics_script_url
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned),
        });
    let site_verification_token = integrations
        .site_verification_token
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    let captcha = integrations
        .captcha_provider
        .filter(|p| !matches!(p, aries_core::settings::CaptchaProvider::None))
        .map(|provider| PublicCaptchaConfig {
            provider: provider.as_str().to_owned(),
            site_key: integrations
                .turnstile_site_key
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty()),
            scopes: integrations.captcha_scopes,
        });
    // 仅投影布尔可用态，让详情页在未启用时跳过 `/related` 请求，避免控制台出现 404。
    let related_articles_enabled = match state.settings.get_group(SettingGroup::Ai).await {
        Ok(record) => serde_json::from_value::<AiSettings>(record.payload)
            .inspect_err(|error| {
                tracing::warn!(error = %error, "ai settings payload invalid; disabling related articles flag");
            })
            .is_ok_and(|ai| ai.enabled && ai.features.smart_search && ai.is_embedding_configured()),
        Err(error) => {
            tracing::warn!(error = %error, "ai settings unavailable; disabling related articles flag");
            false
        }
    };
    let subscription_enabled = match state.settings.get_group(SettingGroup::Subscription).await {
        Ok(record) => {
            serde_json::from_value::<aries_core::subscriptions::SubscriptionSettings>(
                record.payload,
            )
            .unwrap_or_default()
            .enabled
        }
        Err(_) => false,
    } && !settings.site_url.trim().is_empty()
        && crate::notify::load_email_settings(&state)
            .await
            .is_ok_and(|email| {
                email.enabled
                    && email
                        .smtp_host
                        .as_deref()
                        .is_some_and(|value| !value.is_empty())
                    && email
                        .from_address
                        .as_deref()
                        .is_some_and(|value| !value.is_empty())
            });
    let music_player = PublicMusicPlayerConfig {
        enabled: appearance.music_player.enabled,
        default_expanded: appearance.music_player.default_expanded,
        tracks: appearance
            .music_player
            .tracks
            .into_iter()
            .map(|track| PublicMusicTrack {
                title: track.title,
                artist: track.artist,
                url: track.url,
                cover_url: track.cover_url,
            })
            .collect(),
    };
    let assistant = PublicAssistantConfig {
        enabled: appearance.assistant.enabled,
        name: appearance.assistant.name,
        subtitle: appearance.assistant.subtitle,
        greeting: appearance.assistant.greeting,
        avatar_preset: appearance.assistant.avatar_preset.as_str().to_owned(),
        avatar_url: appearance.assistant.avatar_url,
        ai_qa_enabled: appearance.assistant.ai_qa_enabled && related_articles_enabled,
    };
    Ok(json_with_cache(
        &PublicSiteResponse {
            site_name: settings.site_name,
            site_description: settings.site_description,
            site_url: settings.site_url,
            logo_url: settings.logo_url,
            favicon_url,
            color_scheme,
            list_density,
            code_theme: appearance.code_theme.map(|theme| theme.as_str().to_owned()),
            code_theme_always_dark: appearance.code_theme_always_dark,
            icp_text: settings.icp_text,
            police_text: settings.police_text,
            default_cover_url: settings.default_cover_url,
            social_links,
            analytics,
            site_verification_token,
            captcha,
            comment_policy: settings.comment_policy.as_str().to_owned(),
            rss_full_text: settings.rss_full_text,
            related_articles_enabled,
            outdated_notice_days: settings.outdated_notice_days,
            license_text: settings.license_text,
            license_url: settings.license_url,
            subscription_enabled,
            music_player,
            assistant,
            created_at: settings.created_at,
        },
        CACHE_AGGREGATE,
    ))
}
