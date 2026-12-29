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
    Media,
    Backup,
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
            Self::Media => "media",
            Self::Backup => "backup",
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
            "media" => Ok(Self::Media),
            "backup" => Ok(Self::Backup),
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

/// 单首背景音乐条目（公开站迷你音乐播放器预设歌单）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MusicTrackSetting {
    /// 曲目标题（1–60 字符）。
    pub title: String,
    /// 歌手/艺术家（可选，≤ 60 字符）。
    pub artist: Option<String>,
    /// 音频绝对 http/https URL（≤ 512 字符）。
    pub url: String,
    /// 封面图片绝对 http/https URL（可选，≤ 512 字符）。
    pub cover_url: Option<String>,
}

/// 公开站左下角迷你音乐播放器设置。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MusicPlayerSettings {
    /// 是否在公开站显示迷你音乐播放器（默认 false）。
    pub enabled: bool,
    /// 默认是否展开播放面板（默认 false 折叠为圆形按钮；绝不自动播放）。
    pub default_expanded: bool,
    /// 后台预设歌单（最多 30 首）。
    pub tracks: Vec<MusicTrackSetting>,
}

impl MusicPlayerSettings {
    pub const MAX_TRACKS: usize = 30;
    pub const MAX_TEXT_CHARS: usize = 60;
    pub const MAX_URL_CHARS: usize = 512;

    /// 归一化字符串字段（trim 空白，可选字段空串转 None）。
    pub fn normalize(&mut self) {
        for track in &mut self.tracks {
            track.title = track.title.trim().to_owned();
            track.artist = normalize_opt_string(track.artist.take());
            track.url = track.url.trim().to_owned();
            track.cover_url = normalize_opt_string(track.cover_url.take());
        }
    }

    /// 校验歌单数量、标题长度与音频/封面 URL 安全性。
    pub fn validate(&self) -> Result<(), SettingError> {
        if self.tracks.len() > Self::MAX_TRACKS {
            return Err(SettingError::Validation);
        }
        for track in &self.tracks {
            let title_len = track.title.trim().chars().count();
            if title_len == 0 || title_len > Self::MAX_TEXT_CHARS {
                return Err(SettingError::Validation);
            }
            if let Some(artist) = track.artist.as_deref()
                && artist.trim().chars().count() > Self::MAX_TEXT_CHARS
            {
                return Err(SettingError::Validation);
            }
            let url = track.url.trim();
            if url.chars().count() > Self::MAX_URL_CHARS || !is_absolute_http_url(url) {
                return Err(SettingError::Validation);
            }
            if let Some(cover_url) = track.cover_url.as_deref()
                && !cover_url.trim().is_empty()
                && (cover_url.chars().count() > Self::MAX_URL_CHARS
                    || !is_absolute_http_url(cover_url))
            {
                return Err(SettingError::Validation);
            }
        }
        Ok(())
    }
}

/// AI 虚拟导航助手内置形象预设（前端映射为对应矢量形象）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssistantAvatarPreset {
    #[default]
    Bubu,
    Cat,
    Robot,
    Sparkle,
}

impl AssistantAvatarPreset {
    /// 返回形象预设的小写字符串标识。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Bubu => "bubu",
            Self::Cat => "cat",
            Self::Robot => "robot",
            Self::Sparkle => "sparkle",
        }
    }
}

/// 公开站右下角 AI 虚拟导航助手设置。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AssistantSettings {
    /// 是否在公开站展示导航助手悬浮按钮（默认 true）。
    pub enabled: bool,
    /// 助手昵称（1–16 字符，默认「布布」）。
    pub name: String,
    /// 面板副标题（可选，≤ 40 字符）。
    pub subtitle: Option<String>,
    /// 首次打开面板时的欢迎语（1–200 字符）。
    pub greeting: String,
    /// 内置形象预设。
    pub avatar_preset: AssistantAvatarPreset,
    /// 自定义头像 URL（可选，支持同源相对路径 `/...` 或绝对 http/https URL，优先于预设）。
    pub avatar_url: Option<String>,
    /// 是否允许助手调用 AI RAG 问答（仍受 AI 总开关、`smart_search` 与 Embedding 就绪态制约）。
    pub ai_qa_enabled: bool,
}

