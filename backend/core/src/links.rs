//! 友情链接域：分类可空，URL scheme 白名单（仅 http/https），active/inactive 状态与软删除。

use std::{fmt, str::FromStr};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::OffsetDateTime;

/// 友链状态：pending 待审、active 展示、inactive 暂停展示、rejected 已拒绝。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkStatus {
    Pending,
    Active,
    Inactive,
    Rejected,
}

impl LinkStatus {
    /// 返回状态的小写字符串标识，与数据库 `status` 列取值一致。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Active => "active",
            Self::Inactive => "inactive",
            Self::Rejected => "rejected",
        }
    }
}

impl fmt::Display for LinkStatus {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for LinkStatus {
    type Err = LinkError;

    /// 解析状态字符串；未知取值返回 `LinkError::InvalidStatus`。
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "pending" => Ok(Self::Pending),
            "active" => Ok(Self::Active),
            "inactive" => Ok(Self::Inactive),
            "rejected" => Ok(Self::Rejected),
            _ => Err(LinkError::InvalidStatus),
        }
    }
}

/// 友链实体。
#[derive(Debug, Clone)]
pub struct Link {
    pub id: i64,
    pub category_id: Option<i64>,
    pub title: String,
    pub url: String,
    pub icon_url: Option<String>,
    pub feed_url: Option<String>,
    /// 申请人邮箱（仅管理端可见，严禁投影到 Public API）。
    pub owner_email: Option<String>,
    pub description: String,
    pub status: LinkStatus,
    pub health_status: String,
    pub last_http_status: Option<i32>,
    pub last_checked_at: Option<OffsetDateTime>,
    pub sort_order: i32,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
}

/// 友链朋友圈 RSS 聚合条目。
#[derive(Debug, Clone)]
pub struct LinkFeedItem {
    pub id: i64,
    pub link_id: i64,
    pub link_title: String,
    pub link_url: String,
    pub link_icon_url: Option<String>,
    pub title: String,
    pub url: String,
    pub summary: String,
    pub published_at: OffsetDateTime,
}

#[derive(Debug, Clone)]
pub struct NewLinkFeedItem {
    pub guid: String,
    pub title: String,
    pub url: String,
    pub summary: String,
    pub published_at: OffsetDateTime,
}

/// 新建友链入参。
#[derive(Debug, Clone)]
pub struct NewLink {
    pub category_id: Option<i64>,
    pub title: String,
    pub url: String,
    pub icon_url: Option<String>,
    pub feed_url: Option<String>,
    pub owner_email: Option<String>,
    pub description: String,
    pub status: LinkStatus,
    pub sort_order: i32,
}

/// 友链更新入参（全量字段）。
#[derive(Debug, Clone)]
pub struct LinkUpdate {
    pub category_id: Option<i64>,
    pub title: String,
    pub url: String,
    pub icon_url: Option<String>,
    pub feed_url: Option<String>,
    pub owner_email: Option<String>,
    pub description: String,
    pub status: LinkStatus,
    pub sort_order: i32,
}

/// 友链列表查询参数。
#[derive(Debug, Clone, Default)]
pub struct LinkListQuery {
    pub page: u32,
    pub page_size: u32,
    pub category_id: Option<i64>,
    pub status: Option<LinkStatus>,
    pub keyword: Option<String>,
}

/// 分页友链列表。
#[derive(Debug, Clone)]
pub struct LinkPage {
    pub items: Vec<Link>,
    pub total: i64,
    pub page: u32,
    pub page_size: u32,
}

/// 友链领域错误。
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum LinkError {
    #[error("invalid link status")]
    InvalidStatus,
    #[error("link url must use http or https scheme")]
    InvalidUrl,
    #[error("link title must contain 1 to 100 characters")]
    InvalidTitle,
    #[error("link not found")]
    NotFound,
    #[error("link conflict")]
    Conflict,
    #[error("link store unavailable")]
    StoreUnavailable,
}

