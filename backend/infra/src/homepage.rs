//! 首页内容策划的 PostgreSQL 仓储与公开文章解析。
use std::collections::HashMap;

use aries_core::{
    content::{ContentRepository, PublicArticleQuery},
    homepage::{
        HomepageError, HomepageRepository, HomepageSection, HomepageSectionInput,
        HomepageSectionKind, PublicHomepageSection,
    },
};
use async_trait::async_trait;
use sqlx::{FromRow, PgPool, Postgres, Transaction};
use time::OffsetDateTime;

use crate::{
    content::PostgresContentRepository,
    logged::{logged_query, logged_query_as, logged_query_scalar},
};

/// PostgreSQL 首页策划仓储。
#[derive(Clone)]
pub struct PostgresHomepageRepository {
    pool: PgPool,
}

impl PostgresHomepageRepository {
    /// 创建首页策划仓储。
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    fn content(&self) -> PostgresContentRepository {
        PostgresContentRepository::new(self.pool.clone())
    }
}

#[derive(Debug, FromRow)]
struct SectionRow {
    id: i64,
    kind: String,
    title: String,
    subtitle: String,
    article_ids: sqlx::types::Json<Vec<i64>>,
    category_id: Option<i64>,
    item_count: i16,
    position: i32,
    enabled: bool,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
}

impl TryFrom<SectionRow> for HomepageSection {
    type Error = HomepageError;

    fn try_from(row: SectionRow) -> Result<Self, Self::Error> {
        let kind = match row.kind.as_str() {
            "manual_articles" => HomepageSectionKind::ManualArticles,
            "latest_articles" => HomepageSectionKind::LatestArticles,
            "category_articles" => HomepageSectionKind::CategoryArticles,
            _ => return Err(HomepageError::StoreUnavailable),
        };
        Ok(Self {
            id: row.id,
            kind,
            title: row.title,
            subtitle: row.subtitle,
            article_ids: row.article_ids.0,
            category_id: row.category_id,
            item_count: i32::from(row.item_count),
            position: row.position,
            enabled: row.enabled,
            created_at: row.created_at,
            updated_at: row.updated_at,
        })
    }
}

const COLUMNS: &str = "id, kind, title, subtitle, article_ids, category_id, item_count, \
    position, enabled, created_at, updated_at";