impl Default for AssistantSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            name: "布布".to_owned(),
            subtitle: None,
            greeting: "嗨～我是布布！想找哪篇文章、去哪个页面，或者直接问我问题都可以哦。"
                .to_owned(),
            avatar_preset: AssistantAvatarPreset::Bubu,
            avatar_url: None,
            ai_qa_enabled: true,
        }
    }
}

impl AssistantSettings {
    pub const MAX_NAME_CHARS: usize = 16;
    pub const MAX_SUBTITLE_CHARS: usize = 40;
    pub const MAX_GREETING_CHARS: usize = 200;
    pub const MAX_AVATAR_URL_CHARS: usize = 512;

    /// 归一化字符串字段（trim 空白，可选字段空串转 None）。
    pub fn normalize(&mut self) {
        let name = self.name.trim();
        self.name = if name.is_empty() {
            "布布".to_owned()
        } else {
            name.to_owned()
        };
        self.subtitle = normalize_opt_string(self.subtitle.take());
        let greeting = self.greeting.trim();
        self.greeting = if greeting.is_empty() {
            Self::default().greeting
        } else {
            greeting.to_owned()
        };
        self.avatar_url = normalize_opt_string(self.avatar_url.take());
    }

    /// 校验助手昵称、副标题、欢迎语与自定义头像 URL 合法性。
    pub fn validate(&self) -> Result<(), SettingError> {
        let name_len = self.name.trim().chars().count();
        if name_len == 0 || name_len > Self::MAX_NAME_CHARS {
            return Err(SettingError::Validation);
        }
        if let Some(subtitle) = self.subtitle.as_deref()
            && subtitle.trim().chars().count() > Self::MAX_SUBTITLE_CHARS
        {
            return Err(SettingError::Validation);
        }
        let greeting_len = self.greeting.trim().chars().count();
        if greeting_len == 0 || greeting_len > Self::MAX_GREETING_CHARS {
            return Err(SettingError::Validation);
        }
        if let Some(avatar_url) = self.avatar_url.as_deref()
            && !avatar_url.trim().is_empty()
            && (avatar_url.chars().count() > Self::MAX_AVATAR_URL_CHARS
                || !is_safe_media_or_http_url(avatar_url))
        {
            return Err(SettingError::Validation);
        }
        Ok(())
    }
}

/// 允许绝对 http/https URL 或单斜杠同源相对路径（拒绝 `//host` 与 `javascript:`）。
fn is_safe_media_or_http_url(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.starts_with('/') && !trimmed.starts_with("//") {
        return !trimmed.contains(char::is_whitespace);
    }
    is_absolute_http_url(trimmed)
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
    /// 公开站左下角迷你音乐播放器设置。
    pub music_player: MusicPlayerSettings,
    /// 公开站右下角 AI 虚拟导航助手设置。
    pub assistant: AssistantSettings,
}

impl AppearanceSettings {
    /// 归一化嵌套的音乐播放器与助手设置。
    pub fn normalize(&mut self) {
        self.music_player.normalize();
        self.assistant.normalize();
    }

