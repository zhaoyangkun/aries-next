//! 设置分组域：appearance / email / integrations / ai / social 五组结构化 JSONB 配置。
//! Secret 字段（如 smtp_password）为 write-only：infra 只负责存取 payload，
//! 读取时由 HTTP 层转换为 `*_set: bool`，不回向客户端暴露明文（Phase 06 §3）。

use std::{fmt, str::FromStr};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::OffsetDateTime;

/// 设置分组标识，与 `setting_groups.grp` 的 CHECK 一一对应。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingGroup {
    Appearance,
    Email,
    Integrations,
    Ai,
    Social,
    Subscription,
}

impl SettingGroup {
    /// 返回分组的小写字符串标识，与数据库 `grp` 列取值一致。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Appearance => "appearance",
            Self::Email => "email",
            Self::Integrations => "integrations",
            Self::Ai => "ai",
            Self::Social => "social",
            Self::Subscription => "subscription",
        }
    }
}

impl fmt::Display for SettingGroup {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for SettingGroup {
    type Err = SettingError;

    /// 解析分组字符串；未知取值返回 `SettingError::InvalidGroup`。
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "appearance" => Ok(Self::Appearance),
            "email" => Ok(Self::Email),
            "integrations" => Ok(Self::Integrations),
            "ai" => Ok(Self::Ai),
            "social" => Ok(Self::Social),
            "subscription" => Ok(Self::Subscription),
            _ => Err(SettingError::InvalidGroup),
        }
    }
}

/// 颜色偏好：跟随系统 / 固定亮色 / 固定暗色。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColorSchemePreference {
    System,
    Light,
    Dark,
}

/// 文章列表密度。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ListDensity {
    Comfortable,
    Compact,
}

/// Markdown 代码块高亮主题配对（每个枚举值对应一组固定的 Shiki 亮色 + 暗色主题）。
/// 枚举键由后端白名单约束，前端按白名单映射到具体 Shiki 主题模块，避免任意模块路径加载。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CodeHighlightTheme {
    Github,
    Vitesse,
    Atom,
    Catppuccin,
    Solarized,
    RosePine,
    Ayu,
    Material,
}

impl CodeHighlightTheme {
    /// 返回主题配对的小写字符串标识，与前端映射表键一致。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Github => "github",
            Self::Vitesse => "vitesse",
            Self::Atom => "atom",
            Self::Catppuccin => "catppuccin",
            Self::Solarized => "solarized",
            Self::RosePine => "rose_pine",
            Self::Ayu => "ayu",
            Self::Material => "material",
        }
    }
}

/// 外观设置：只存结构化字段，禁止任意 Script/head_content 注入（Phase 06 §6）。
/// `#[serde(default)]` 允许 jsonb 中缺省字段，便于增量演进。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceSettings {
    pub logo_url: Option<String>,
    pub favicon_url: Option<String>,
    pub color_scheme: Option<ColorSchemePreference>,
    pub list_density: Option<ListDensity>,
    pub code_theme: Option<CodeHighlightTheme>,
    /// 代码块是否始终使用暗色高亮主题（即使站点处于亮色模式），默认 false。
    pub code_theme_always_dark: bool,
}

/// 邮件设置：`smtp_password` 为 write-only secret——
/// PUT 省略/null 表示保持不变，空字符串表示清除；GET 永不回传明文。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EmailSettings {
    pub enabled: bool,
    pub smtp_host: Option<String>,
    pub smtp_port: Option<u16>,
    pub smtp_username: Option<String>,
    pub smtp_password: Option<String>,
    pub from_address: Option<String>,
    pub from_name: Option<String>,
}

/// 统计服务商：支持隐私友好的 Umami / Plausible 以及传统 GA4。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnalyticsProvider {
    Ga4,
    Umami,
    Plausible,
}

impl AnalyticsProvider {
    /// 返回服务商的小写字符串标识。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ga4 => "ga4",
            Self::Umami => "umami",
            Self::Plausible => "plausible",
        }
    }
}

/// 人机验证提供商：关闭 / Cloudflare Turnstile / 自托管 Altcha（PoW）/ 自托管随机滑块拼图。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptchaProvider {
    None,
    Turnstile,
    Altcha,
    Slider,
}

impl CaptchaProvider {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Turnstile => "turnstile",
            Self::Altcha => "altcha",
            Self::Slider => "slider",
        }
    }
}

