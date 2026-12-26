//! 管理后台跨内容搜索的领域契约。
use async_trait::async_trait;
use thiserror::Error;
use time::OffsetDateTime;

/// 可搜索的后台资源类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdminResourceType {
    Article,
    Page,
    Journal,
    Gallery,
    Link,
    Media,
}

impl AdminResourceType {
    /// 返回与 API 和 SQL 共用的稳定标识。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Article => "article",
            Self::Page => "page",
            Self::Journal => "journal",
            Self::Gallery => "gallery",
            Self::Link => "link",
            Self::Media => "media",
        }
    }
}

/// 一条后台搜索结果；`url` 由 HTTP 层按资源类型生成。
#[derive(Debug, Clone)]
pub struct AdminSearchResult {
    pub resource_type: AdminResourceType,
    pub id: i64,
    pub title: String,
    pub excerpt: String,
    pub status: String,
    pub updated_at: OffsetDateTime,
}

/// 后台搜索领域错误。
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum AdminSearchError {
    #[error("admin search store unavailable")]
    StoreUnavailable,
}

/// 后台跨内容搜索存储契约。
#[async_trait]
pub trait AdminSearchRepository: Send + Sync {
    /// 搜索标题与摘要等公开管理字段，最多返回 `limit` 条。
    async fn search(
        &self,
        keyword: &str,
        limit: u32,
    ) -> Result<Vec<AdminSearchResult>, AdminSearchError>;
}