    /// 校验嵌套的音乐播放器与助手设置。
    pub fn validate(&self) -> Result<(), SettingError> {
        self.music_player.validate()?;
        self.assistant.validate()?;
        Ok(())
    }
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

/// 人机验证作用域白名单：公开评论、友链申请、密码文章解锁、站内 AI 问答、邮件订阅与后台登录。
pub const CAPTCHA_ALLOWED_SCOPES: &[&str] = &[
    "comment",
    "link_apply",
    "article_unlock",
    "search_ask",
    "subscription",
    "login",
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
    /// 启用验证的作用域（白名单：`comment` / `link_apply` / `article_unlock` / `search_ask` / `subscription` / `login`）。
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

/// 媒体上传自动处理配置：EXIF 剥离、智能 WebP 转换、大图限宽与缩略图预生成。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MediaProcessingSettings {
    /// 上传时自动剥离 EXIF / XMP / tEXt 等元数据（保护拍摄 GPS 等隐私）。
    pub strip_exif: bool,
    /// 上传时尝试转为 WebP（仅当转换后体积更小时生效，避免无损 WebP 撑大 JPEG 照片）。
    pub auto_webp: bool,
    /// JPEG 重编码质量（60–95）。
    pub jpeg_quality: u8,
    /// 上传原图最大宽度限制（像素，320–8192）；None 表示不限制。
    pub max_width: Option<u32>,
    /// 本地存储时是否在上传完成后立即预生成常用宽度缩略图。
    pub pregenerate_thumbnails: bool,
    /// 预生成缩略图宽度列表（最多 5 档，范围 16–1200）。
    pub thumbnail_widths: Vec<u32>,
}

impl Default for MediaProcessingSettings {
    fn default() -> Self {
        Self {
            strip_exif: true,
            auto_webp: false,
            jpeg_quality: 85,
            max_width: None,
            pregenerate_thumbnails: true,
            thumbnail_widths: vec![480, 768],
        }
    }
}

impl MediaProcessingSettings {
    pub const MIN_JPEG_QUALITY: u8 = 60;
    pub const MAX_JPEG_QUALITY: u8 = 95;
    pub const MIN_MAX_WIDTH: u32 = 320;
    pub const MAX_MAX_WIDTH: u32 = 8192;
    pub const MIN_THUMB_WIDTH: u32 = 16;
    pub const MAX_THUMB_WIDTH: u32 = 1200;
    pub const MAX_THUMB_PRESETS: usize = 5;

    /// 归一化缩略图宽度列表：升序排列并去重。
    pub fn normalize(&mut self) {
        self.thumbnail_widths.sort_unstable();
        self.thumbnail_widths.dedup();
    }

    /// 校验参数范围；非法值返回 `SettingError::Validation`。
    pub fn validate(&self) -> Result<(), SettingError> {
        if !(Self::MIN_JPEG_QUALITY..=Self::MAX_JPEG_QUALITY).contains(&self.jpeg_quality) {
            return Err(SettingError::Validation);
        }
        if let Some(max_width) = self.max_width
            && !(Self::MIN_MAX_WIDTH..=Self::MAX_MAX_WIDTH).contains(&max_width)
        {
            return Err(SettingError::Validation);
        }
        if self.thumbnail_widths.len() > Self::MAX_THUMB_PRESETS {
            return Err(SettingError::Validation);
        }
        if self
            .thumbnail_widths
            .iter()
            .any(|w| !(Self::MIN_THUMB_WIDTH..=Self::MAX_THUMB_WIDTH).contains(w))
        {
            return Err(SettingError::Validation);
        }
        Ok(())
    }
}

/// 备份 S3 异地同步目标（已剥离空值校验）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupS3Target {
    pub endpoint: String,
    pub bucket: String,
    pub region: String,
    pub prefix: String,
    pub access_key: String,
    pub secret_key: String,
    pub path_style: bool,
}

/// 整站备份调度与异地 S3 同步设置；`s3_secret_key` 为 write-only Secret。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BackupSettings {
    /// 是否启用定时自动备份。
    pub schedule_enabled: bool,
    /// 自动备份间隔（小时，1–720）。
    pub schedule_interval_hours: u32,
    /// 间隔 ≥ 24 小时时的目标触发小时（UTC 0–23）。
    pub schedule_hour_utc: u8,
    /// 本地保留的 Ready 备份份数（1–50）。
    pub retention_count: u32,
    /// 是否启用 S3 兼容对象存储异地同步。
    pub s3_enabled: bool,
    /// S3 Endpoint URL（绝对 http/https 地址）。
    pub s3_endpoint: Option<String>,
    /// S3 Bucket 名称。
    pub s3_bucket: Option<String>,
    /// S3 Region，默认 `us-east-1`。
    pub s3_region: String,
    /// S3 对象前缀（相对路径，不得含 `..` 或前导 `/`）。
    pub s3_prefix: String,
    /// S3 Access Key ID。
    pub s3_access_key: Option<String>,
    /// S3 Secret Access Key（write-only，GET 永不回传明文）。
    pub s3_secret_key: Option<String>,
    /// 是否使用 Path-Style 访问（MinIO/自建 S3 通常需开启）。
    pub s3_path_style: bool,
    /// 远端 S3 保留的已同步备份份数（1–100）。
    pub s3_retention_count: u32,
}