/// 人机验证作用域白名单：公开评论、友链申请、密码文章解锁、站内 AI 问答与邮件订阅。
pub const CAPTCHA_ALLOWED_SCOPES: &[&str] = &[
    "comment",
    "link_apply",
    "article_unlock",
    "search_ask",
    "subscription",
];

/// 第三方集成设置：受控 Integration Slot，仅结构化字段（禁止任意脚本片段注入）。
/// `turnstile_secret_key` 为 write-only Secret，GET 永不回传明文。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct IntegrationSettings {
    /// 统计服务商（留空且 `analytics_id` 非空时前端按 `ga4` 兼容处理）。
    pub analytics_provider: Option<AnalyticsProvider>,
    pub analytics_id: Option<String>,
    /// 自建 Umami / Plausible 实例脚本地址，必须是绝对 http/https URL。
    pub analytics_script_url: Option<String>,
    pub site_verification_token: Option<String>,
    /// 人机验证方案。
    pub captcha_provider: Option<CaptchaProvider>,
    pub turnstile_site_key: Option<String>,
    pub turnstile_secret_key: Option<String>,
    /// 启用验证的作用域（白名单：`comment` / `link_apply` / `article_unlock` / `search_ask`）。
    /// 空数组表示不启用任何作用域的验证。
    pub captcha_scopes: Vec<String>,
    /// 是否启用隐藏蜜罐字段校验（默认开启；缺省字段放行，仅非空触发拦截）。
    pub honeypot_enabled: bool,
    /// 表单最短填写耗时（秒）；0 表示关闭。
    pub min_submit_seconds: u32,
    /// 评论正文允许的最大链接数；None 表示不限制。
    pub comment_max_links: Option<u32>,
    /// 垃圾关键词黑名单（不区分大小写子串匹配）。
    pub spam_keywords: Vec<String>,
    /// 垃圾域名黑名单（匹配主域名及其子域名）。
    pub spam_domains: Vec<String>,
}

impl Default for IntegrationSettings {
    fn default() -> Self {
        Self {
            analytics_provider: None,
            analytics_id: None,
            analytics_script_url: None,
            site_verification_token: None,
            captcha_provider: None,
            turnstile_site_key: None,
            turnstile_secret_key: None,
            captcha_scopes: Vec::new(),
            honeypot_enabled: true,
            min_submit_seconds: 0,
            comment_max_links: None,
            spam_keywords: Vec::new(),
            spam_domains: Vec::new(),
        }
    }
}

impl IntegrationSettings {
    pub const MAX_ID_CHARS: usize = 128;
    pub const MAX_TOKEN_CHARS: usize = 128;
    pub const MAX_URL_CHARS: usize = 512;
    pub const MAX_MIN_SUBMIT_SECONDS: u32 = 60;
    pub const MAX_COMMENT_LINKS: u32 = 50;
    pub const MAX_SPAM_RULES: usize = 100;
    pub const MAX_SPAM_RULE_CHARS: usize = 64;

    /// 校验第三方集成与反垃圾配置：脚本地址仅允许 http/https 绝对 URL，ID 与验证 Token 仅允许安全字符集。
    pub fn validate(&self) -> Result<(), SettingError> {
        if let Some(id) = self.analytics_id.as_deref().map(str::trim)
            && !id.is_empty()
            && (id.chars().count() > Self::MAX_ID_CHARS || !is_safe_token(id))
        {
            return Err(SettingError::Validation);
        }
        if let Some(url) = self.analytics_script_url.as_deref().map(str::trim)
            && !url.is_empty()
            && (url.chars().count() > Self::MAX_URL_CHARS || !is_absolute_http_url(url))
        {
            return Err(SettingError::Validation);
        }
        if let Some(token) = self.site_verification_token.as_deref().map(str::trim)
            && !token.is_empty()
            && (token.chars().count() > Self::MAX_TOKEN_CHARS || !is_safe_token(token))
        {
            return Err(SettingError::Validation);
        }
        if let Some(site_key) = self.turnstile_site_key.as_deref().map(str::trim)
            && !site_key.is_empty()
            && (site_key.chars().count() > Self::MAX_TOKEN_CHARS || !is_safe_token(site_key))
        {
            return Err(SettingError::Validation);
        }
        for scope in &self.captcha_scopes {
            if !CAPTCHA_ALLOWED_SCOPES.contains(&scope.as_str()) {
                return Err(SettingError::Validation);
            }
        }
        if self.min_submit_seconds > Self::MAX_MIN_SUBMIT_SECONDS {
            return Err(SettingError::Validation);
        }
        if self
            .comment_max_links
            .is_some_and(|limit| limit > Self::MAX_COMMENT_LINKS)
        {
            return Err(SettingError::Validation);
        }
        validate_spam_rule_list(&self.spam_keywords)?;
        validate_spam_rule_list(&self.spam_domains)?;
        Ok(())
    }

