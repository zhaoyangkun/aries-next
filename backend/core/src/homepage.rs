//! 首页内容策划的领域模型与存储契约。
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::OffsetDateTime;

use crate::content::Article;

/// 首页区块类型；新增类型必须同时提供公开渲染组件。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HomepageSectionKind {
    ManualArticles,
    LatestArticles,
    CategoryArticles,
}

impl HomepageSectionKind {
    /// 返回数据库与 API 共用的稳定标识。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ManualArticles => "manual_articles",
            Self::LatestArticles => "latest_articles",
            Self::CategoryArticles => "category_articles",
        }
    }
}

impl std::str::FromStr for HomepageSectionKind {
    type Err = HomepageError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "manual_articles" => Ok(Self::ManualArticles),
            "latest_articles" => Ok(Self::LatestArticles),
            "category_articles" => Ok(Self::CategoryArticles),
            _ => Err(HomepageError::Validation),
        }
    }
}

/// 首页区块实体。
#[derive(Debug, Clone)]
pub struct HomepageSection {
    pub id: i64,
    pub kind: HomepageSectionKind,
    pub title: String,
    pub subtitle: String,
    pub article_ids: Vec<i64>,
    pub category_id: Option<i64>,
    pub item_count: i32,
    pub position: i32,
    pub enabled: bool,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
}

/// 创建或完整更新首页区块的输入。
#[derive(Debug, Clone)]
pub struct HomepageSectionInput {
    pub kind: HomepageSectionKind,
    pub title: String,
    pub subtitle: String,
    pub article_ids: Vec<i64>,
    pub category_id: Option<i64>,
    pub item_count: i32,
    pub enabled: bool,
}

impl HomepageSectionInput {
    /// 校验区块字段互斥关系与数量限制。
    pub fn validate(&self) -> Result<(), HomepageError> {
        let valid = self.title.chars().count() <= 120
            && self.subtitle.chars().count() <= 300
            && (1..=12).contains(&self.item_count)
            && self.article_ids.len() <= 12
            && self.article_ids.iter().all(|id| *id > 0)
            && match self.kind {
                HomepageSectionKind::ManualArticles => {
                    !self.article_ids.is_empty() && self.category_id.is_none()
                }
                HomepageSectionKind::LatestArticles => {
                    self.article_ids.is_empty() && self.category_id.is_none()
                }
                HomepageSectionKind::CategoryArticles => {
                    self.article_ids.is_empty() && self.category_id.is_some()
                }
            };
        if valid {
            Ok(())
        } else {
            Err(HomepageError::Validation)
        }
    }
}

/// 已解析为公开文章的启用区块。
#[derive(Debug, Clone)]
pub struct PublicHomepageSection {
    pub section: HomepageSection,
    pub articles: Vec<Article>,
}

/// 首页策划领域错误。
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum HomepageError {
    #[error("homepage section payload is invalid")]
    Validation,
    #[error("homepage section not found")]
    NotFound,
    #[error("homepage section conflicts with existing content")]
    Conflict,
    #[error("homepage store unavailable")]
    StoreUnavailable,
}

/// 首页区块存储与公开解析契约。
#[async_trait]
pub trait HomepageRepository: Send + Sync {
    /// 按策划顺序列出全部区块。
    async fn list(&self) -> Result<Vec<HomepageSection>, HomepageError>;
    /// 创建区块。
    async fn create(&self, input: HomepageSectionInput) -> Result<HomepageSection, HomepageError>;
    /// 完整更新区块。
    async fn update(
        &self,
        id: i64,
        input: HomepageSectionInput,
    ) -> Result<HomepageSection, HomepageError>;
    /// 删除区块。
    async fn delete(&self, id: i64) -> Result<(), HomepageError>;
    /// 在同一事务内按完整 ID 列表重排。
    async fn reorder(&self, ids: Vec<i64>) -> Result<(), HomepageError>;
    /// 解析启用区块，只返回已发布文章。
    async fn list_public(&self) -> Result<Vec<PublicHomepageSection>, HomepageError>;
}