impl Default for BackupSettings {
    fn default() -> Self {
        Self {
            schedule_enabled: false,
            schedule_interval_hours: 24,
            schedule_hour_utc: 2,
            retention_count: 5,
            s3_enabled: false,
            s3_endpoint: None,
            s3_bucket: None,
            s3_region: "us-east-1".to_owned(),
            s3_prefix: "aries-backups".to_owned(),
            s3_access_key: None,
            s3_secret_key: None,
            s3_path_style: true,
            s3_retention_count: 10,
        }
    }
}

impl BackupSettings {
    pub const MIN_INTERVAL_HOURS: u32 = 1;
    pub const MAX_INTERVAL_HOURS: u32 = 720;
    pub const MIN_RETENTION: u32 = 1;
    pub const MAX_LOCAL_RETENTION: u32 = 50;
    pub const MAX_REMOTE_RETENTION: u32 = 100;

    /// 归一化字符串字段（trim 空白与前缀斜杠）。
    pub fn normalize(&mut self) {
        self.s3_endpoint = normalize_opt_string(self.s3_endpoint.take());
        self.s3_bucket = normalize_opt_string(self.s3_bucket.take());
        self.s3_access_key = normalize_opt_string(self.s3_access_key.take());
        self.s3_secret_key = normalize_opt_string(self.s3_secret_key.take());
        let region = self.s3_region.trim();
        self.s3_region = if region.is_empty() {
            "us-east-1".to_owned()
        } else {
            region.to_owned()
        };
        self.s3_prefix = self.s3_prefix.trim().trim_matches('/').to_owned();
    }

    /// 校验调度周期、保留策略与 S3 目标配置。
    pub fn validate(&self) -> Result<(), SettingError> {
        if !(Self::MIN_INTERVAL_HOURS..=Self::MAX_INTERVAL_HOURS)
            .contains(&self.schedule_interval_hours)
        {
            return Err(SettingError::Validation);
        }
        if self.schedule_hour_utc > 23 {
            return Err(SettingError::Validation);
        }
        if !(Self::MIN_RETENTION..=Self::MAX_LOCAL_RETENTION).contains(&self.retention_count) {
            return Err(SettingError::Validation);
        }
        if !(Self::MIN_RETENTION..=Self::MAX_REMOTE_RETENTION).contains(&self.s3_retention_count) {
            return Err(SettingError::Validation);
        }
        if !is_safe_s3_prefix(&self.s3_prefix) {
            return Err(SettingError::Validation);
        }
        if let Some(endpoint) = self.s3_endpoint.as_deref()
            && !endpoint.trim().is_empty()
            && !is_absolute_http_url(endpoint)
        {
            return Err(SettingError::Validation);
        }
        if self.s3_enabled && self.s3_target().is_none() {
            return Err(SettingError::Validation);
        }
        Ok(())
    }