    /// 判断指定作用域是否需要通过 Captcha 校验；`captcha_scopes` 为空时视为未启用任何作用域。
    pub fn requires_captcha(&self, scope: &str) -> bool {
        matches!(
            self.captcha_provider,
            Some(CaptchaProvider::Turnstile | CaptchaProvider::Altcha | CaptchaProvider::Slider)
        ) && self.captcha_scopes.iter().any(|s| s == scope)
    }
}

/// 校验反垃圾规则列表（关键词/域名）：条数与单项字符长度均有上限。
fn validate_spam_rule_list(items: &[String]) -> Result<(), SettingError> {
    if items.len() > IntegrationSettings::MAX_SPAM_RULES {
        return Err(SettingError::Validation);
    }
    for item in items {
        let len = item.trim().chars().count();
        if len == 0 || len > IntegrationSettings::MAX_SPAM_RULE_CHARS {
            return Err(SettingError::Validation);
        }
    }
    Ok(())
}

/// 限制 Token / 统计 ID 字符集，避免注入 HTML 属性或 URL 参数。
fn is_safe_token(value: &str) -> bool {
    value
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ':' | '/'))
}

/// 社交链接条目：公开端 footer 展示的外部站点链接（Owner 配置，公开只读投影）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SocialLink {
    /// 展示名，Trim 后 1–20 字符（如 `GitHub`）。
    pub name: String,
    /// 外部站点 http/https 绝对地址。
    pub url: String,
    /// 前端图标键；未知值由前端退化为通用链接图标。
    pub icon: Option<String>,
}

/// 社交链接设置：有序列表，展示顺序即数组顺序；全量覆盖更新。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SocialSettings {
    pub links: Vec<SocialLink>,
}

impl SocialSettings {
    pub const MAX_LINKS: usize = 10;
    pub const MAX_NAME_CHARS: usize = 20;
    pub const MAX_ICON_CHARS: usize = 20;

    /// 校验链接列表：数量上限、名称非空且限长、URL 必须是 http/https 绝对地址、按 URL 去重。
    pub fn validate(&self) -> Result<(), SettingError> {
        if self.links.len() > Self::MAX_LINKS {
            return Err(SettingError::Validation);
        }
        let mut seen = std::collections::HashSet::with_capacity(self.links.len());
        for link in &self.links {
            let name = link.name.trim();
            if name.is_empty() || name.chars().count() > Self::MAX_NAME_CHARS {
                return Err(SettingError::Validation);
            }
            if !is_absolute_http_url(&link.url) {
                return Err(SettingError::Validation);
            }
            let icon = link.icon.as_deref().map(str::trim).unwrap_or("");
            if icon.chars().count() > Self::MAX_ICON_CHARS {
                return Err(SettingError::Validation);
            }
            if !seen.insert(link.url.trim().to_owned()) {
                return Err(SettingError::Validation);
            }
        }
        Ok(())
    }
}

/// 保守的 http/https 绝对地址判断：显式 scheme + 非空 Host 段，
/// 拒绝协议相对（//host）与含空白字符的输入；足够挡住 javascript: 等非 http Scheme。
fn is_absolute_http_url(value: &str) -> bool {
    let value = value.trim();
    let host = value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("http://"));
    match host {
        Some(host) => {
            !host.is_empty()
                && !host.starts_with('/')
                && !host.contains(char::is_whitespace)
                && host.contains('.')
        }
        None => false,
    }
}

/// 设置分组记录：payload 为原始 jsonb，结构化类型由 HTTP 层反序列化校验。
#[derive(Debug, Clone)]
pub struct SettingGroupRecord {
    pub group: SettingGroup,
    pub payload: serde_json::Value,
    pub version: i32,
    pub updated_by: Option<i64>,
    pub updated_at: OffsetDateTime,
}

/// 设置更新入参：`expected_version` 用于乐观锁，过期提交返回 `Conflict`。
#[derive(Debug, Clone)]
pub struct SettingGroupUpdate {
    pub payload: serde_json::Value,
    pub expected_version: i32,
    pub updated_by: i64,
}

