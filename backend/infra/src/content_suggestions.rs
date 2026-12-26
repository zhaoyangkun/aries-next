//! 内容建议的 PostgreSQL 持久化与分页查询。
use aries_core::content_suggestions::{
    ContentSuggestion, ContentSuggestionRepository, NewContentSuggestion, SuggestionError,
    SuggestionPage, SuggestionStatus,
};
use async_trait::async_trait;
use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;

use crate::logged::{logged_query, logged_query_as, logged_query_scalar};

/// PostgreSQL 内容建议仓储。
#[derive(Clone)]
pub struct PostgresContentSuggestionRepository {
    pool: PgPool,
}

impl PostgresContentSuggestionRepository {
    /// 创建内容建议仓储。
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(Debug, FromRow)]
struct SuggestionRow {
    id: i64,
    article_id: i64,
    article_title: String,
    kind: String,
    severity: String,
    status: String,
    source_excerpt: String,
    suggested_anchor: String,
    target_article_id: Option<i64>,
    target_slug: Option<String>,
    message: String,
    reason: String,
    content_hash: String,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
}

impl TryFrom<SuggestionRow> for ContentSuggestion {
    type Error = SuggestionError;
    fn try_from(row: SuggestionRow) -> Result<Self, Self::Error> {
        let status = match row.status.as_str() {
            "pending" => SuggestionStatus::Pending,
            "accepted" => SuggestionStatus::Accepted,
            "dismissed" => SuggestionStatus::Dismissed,
            "resolved" => SuggestionStatus::Resolved,
            _ => return Err(SuggestionError::StoreUnavailable),
        };
        Ok(Self {
            id: row.id,
            article_id: row.article_id,
            article_title: row.article_title,
            kind: row.kind,
            severity: row.severity,
            status,
            source_excerpt: row.source_excerpt,
            suggested_anchor: row.suggested_anchor,
            target_article_id: row.target_article_id,
            target_slug: row.target_slug,
            message: row.message,
            reason: row.reason,
            content_hash: row.content_hash,
            created_at: row.created_at,
            updated_at: row.updated_at,
        })
    }
}

const COLUMNS: &str = "s.id, s.article_id, a.title AS article_title, s.kind, s.severity, s.status, \
    s.source_excerpt, s.suggested_anchor, s.target_article_id, target.slug::text AS target_slug, \
    s.message, s.reason, s.content_hash, s.created_at, s.updated_at";
const JOINS: &str = "FROM content_suggestions s JOIN articles a ON a.id = s.article_id \
    LEFT JOIN articles target ON target.id = s.target_article_id";

async fn find_by_id(pool: &PgPool, id: i64) -> Result<ContentSuggestion, SuggestionError> {
    logged_query_as::<SuggestionRow>(&format!("SELECT {COLUMNS} {JOINS} WHERE s.id = $1"))
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(map_sqlx)?
        .ok_or(SuggestionError::NotFound)?
        .try_into()
}