async fn validate_input(
    tx: &mut Transaction<'_, Postgres>,
    input: &HomepageSectionInput,
) -> Result<(), HomepageError> {
    input.validate()?;
    if let Some(category_id) = input.category_id {
        let exists = logged_query_scalar::<bool>(
            "SELECT EXISTS(SELECT 1 FROM categories WHERE id = $1 AND kind = 'article' AND deleted_at IS NULL)",
        )
        .bind(category_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(map_sqlx)?;
        if !exists {
            return Err(HomepageError::Validation);
        }
    }
    if !input.article_ids.is_empty() {
        let count = logged_query_scalar::<i64>(
            "SELECT count(DISTINCT id) FROM articles WHERE id = ANY($1) AND deleted_at IS NULL",
        )
        .bind(&input.article_ids)
        .fetch_one(&mut **tx)
        .await
        .map_err(map_sqlx)?;
        let mut ids = input.article_ids.clone();
        ids.sort_unstable();
        ids.dedup();
        if count != ids.len() as i64 {
            return Err(HomepageError::Validation);
        }
    }
    Ok(())
}

#[async_trait]
impl HomepageRepository for PostgresHomepageRepository {
    /// 管理端按 position/id 稳定排序。
    async fn list(&self) -> Result<Vec<HomepageSection>, HomepageError> {
        let rows = logged_query_as::<SectionRow>(&format!(
            "SELECT {COLUMNS} FROM homepage_sections ORDER BY position, id"
        ))
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx)?;
        rows.into_iter().map(TryInto::try_into).collect()
    }

    /// 新区块排到末尾，避免并发创建依赖应用层计数。
    async fn create(&self, input: HomepageSectionInput) -> Result<HomepageSection, HomepageError> {
        let mut tx = self.pool.begin().await.map_err(map_sqlx)?;
        validate_input(&mut tx, &input).await?;
        let row = logged_query_as::<SectionRow>(&format!(
            "INSERT INTO homepage_sections
                 (kind, title, subtitle, article_ids, category_id, item_count, enabled, position)
                 VALUES ($1, $2, $3, $4, $5, $6, $7,
                     COALESCE((SELECT max(position) + 1 FROM homepage_sections), 0))
                 RETURNING {COLUMNS}"
        ))
        .bind(input.kind.as_str())
        .bind(input.title.trim())
        .bind(input.subtitle.trim())
        .bind(sqlx::types::Json(&input.article_ids))
        .bind(input.category_id)
        .bind(input.item_count)
        .bind(input.enabled)
        .fetch_one(&mut *tx)
        .await
        .map_err(map_sqlx)?;
        tx.commit().await.map_err(map_sqlx)?;
        row.try_into()
    }

    /// 全量更新可编辑字段，位置由排序命令单独维护。
    async fn update(
        &self,
        id: i64,
        input: HomepageSectionInput,
    ) -> Result<HomepageSection, HomepageError> {
        let mut tx = self.pool.begin().await.map_err(map_sqlx)?;
        validate_input(&mut tx, &input).await?;
        let row = logged_query_as::<SectionRow>(&format!(
            "UPDATE homepage_sections SET kind = $2, title = $3, subtitle = $4,
                 article_ids = $5, category_id = $6, item_count = $7, enabled = $8,
                 updated_at = now() WHERE id = $1 RETURNING {COLUMNS}"
        ))
        .bind(id)
        .bind(input.kind.as_str())
        .bind(input.title.trim())
        .bind(input.subtitle.trim())
        .bind(sqlx::types::Json(&input.article_ids))
        .bind(input.category_id)
        .bind(input.item_count)
        .bind(input.enabled)
        .fetch_optional(&mut *tx)
        .await
        .map_err(map_sqlx)?
        .ok_or(HomepageError::NotFound)?;
        tx.commit().await.map_err(map_sqlx)?;
        row.try_into()
    }

    /// 删除策划配置，不影响文章本身。
    async fn delete(&self, id: i64) -> Result<(), HomepageError> {
        let result = logged_query("DELETE FROM homepage_sections WHERE id = $1")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(map_sqlx)?;
        if result.rows_affected() == 0 {
            return Err(HomepageError::NotFound);
        }
        Ok(())
    }

    /// 排序输入必须恰好覆盖全部区块，防止遗漏项被意外隐藏。
    async fn reorder(&self, ids: Vec<i64>) -> Result<(), HomepageError> {
        let mut tx = self.pool.begin().await.map_err(map_sqlx)?;
        let mut existing = logged_query_scalar::<i64>("SELECT id FROM homepage_sections")
            .fetch_all(&self.pool)
            .await
            .map_err(map_sqlx)?;
        existing.sort_unstable();
        let mut submitted = ids.clone();
        submitted.sort_unstable();
        if existing != submitted {
            return Err(HomepageError::Validation);
        }
        for (index, id) in ids.into_iter().enumerate() {
            logged_query(
                "UPDATE homepage_sections SET position = $2, updated_at = now() WHERE id = $1",
            )
            .bind(id)
            .bind(index as i32)
            .execute(&mut *tx)
            .await
            .map_err(map_sqlx)?;
        }
        tx.commit().await.map_err(map_sqlx)
    }

    /// 手动区块按编辑选文顺序返回；自动区块复用公开文章排序。
    async fn list_public(&self) -> Result<Vec<PublicHomepageSection>, HomepageError> {
        let sections = self.list().await?;
        let content = self.content();
        let mut result = Vec::new();
        for section in sections.into_iter().filter(|section| section.enabled) {
            let articles = match section.kind {
                HomepageSectionKind::ManualArticles => {
                    let found = content
                        .list_published_by_ids(&section.article_ids)
                        .await
                        .map_err(map_content)?;
                    let by_id: HashMap<i64, _> = found
                        .into_iter()
                        .map(|article| (article.id, article))
                        .collect();
                    section
                        .article_ids
                        .iter()
                        .filter_map(|id| by_id.get(id).cloned())
                        .collect()
                }
                HomepageSectionKind::LatestArticles | HomepageSectionKind::CategoryArticles => {
                    content
                        .list_public_articles(PublicArticleQuery {
                            page: 1,
                            page_size: section.item_count as u32,
                            category_id: section.category_id,
                            ..PublicArticleQuery::default()
                        })
                        .await
                        .map_err(map_content)?
                        .items
                }
            };
            result.push(PublicHomepageSection { section, articles });
        }
        Ok(result)
    }
}

fn map_content(error: aries_core::content::ContentError) -> HomepageError {
    tracing::error!(error = %error, "failed to resolve homepage articles");
    HomepageError::StoreUnavailable
}

fn map_sqlx(error: sqlx::Error) -> HomepageError {
    tracing::error!(error = %error, "homepage repository operation failed");
    HomepageError::StoreUnavailable
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn section_kinds_enforce_their_inputs() {
        let base = HomepageSectionInput {
            kind: HomepageSectionKind::LatestArticles,
            title: String::new(),
            subtitle: String::new(),
            article_ids: vec![],
            category_id: None,
            item_count: 6,
            enabled: true,
        };
        assert!(base.validate().is_ok());
        assert!(
            HomepageSectionInput {
                kind: HomepageSectionKind::ManualArticles,
                article_ids: vec![1],
                ..base.clone()
            }
            .validate()
            .is_ok()
        );
        assert!(
            HomepageSectionInput {
                kind: HomepageSectionKind::ManualArticles,
                ..base.clone()
            }
            .validate()
            .is_err()
        );
        assert!(
            HomepageSectionInput {
                kind: HomepageSectionKind::CategoryArticles,
                ..base
            }
            .validate()
            .is_err()
        );
    }
}