/// 友链 URL 校验：只允许 http/https 且包含非空 Host，拒绝空白与控制字符，防止 javascript: 等危险 scheme 注入。
pub fn validate_url(value: &str) -> Result<(), LinkError> {
    let value = value.trim();
    let length = value.chars().count();
    if !(1..=2048).contains(&length)
        || value
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return Err(LinkError::InvalidUrl);
    }
    let lower = value.to_ascii_lowercase();
    let rest = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
        .ok_or(LinkError::InvalidUrl)?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.starts_with(':') {
        return Err(LinkError::InvalidUrl);
    }
    Ok(())
}

/// 友链标题校验。
pub fn validate_title(value: &str) -> Result<(), LinkError> {
    let length = value.trim().chars().count();
    if !(1..=100).contains(&length) {
        return Err(LinkError::InvalidTitle);
    }
    Ok(())
}

/// 友链 Repository 接口，由 infra 层实现。
#[async_trait]
pub trait LinkRepository: Send + Sync {
    /// 创建友链。
    async fn create(&self, link: NewLink) -> Result<Link, LinkError>;

    /// 按 ID 查找（Admin 端，排除已软删除）。
    async fn find(&self, link_id: i64) -> Result<Option<Link>, LinkError>;

    /// 分页列表查询（Admin 端）。
    async fn list(&self, query: LinkListQuery) -> Result<LinkPage, LinkError>;

    /// 公开友链列表（Public 端，仅 active，按 sort_order, id 排序）。
    async fn list_public(&self) -> Result<Vec<Link>, LinkError>;

    /// 更新友链。
    async fn update(&self, link_id: i64, update: LinkUpdate) -> Result<Link, LinkError>;

    /// 软删除友链。
    async fn delete(&self, link_id: i64) -> Result<(), LinkError>;

    /// 检查是否已存在相同规范化 URL 的 `pending` 或 `active` 友链（防重复申请）。
    async fn exists_active_or_pending_by_url(&self, _url: &str) -> Result<bool, LinkError> {
        Ok(false)
    }

    /// 更新友链探活结果。
    async fn update_health(
        &self,
        _link_id: i64,
        _health_status: &str,
        _http_status: Option<i32>,
    ) -> Result<(), LinkError> {
        Ok(())
    }

    /// 批量写入某友链的 RSS 聚合条目并裁剪保留最新 `keep_per_link` 条。
    async fn upsert_feed_items(
        &self,
        _link_id: i64,
        _items: &[NewLinkFeedItem],
        _keep_per_link: i64,
    ) -> Result<usize, LinkError> {
        Ok(0)
    }

    /// 分页查询朋友圈 RSS 聚合动态（仅 `active` 友链）。
    async fn list_feed_items(
        &self,
        _page: u32,
        _page_size: u32,
    ) -> Result<(Vec<LinkFeedItem>, i64), LinkError> {
        Ok((Vec::new(), 0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_url_only_allows_http_schemes() {
        assert!(validate_url("https://example.com").is_ok());
        assert!(validate_url("http://example.com/path?q=1").is_ok());
        assert!(validate_url("HTTPS://EXAMPLE.COM").is_ok());
        assert_eq!(
            validate_url("javascript:alert(1)"),
            Err(LinkError::InvalidUrl)
        );
        assert_eq!(
            validate_url("ftp://example.com"),
            Err(LinkError::InvalidUrl)
        );
        assert_eq!(validate_url("//example.com"), Err(LinkError::InvalidUrl));
        assert_eq!(validate_url("https://"), Err(LinkError::InvalidUrl));
        assert_eq!(validate_url("https:///path"), Err(LinkError::InvalidUrl));
        assert_eq!(
            validate_url("https://exa mple.com"),
            Err(LinkError::InvalidUrl)
        );
        assert_eq!(validate_url(""), Err(LinkError::InvalidUrl));
    }

    #[test]
    fn link_status_parses_only_known_values() {
        assert_eq!("active".parse(), Ok(LinkStatus::Active));
        assert_eq!("inactive".parse(), Ok(LinkStatus::Inactive));
        assert_eq!(
            "enabled".parse::<LinkStatus>(),
            Err(LinkError::InvalidStatus)
        );
    }
}
