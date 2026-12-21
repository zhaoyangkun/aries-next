//! 专栏（Series）域：文章集合的有序组织与公开导航上下文。
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::OffsetDateTime;

/// 专栏发布状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SeriesStatus {
    Draft,
    Published,
}

impl SeriesStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Published => "published",
        }
    }
}

impl std::str::FromStr for SeriesStatus {
    type Err = SeriesError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "draft" => Ok(Self::Draft),
            "published" => Ok(Self::Published),
            _ => Err(SeriesError::InvalidStatus),
        }
    }
}

/// 专栏实体。
#[derive(Debug, Clone)]
pub struct Series {
    pub id: i64,
    pub slug: String,
    pub title: String,
    pub description: String,
    pub cover_url: Option<String>,
    pub status: SeriesStatus,
    pub sort_order: i32,
    pub article_count: i64,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
}

/// 专栏内文章项。
#[derive(Debug, Clone)]
pub struct SeriesArticleItem {
    pub article_id: i64,
    pub slug: String,
    pub title: String,
    pub summary: String,
    pub status: String,
    pub position: i32,
    pub published_at: Option<OffsetDateTime>,
}

/// 公开文章所属专栏上下文（用于文章详情页展示目录与上下篇）。
#[derive(Debug, Clone)]
pub struct ArticleSeriesContext {
    pub slug: String,
    pub title: String,
    pub total: i64,
    pub current_index: i64,
    pub articles: Vec<SeriesArticleItem>,
}

#[derive(Debug, Clone)]
pub struct NewSeries {
    pub slug: String,
    pub title: String,
    pub description: String,
    pub cover_url: Option<String>,
    pub status: SeriesStatus,
    pub sort_order: i32,
}

#[derive(Debug, Clone)]
pub struct SeriesUpdate {
    pub slug: String,
    pub title: String,
    pub description: String,
    pub cover_url: Option<String>,
    pub status: SeriesStatus,
    pub sort_order: i32,
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum SeriesError {
    #[error("invalid series status")]
    InvalidStatus,
    #[error("invalid series title")]
    InvalidTitle,
    #[error("invalid series slug")]
    InvalidSlug,
    #[error("series not found")]
    NotFound,
    #[error("series slug conflict")]
    Conflict,
    #[error("series store unavailable")]
    StoreUnavailable,
}

#[async_trait]
pub trait SeriesRepository: Send + Sync {
    async fn list_all(&self) -> Result<Vec<Series>, SeriesError>;
    async fn list_public(&self) -> Result<Vec<Series>, SeriesError>;
    async fn find(&self, id: i64) -> Result<Option<Series>, SeriesError>;
    async fn find_public_by_slug(&self, slug: &str) -> Result<Option<Series>, SeriesError>;
    async fn create(&self, input: NewSeries) -> Result<Series, SeriesError>;
    async fn update(&self, id: i64, input: SeriesUpdate) -> Result<Series, SeriesError>;
    async fn delete(&self, id: i64) -> Result<(), SeriesError>;
    async fn list_articles(
        &self,
        series_id: i64,
        published_only: bool,
    ) -> Result<Vec<SeriesArticleItem>, SeriesError>;
    async fn replace_articles(
        &self,
        series_id: i64,
        ordered_article_ids: &[i64],
    ) -> Result<(), SeriesError>;
    async fn contexts_for_article(
        &self,
        article_id: i64,
    ) -> Result<Vec<ArticleSeriesContext>, SeriesError>;
}