    /// 若 S3 配置完整且合法则构造同步目标；否则返回 `None`。
    pub fn s3_target(&self) -> Option<BackupS3Target> {
        let endpoint = self
            .s3_endpoint
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())?;
        if !is_absolute_http_url(endpoint) {
            return None;
        }
        let bucket = self
            .s3_bucket
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())?;
        let access_key = self
            .s3_access_key
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())?;
        let secret_key = self
            .s3_secret_key
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())?;
        let prefix = self.s3_prefix.trim().trim_matches('/');
        if !is_safe_s3_prefix(prefix) {
            return None;
        }
        let region = self.s3_region.trim();
        let region = if region.is_empty() {
            "us-east-1"
        } else {
            region
        };
        Some(BackupS3Target {
            endpoint: endpoint.to_owned(),
            bucket: bucket.to_owned(),
            region: region.to_owned(),
            prefix: prefix.to_owned(),
            access_key: access_key.to_owned(),
            secret_key: secret_key.to_owned(),
            path_style: self.s3_path_style,
        })
    }

    /// 构造远端对象 Key：`{prefix}/{file_name}` 或 `{file_name}`（前缀为空时）。
    pub fn remote_key_for(&self, file_name: &str) -> String {
        let prefix = self.s3_prefix.trim().trim_matches('/');
        if prefix.is_empty() {
            file_name.to_owned()
        } else {
            format!("{prefix}/{file_name}")
        }
    }
}

/// 可选字符串归一化：去除首尾空白，空串转 `None`。
fn normalize_opt_string(value: Option<String>) -> Option<String> {
    value.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
}