#[async_trait]
impl ContentSuggestionRepository for PostgresContentSuggestionRepository {
    /// 同一内容 Hash 的建议去重，人工处置状态优先于新扫描。
    async fn record(
        &self,
        input: NewContentSuggestion,
    ) -> Result<ContentSuggestion, SuggestionError> {
        let existing = logged_query_scalar::<i64>(
            "SELECT id FROM content_suggestions WHERE article_id = $1 AND kind = $2
             AND content_hash = $3 AND suggested_anchor = $4 AND source_excerpt = $5
             AND target_article_id IS NOT DISTINCT FROM $6",
        )
        .bind(input.article_id)
        .bind(&input.kind)
        .bind(&input.content_hash)
        .bind(&input.suggested_anchor)
        .bind(&input.source_excerpt)
        .bind(input.target_article_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_sqlx)?;
        let id = if let Some(id) = existing {
            logged_query(
                "UPDATE content_suggestions SET severity = $2, message = $3, reason = $4,
                 status = CASE WHEN status IN ('dismissed', 'accepted') THEN status ELSE 'pending' END,
                 updated_at = now() WHERE id = $1",
            )
            .bind(id).bind(&input.severity).bind(&input.message).bind(&input.reason)
            .execute(&self.pool).await.map_err(map_sqlx)?;
            id
        } else {
            logged_query_scalar::<i64>(
                "INSERT INTO content_suggestions (article_id, kind, severity, source_excerpt,
                    suggested_anchor, target_article_id, message, reason, content_hash, created_by)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) RETURNING id",
            )
            .bind(input.article_id)
            .bind(&input.kind)
            .bind(&input.severity)
            .bind(&input.source_excerpt)
            .bind(&input.suggested_anchor)
            .bind(input.target_article_id)
            .bind(&input.message)
            .bind(&input.reason)
            .bind(&input.content_hash)
            .bind(input.created_by)
            .fetch_one(&self.pool)
            .await
            .map_err(map_sqlx)?
        };
        find_by_id(&self.pool, id).await
    }

    /// 可选过滤条件均参数化，稳定按更新时间和 ID 排序。
    async fn list(
        &self,
        article_id: Option<i64>,
        kind: Option<String>,
        status: Option<SuggestionStatus>,
        page: u32,
        page_size: u32,
    ) -> Result<SuggestionPage, SuggestionError> {
        let page = page.max(1);
        let page_size = page_size.clamp(1, 100);
        let status = status.map(|status| status.as_str());
        let total = logged_query_scalar::<i64>(
            "SELECT count(*) FROM content_suggestions s WHERE ($1::bigint IS NULL OR s.article_id = $1)
             AND ($2::text IS NULL OR s.kind = $2) AND ($3::text IS NULL OR s.status = $3)",
        )
        .bind(article_id).bind(kind.as_deref()).bind(status).fetch_one(&self.pool).await.map_err(map_sqlx)?;
        let rows = logged_query_as::<SuggestionRow>(&format!(
            "SELECT {COLUMNS} {JOINS} WHERE ($1::bigint IS NULL OR s.article_id = $1)
             AND ($2::text IS NULL OR s.kind = $2) AND ($3::text IS NULL OR s.status = $3)
             ORDER BY s.updated_at DESC, s.id DESC LIMIT $4 OFFSET $5"
        ))
        .bind(article_id)
        .bind(kind)
        .bind(status)
        .bind(i64::from(page_size))
        .bind(i64::from((page - 1) * page_size))
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx)?;
        Ok(SuggestionPage {
            items: rows
                .into_iter()
                .map(TryInto::try_into)
                .collect::<Result<_, _>>()?,
            total,
            page,
            page_size,
        })
    }

    /// 仅 Pending 可 Accepted/Dismissed，避免覆盖历史结论。
    async fn set_status(
        &self,
        id: i64,
        status: SuggestionStatus,
    ) -> Result<ContentSuggestion, SuggestionError> {
        if !matches!(
            status,
            SuggestionStatus::Accepted | SuggestionStatus::Dismissed
        ) {
            return Err(SuggestionError::NotFound);
        }
        let changed = logged_query(
            "UPDATE content_suggestions SET status = $2, updated_at = now() WHERE id = $1 AND status = 'pending'",
        )
        .bind(id).bind(status.as_str()).execute(&self.pool).await.map_err(map_sqlx)?;
        if changed.rows_affected() == 0 {
            return Err(SuggestionError::NotFound);
        }
        find_by_id(&self.pool, id).await
    }

    /// 只解析本轮巡检负责的确定性类型，不影响 AI 内链建议。
    async fn resolve_pending(
        &self,
        article_id: i64,
        kinds: &[String],
    ) -> Result<(), SuggestionError> {
        logged_query(
            "UPDATE content_suggestions SET status = 'resolved', updated_at = now()
             WHERE article_id = $1 AND status = 'pending' AND kind = ANY($2)",
        )
        .bind(article_id)
        .bind(kinds)
        .execute(&self.pool)
        .await
        .map_err(map_sqlx)?;
        Ok(())
    }
}

fn map_sqlx(error: sqlx::Error) -> SuggestionError {
    tracing::error!(error = %error, "content suggestion repository operation failed");
    SuggestionError::StoreUnavailable
}
