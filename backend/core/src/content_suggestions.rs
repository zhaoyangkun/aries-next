//! AI 内链与内容巡检建议的领域契约。
use async_trait::async_trait;
use thiserror::Error;
use time::OffsetDateTime;

/// 建议状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuggestionStatus {
    Pending,
    Accepted,
    Dismissed,
    Resolved,
}

impl SuggestionStatus {
    /// 返回稳定数据库标识。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Accepted => "accepted",
            Self::Dismissed => "dismissed",
            Self::Resolved => "resolved",
        }
    }
}

/// 内容建议记录。
#[derive(Debug, Clone)]
pub struct ContentSuggestion {
    pub id: i64,
    pub article_id: i64,
    pub article_title: String,
    pub kind: String,
    pub severity: String,
    pub status: SuggestionStatus,
    pub source_excerpt: String,
    pub suggested_anchor: String,
    pub target_article_id: Option<i64>,
    pub target_slug: Option<String>,
    pub message: String,
    pub reason: String,
    pub content_hash: String,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
}

/// 新建或重新检测一条建议。
#[derive(Debug, Clone)]
pub struct NewContentSuggestion {
    pub article_id: i64,
    pub kind: String,
    pub severity: String,
    pub source_excerpt: String,
    pub suggested_anchor: String,
    pub target_article_id: Option<i64>,
    pub message: String,
    pub reason: String,
    pub content_hash: String,
    pub created_by: Option<i64>,
}

/// 建议分页结果。
#[derive(Debug, Clone)]
pub struct SuggestionPage {
    pub items: Vec<ContentSuggestion>,
    pub total: i64,
    pub page: u32,
    pub page_size: u32,
}

/// 内容建议领域错误。
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum SuggestionError {
    #[error("content suggestion not found")]
    NotFound,
    #[error("content suggestion store unavailable")]
    StoreUnavailable,
}

/// 内容建议存储契约。
#[async_trait]
pub trait ContentSuggestionRepository: Send + Sync {
    /// Upsert 当前内容 Hash 下的建议；Dismissed 建议不自动复活。
    async fn record(
        &self,
        input: NewContentSuggestion,
    ) -> Result<ContentSuggestion, SuggestionError>;
    /// 按文章、类型与状态分页查询。
    async fn list(
        &self,
        article_id: Option<i64>,
        kind: Option<String>,
        status: Option<SuggestionStatus>,
        page: u32,
        page_size: u32,
    ) -> Result<SuggestionPage, SuggestionError>;
    /// 将 Pending 建议标记为 Accepted 或 Dismissed。
    async fn set_status(
        &self,
        id: i64,
        status: SuggestionStatus,
    ) -> Result<ContentSuggestion, SuggestionError>;
    /// 新一轮确定性巡检开始时，将旧 Pending 发现标为 Resolved；当前发现随后重新 Upsert。
    async fn resolve_pending(
        &self,
        article_id: i64,
        kinds: &[String],
    ) -> Result<(), SuggestionError>;
}