/// 校验 S3 前缀安全性：允许空串，非空时拒绝 `..`、前导 `/` 与非安全路径字符。
fn is_safe_s3_prefix(prefix: &str) -> bool {
    if prefix.is_empty() {
        return true;
    }
    if prefix.starts_with('/') || prefix.contains("..") || prefix.contains("//") {
        return false;
    }
    prefix
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_' | '.'))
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
    fn music_player_and_assistant_settings_validate() {
        let mut music = MusicPlayerSettings {
            enabled: true,
            default_expanded: false,
            tracks: vec![MusicTrackSetting {
                title: "  City Lights  ".to_owned(),
                artist: Some("  Lofi Artist  ".to_owned()),
                url: " https://cdn.example.com/music/track.mp3 ".to_owned(),
                cover_url: Some("  ".to_owned()),
            }],
        };
        music.normalize();
        assert_eq!(music.tracks[0].title, "City Lights");
        assert_eq!(music.tracks[0].artist.as_deref(), Some("Lofi Artist"));
        assert_eq!(music.tracks[0].cover_url, None);
        assert_eq!(music.validate(), Ok(()));

        let bad_music = MusicPlayerSettings {
            enabled: true,
            default_expanded: false,
            tracks: vec![MusicTrackSetting {
                title: "Bad".to_owned(),
                artist: None,
                url: "javascript:alert(1)".to_owned(),
                cover_url: None,
            }],
        };
        assert_eq!(bad_music.validate(), Err(SettingError::Validation));

        let mut assistant = AssistantSettings {
            name: "  小熊布布  ".to_owned(),
            avatar_url: Some("/api/media/files/bubu.png".to_owned()),
            ..AssistantSettings::default()
        };
        assistant.normalize();
        assert_eq!(assistant.name, "小熊布布");
        assert_eq!(assistant.validate(), Ok(()));

        let bad_assistant = AssistantSettings {
            avatar_url: Some("//evil.example.com/a.png".to_owned()),
            ..AssistantSettings::default()
        };
        assert_eq!(bad_assistant.validate(), Err(SettingError::Validation));
    }

    #[test]
    fn setting_group_parses_only_known_values() {
        assert_eq!("appearance".parse(), Ok(SettingGroup::Appearance));
        assert_eq!("email".parse(), Ok(SettingGroup::Email));
        assert_eq!("integrations".parse(), Ok(SettingGroup::Integrations));
        assert_eq!("ai".parse(), Ok(SettingGroup::Ai));
        assert_eq!("social".parse(), Ok(SettingGroup::Social));
        assert_eq!("media".parse(), Ok(SettingGroup::Media));
        assert_eq!("backup".parse(), Ok(SettingGroup::Backup));
        assert_eq!(
            "site".parse::<SettingGroup>(),
            Err(SettingError::InvalidGroup)
        );
    }

    #[test]
    fn media_processing_settings_defaults_normalize_and_validate() {
        let mut settings = MediaProcessingSettings::default();
        assert!(settings.strip_exif);
        assert!(!settings.auto_webp);
        assert_eq!(settings.jpeg_quality, 85);
        assert_eq!(settings.validate(), Ok(()));

        settings.thumbnail_widths = vec![768, 480, 768];
        settings.normalize();
        assert_eq!(settings.thumbnail_widths, vec![480, 768]);

        let bad_quality = MediaProcessingSettings {
            jpeg_quality: 50,
            ..MediaProcessingSettings::default()
        };
        assert_eq!(bad_quality.validate(), Err(SettingError::Validation));

        let bad_max_width = MediaProcessingSettings {
            max_width: Some(100),
            ..MediaProcessingSettings::default()
        };
        assert_eq!(bad_max_width.validate(), Err(SettingError::Validation));

        let too_many_widths = MediaProcessingSettings {
            thumbnail_widths: vec![160, 320, 480, 640, 768, 1200],
            ..MediaProcessingSettings::default()
        };
        assert_eq!(too_many_widths.validate(), Err(SettingError::Validation));

        let bad_width = MediaProcessingSettings {
            thumbnail_widths: vec![8],
            ..MediaProcessingSettings::default()
        };
        assert_eq!(bad_width.validate(), Err(SettingError::Validation));
    }

    #[test]
    fn backup_settings_validate_schedule_prefix_and_s3_target() {
        let defaults = BackupSettings::default();
        assert!(!defaults.schedule_enabled);
        assert!(!defaults.s3_enabled);
        assert_eq!(defaults.validate(), Ok(()));
        assert_eq!(defaults.s3_target(), None);
        assert_eq!(
            defaults.remote_key_for("backup.zip"),
            "aries-backups/backup.zip"
        );

        let missing_creds = BackupSettings {
            s3_enabled: true,
            s3_endpoint: Some("https://s3.example.com".to_owned()),
            ..BackupSettings::default()
        };
        assert_eq!(missing_creds.validate(), Err(SettingError::Validation));

        let bad_prefix = BackupSettings {
            s3_prefix: "../escape".to_owned(),
            ..BackupSettings::default()
        };
        assert_eq!(bad_prefix.validate(), Err(SettingError::Validation));

        let mut valid_s3 = BackupSettings {
            s3_enabled: true,
            s3_endpoint: Some(" https://r2.example.com ".to_owned()),
            s3_bucket: Some(" blog-backups ".to_owned()),
            s3_prefix: "/prod/aries/".to_owned(),
            s3_access_key: Some("ak".to_owned()),
            s3_secret_key: Some("sk".to_owned()),
            ..BackupSettings::default()
        };
        valid_s3.normalize();
        assert_eq!(valid_s3.validate(), Ok(()));
        assert_eq!(valid_s3.s3_prefix, "prod/aries");
        assert!(valid_s3.s3_target().is_some());
        assert_eq!(valid_s3.remote_key_for("a.zip"), "prod/aries/a.zip");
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
    fn login_captcha_scope_is_allowed_and_scoped() {
        let enabled = IntegrationSettings {
            captcha_provider: Some(CaptchaProvider::Altcha),
            captcha_scopes: vec!["login".to_owned()],
            ..IntegrationSettings::default()
        };
        assert_eq!(enabled.validate(), Ok(()));
        assert!(enabled.requires_captcha("login"));
        assert!(!enabled.requires_captcha("comment"));

        let disabled_provider = IntegrationSettings {
            captcha_provider: Some(CaptchaProvider::None),
            captcha_scopes: vec!["login".to_owned()],
            ..IntegrationSettings::default()
        };
        assert!(!disabled_provider.requires_captcha("login"));

        let unknown_scope = IntegrationSettings {
            captcha_provider: Some(CaptchaProvider::Altcha),
            captcha_scopes: vec!["admin_login".to_owned()],
            ..IntegrationSettings::default()
        };
        assert_eq!(unknown_scope.validate(), Err(SettingError::Validation));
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