/// 设置分组领域错误。
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum SettingError {
    #[error("invalid setting group")]
    InvalidGroup,
    #[error("setting group not found")]
    NotFound,
    /// 乐观锁冲突：提交基于过期版本。
    #[error("setting version conflict")]
    Conflict,
    #[error("setting payload is invalid")]
    Validation,
    #[error("setting store unavailable")]
    StoreUnavailable,
}

/// 设置 Repository 接口，由 infra 层实现。
#[async_trait]
pub trait SettingRepository: Send + Sync {
    /// 读取分组设置；三组默认行由 Migration 预插，正常不会 miss。
    async fn get_group(&self, group: SettingGroup) -> Result<SettingGroupRecord, SettingError>;

    /// 更新分组设置（乐观锁）：版本不匹配返回 `Conflict`，成功后 version + 1。
    async fn update_group(
        &self,
        group: SettingGroup,
        update: SettingGroupUpdate,
    ) -> Result<SettingGroupRecord, SettingError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setting_group_parses_only_known_values() {
        assert_eq!("appearance".parse(), Ok(SettingGroup::Appearance));
        assert_eq!("email".parse(), Ok(SettingGroup::Email));
        assert_eq!("integrations".parse(), Ok(SettingGroup::Integrations));
        assert_eq!("ai".parse(), Ok(SettingGroup::Ai));
        assert_eq!("social".parse(), Ok(SettingGroup::Social));
        assert_eq!(
            "site".parse::<SettingGroup>(),
            Err(SettingError::InvalidGroup)
        );
    }

