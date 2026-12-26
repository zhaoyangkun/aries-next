//! 管理后台跨内容搜索的 PostgreSQL 实现。
use aries_core::admin_search::{
    AdminResourceType, AdminSearchError, AdminSearchRepository, AdminSearchResult,
};
use async_trait::async_trait;
use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;

use crate::{like::like_pattern, logged::logged_query_as};

/// PostgreSQL 后台搜索仓储。
#[derive(Clone)]
pub struct PostgresAdminSearchRepository {
    pool: PgPool,
}

impl PostgresAdminSearchRepository {
    /// 创建后台搜索仓储。
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(Debug, FromRow)]
struct SearchRow {
    resource_type: String,
    id: i64,
    title: String,
    excerpt: String,
    status: String,
    updated_at: OffsetDateTime,
}

fn map_resource_type(value: &str) -> Option<AdminResourceType> {
    match value {
        "article" => Some(AdminResourceType::Article),
        "page" => Some(AdminResourceType::Page),
        "journal" => Some(AdminResourceType::Journal),
        "gallery" => Some(AdminResourceType::Gallery),
        "link" => Some(AdminResourceType::Link),
        "media" => Some(AdminResourceType::Media),
        _ => None,
    }
}

#[async_trait]
impl AdminSearchRepository for PostgresAdminSearchRepository {
    /// 各资源使用静态 SQL 片段与相同绑定参数，最后统一限制结果数量。
    async fn search(
        &self,
        keyword: &str,
        limit: u32,
    ) -> Result<Vec<AdminSearchResult>, AdminSearchError> {
        let pattern = like_pattern(keyword);
        let rows = logged_query_as::<SearchRow>(
            "SELECT * FROM (
                SELECT 'article' AS resource_type, id, title,
                    left(summary, 180) AS excerpt, status, updated_at,
                    CASE WHEN lower(title) = lower($2) THEN 0
                        WHEN title ILIKE $3 ESCAPE '\\' THEN 1 ELSE 2 END AS rank
                    FROM articles WHERE deleted_at IS NULL
                    AND (title ILIKE $1 ESCAPE '\\' OR summary ILIKE $1 ESCAPE '\\'
                        OR slug::text ILIKE $1 ESCAPE '\\')
                UNION ALL
                SELECT 'page', id, title, left(content_markdown, 180), status, updated_at,
                    CASE WHEN lower(title) = lower($2) THEN 0
                        WHEN title ILIKE $3 ESCAPE '\\' THEN 1 ELSE 2 END
                    FROM pages WHERE deleted_at IS NULL
                    AND (title ILIKE $1 ESCAPE '\\' OR content_markdown ILIKE $1 ESCAPE '\\'
                        OR slug::text ILIKE $1 ESCAPE '\\')
                UNION ALL
                SELECT 'journal', id, left(content_markdown, 80),
                    left(content_markdown, 180), visibility, updated_at, 2
                    FROM journals WHERE deleted_at IS NULL
                    AND content_markdown ILIKE $1 ESCAPE '\\'
                UNION ALL
                SELECT 'gallery', id, title, description, status, updated_at,
                    CASE WHEN lower(title) = lower($2) THEN 0
                        WHEN title ILIKE $3 ESCAPE '\\' THEN 1 ELSE 2 END
                    FROM galleries WHERE deleted_at IS NULL
                    AND (title ILIKE $1 ESCAPE '\\' OR description ILIKE $1 ESCAPE '\\'
                        OR slug::text ILIKE $1 ESCAPE '\\')
                UNION ALL
                SELECT 'link', id, title, description, status, updated_at,
                    CASE WHEN lower(title) = lower($2) THEN 0
                        WHEN title ILIKE $3 ESCAPE '\\' THEN 1 ELSE 2 END
                    FROM links WHERE deleted_at IS NULL
                    AND (title ILIKE $1 ESCAPE '\\' OR description ILIKE $1 ESCAPE '\\'
                        OR url ILIKE $1 ESCAPE '\\')
                UNION ALL
                SELECT 'media', id, original_name, alt, status, updated_at,
                    CASE WHEN lower(original_name) = lower($2) THEN 0
                        WHEN original_name ILIKE $3 ESCAPE '\\' THEN 1 ELSE 2 END
                    FROM media_assets WHERE deleted_at IS NULL
                    AND (original_name ILIKE $1 ESCAPE '\\' OR alt ILIKE $1 ESCAPE '\\')
            ) AS results
            ORDER BY rank, updated_at DESC, id DESC LIMIT $4",
        )
        .bind(pattern)
        .bind(keyword)
        .bind(format!("{}%", crate::like::escape_like(keyword)))
        .bind(i64::from(limit.clamp(1, 50)))
        .fetch_all(&self.pool)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, "admin search query failed");
            AdminSearchError::StoreUnavailable
        })?;

        rows.into_iter()
            .map(|row| {
                let resource_type = map_resource_type(&row.resource_type)
                    .ok_or(AdminSearchError::StoreUnavailable)?;
                Ok(AdminSearchResult {
                    resource_type,
                    id: row.id,
                    title: row.title,
                    excerpt: row.excerpt,
                    status: row.status,
                    updated_at: row.updated_at,
                })
            })
            .collect()
    }
}