    #[test]
    fn appearance_settings_tolerate_missing_fields() {
        // jsonb 中缺省字段应反序列化为 None，而不是报错。
        let settings: AppearanceSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(settings, AppearanceSettings::default());

        let settings: AppearanceSettings =
            serde_json::from_str(r#"{"color_scheme": "dark", "list_density": "compact"}"#).unwrap();
        assert_eq!(settings.color_scheme, Some(ColorSchemePreference::Dark));
        assert_eq!(settings.list_density, Some(ListDensity::Compact));
        assert_eq!(settings.logo_url, None);
        assert_eq!(settings.code_theme, None);
        assert!(!settings.code_theme_always_dark);

        let settings: AppearanceSettings =
            serde_json::from_str(r#"{"code_theme_always_dark": true}"#).unwrap();
        assert!(settings.code_theme_always_dark);
    }

    #[test]
    fn code_highlight_theme_whitelists_pairs() {
        let settings: AppearanceSettings =
            serde_json::from_str(r#"{"code_theme": "rose_pine"}"#).unwrap();
        assert_eq!(settings.code_theme, Some(CodeHighlightTheme::RosePine));
        assert_eq!(
            settings.code_theme.map(CodeHighlightTheme::as_str),
            Some("rose_pine")
        );

        for theme in [
            CodeHighlightTheme::Github,
            CodeHighlightTheme::Vitesse,
            CodeHighlightTheme::Atom,
            CodeHighlightTheme::Catppuccin,
            CodeHighlightTheme::Solarized,
            CodeHighlightTheme::RosePine,
            CodeHighlightTheme::Ayu,
            CodeHighlightTheme::Material,
        ] {
            let json = serde_json::to_string(&theme).unwrap();
            let decoded: CodeHighlightTheme = serde_json::from_str(&json).unwrap();
            assert_eq!(decoded, theme);
            assert_eq!(format!("\"{}\"", theme.as_str()), json);
        }

        assert!(serde_json::from_str::<CodeHighlightTheme>(r#""custom-css""#).is_err());
    }

    #[test]
    fn email_settings_secret_roundtrips_through_jsonb() {
        let settings = EmailSettings {
            enabled: true,
            smtp_host: Some("smtp.example.com".to_owned()),
            smtp_port: Some(465),
            smtp_password: Some("secret".to_owned()),
            ..EmailSettings::default()
        };
        let json = serde_json::to_value(&settings).unwrap();
        let parsed: EmailSettings = serde_json::from_value(json).unwrap();
        assert_eq!(parsed, settings);
    }

    #[test]
    fn social_settings_validate_links() {
        let valid = SocialSettings {
            links: vec![
                SocialLink {
                    name: "GitHub".to_owned(),
                    url: "https://github.com/example".to_owned(),
                    icon: Some("github".to_owned()),
                },
                SocialLink {
                    name: "微博".to_owned(),
                    url: "http://weibo.com/example".to_owned(),
                    icon: None,
                },
            ],
        };
        assert_eq!(valid.validate(), Ok(()));

        // 空名称 / 超长名称
        let mut invalid = valid.clone();
        invalid.links[0].name = "  ".to_owned();
        assert_eq!(invalid.validate(), Err(SettingError::Validation));
        let mut invalid = valid.clone();
        invalid.links[0].name = "长".repeat(SocialSettings::MAX_NAME_CHARS + 1);
        assert_eq!(invalid.validate(), Err(SettingError::Validation));

        // 非 http(s) 绝对地址：javascript Scheme、协议相对、站内路径
        for bad_url in [
            "javascript:alert(1)",
            "//evil.example.com",
            "/about",
            "https://",
        ] {
            let mut invalid = valid.clone();
            invalid.links[0].url = bad_url.to_owned();
            assert_eq!(
                invalid.validate(),
                Err(SettingError::Validation),
                "{bad_url}"
            );
        }

        // URL 去重
        let mut invalid = valid.clone();
        invalid.links[1].url = invalid.links[0].url.clone();
        assert_eq!(invalid.validate(), Err(SettingError::Validation));

        // 数量上限
        let too_many = SocialSettings {
            links: (0..=SocialSettings::MAX_LINKS)
                .map(|index| SocialLink {
                    name: format!("S{index}"),
                    url: format!("https://example.com/{index}"),
                    icon: None,
                })
                .collect(),
        };
        assert_eq!(too_many.validate(), Err(SettingError::Validation));
    }

    #[test]
    fn social_settings_tolerate_missing_links() {
        // jsonb 缺省 links 字段应反序列化为空列表，而不是报错。
        let settings: SocialSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(settings, SocialSettings::default());
        assert_eq!(settings.validate(), Ok(()));
    }

    #[test]
    fn integration_captcha_scopes_empty_disables_all_scopes() {
        let settings = IntegrationSettings {
            captcha_provider: Some(CaptchaProvider::Altcha),
            captcha_scopes: Vec::new(),
            ..IntegrationSettings::default()
        };
        assert!(!settings.requires_captcha("comment"));
        assert!(!settings.requires_captcha("link_apply"));

        let scoped = IntegrationSettings {
            captcha_provider: Some(CaptchaProvider::Turnstile),
            captcha_scopes: vec!["article_unlock".to_owned(), "search_ask".to_owned()],
            ..IntegrationSettings::default()
        };
        assert!(scoped.requires_captcha("article_unlock"));
        assert!(scoped.requires_captcha("search_ask"));
        assert!(!scoped.requires_captcha("comment"));
        assert_eq!(scoped.validate(), Ok(()));

        let slider = IntegrationSettings {
            captcha_provider: Some(CaptchaProvider::Slider),
            captcha_scopes: vec!["comment".to_owned()],
            ..IntegrationSettings::default()
        };
        assert_eq!(CaptchaProvider::Slider.as_str(), "slider");
        assert!(slider.requires_captcha("comment"));
        assert!(!slider.requires_captcha("link_apply"));
        assert_eq!(slider.validate(), Ok(()));
    }

    #[test]
    fn integration_anti_spam_defaults_and_validation() {
        let parsed: IntegrationSettings = serde_json::from_str("{}").unwrap();
        assert!(parsed.honeypot_enabled);
        assert_eq!(parsed.min_submit_seconds, 0);
        assert_eq!(parsed.comment_max_links, None);
        assert_eq!(parsed.validate(), Ok(()));

        let invalid_scope = IntegrationSettings {
            captcha_scopes: vec!["unknown".to_owned()],
            ..IntegrationSettings::default()
        };
        assert_eq!(invalid_scope.validate(), Err(SettingError::Validation));

        let invalid_delay = IntegrationSettings {
            min_submit_seconds: IntegrationSettings::MAX_MIN_SUBMIT_SECONDS + 1,
            ..IntegrationSettings::default()
        };
        assert_eq!(invalid_delay.validate(), Err(SettingError::Validation));

        let invalid_keyword = IntegrationSettings {
            spam_keywords: vec!["   ".to_owned()],
            ..IntegrationSettings::default()
        };
        assert_eq!(invalid_keyword.validate(), Err(SettingError::Validation));
    }
}
