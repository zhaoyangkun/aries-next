//! 专栏（Series）PostgreSQL Repository 实现。
use aries_core::series::{
    ArticleSeriesContext, NewSeries, Series, SeriesArticleItem, SeriesError, SeriesRepository,
    SeriesStatus, SeriesUpdate,
};
use async_trait::async_trait;
use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;

#[derive(Clone)]
pub struct PostgresSeriesRepository {
    pool: PgPool,
}

impl PostgresSeriesRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(Debug, FromRow)]
struct SeriesRow {
    id: i64,
    slug: String,
    title: String,
    description: String,
    cover_url: Option<String>,
    status: String,
    sort_order: i32,
    article_count: i64,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
}

impl TryFrom<SeriesRow> for Series {
    type Error = SeriesError;

    fn try_from(row: SeriesRow) -> Result<Self, Self::Error> {
        Ok(Self {
            id: row.id,
            slug: row.slug,
            title: row.title,
            description: row.description,
            cover_url: row.cover_url,
            status: row.status.parse()?,
            sort_order: row.sort_order,
            article_count: row.article_count,
            created_at: row.created_at,
            updated_at: row.updated_at,
        })
    }
}

#[derive(Debug, FromRow)]
struct SeriesArticleRow {
    article_id: i64,
    slug: String,
    title: String,
    summary: String,
    status: String,
    position: i32,
    published_at: Option<OffsetDateTime>,
}

impl From<SeriesArticleRow> for SeriesArticleItem {
    fn from(row: SeriesArticleRow) -> Self {
        Self {
            article_id: row.article_id,
            slug: row.slug,
            title: row.title,
            summary: row.summary,
            status: row.status,
            position: row.position,
            published_at: row.published_at,
        }
    }
}

fn map_sqlx(error: sqlx::Error) -> SeriesError {
    if let sqlx::Error::Database(ref db_err) = error
        && db_err.code().as_deref() == Some("23505")
    {
        return SeriesError::Conflict;
    }
    tracing::error!(error = %error, "series repository operation failed");
    SeriesError::StoreUnavailable
}

#[async_trait]
impl SeriesRepository for PostgresSeriesRepository {
    async fn list_all(&self) -> Result<Vec<Series>, SeriesError> {
        let rows = crate::logged::logged_query_as::<SeriesRow>(
            "SELECT s.id, s.slug::text AS slug, s.title, s.description, s.cover_url, s.status, s.sort_order, \
                 (SELECT COUNT(*) FROM series_articles sa \
                  JOIN articles a ON a.id = sa.article_id \
                  WHERE sa.series_id = s.id AND a.deleted_at IS NULL) AS article_count, \
                 s.created_at, s.updated_at \
             FROM series s WHERE s.deleted_at IS NULL \
             ORDER BY s.sort_order ASC, s.id DESC",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx)?;
        rows.into_iter().map(TryInto::try_into).collect()
    }

    async fn list_public(&self) -> Result<Vec<Series>, SeriesError> {
        let rows = crate::logged::logged_query_as::<SeriesRow>(
            "SELECT s.id, s.slug::text AS slug, s.title, s.description, s.cover_url, s.status, s.sort_order, \
                 (SELECT COUNT(*) FROM series_articles sa \
                  JOIN articles a ON a.id = sa.article_id \
                  WHERE sa.series_id = s.id AND a.status = 'published' AND a.deleted_at IS NULL) AS article_count, \
                 s.created_at, s.updated_at \
             FROM series s WHERE s.status = 'published' AND s.deleted_at IS NULL \
             ORDER BY s.sort_order ASC, s.id DESC",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx)?;
        rows.into_iter().map(TryInto::try_into).collect()
    }

    async fn find(&self, id: i64) -> Result<Option<Series>, SeriesError> {
        let row = crate::logged::logged_query_as::<SeriesRow>(
            "SELECT s.id, s.slug::text AS slug, s.title, s.description, s.cover_url, s.status, s.sort_order, \
                 (SELECT COUNT(*) FROM series_articles sa \
                  JOIN articles a ON a.id = sa.article_id \
                  WHERE sa.series_id = s.id AND a.deleted_at IS NULL) AS article_count, \
                 s.created_at, s.updated_at \
             FROM series s WHERE s.id = $1 AND s.deleted_at IS NULL",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_sqlx)?;
        row.map(TryInto::try_into).transpose()
    }

    async fn find_public_by_slug(&self, slug: &str) -> Result<Option<Series>, SeriesError> {
        let row = crate::logged::logged_query_as::<SeriesRow>(
            "SELECT s.id, s.slug::text AS slug, s.title, s.description, s.cover_url, s.status, s.sort_order, \
                 (SELECT COUNT(*) FROM series_articles sa \
                  JOIN articles a ON a.id = sa.article_id \
                  WHERE sa.series_id = s.id AND a.status = 'published' AND a.deleted_at IS NULL) AS article_count, \
                 s.created_at, s.updated_at \
             FROM series s WHERE s.slug = $1::citext AND s.status = 'published' AND s.deleted_at IS NULL",
        )
        .bind(slug)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_sqlx)?;
        row.map(TryInto::try_into).transpose()
    }

    async fn create(&self, input: NewSeries) -> Result<Series, SeriesError> {
        let row = crate::logged::logged_query_as::<SeriesRow>(
            "INSERT INTO series (slug, title, description, cover_url, status, sort_order) \
             VALUES ($1::citext, $2, $3, $4, $5, $6) \
             RETURNING id, slug::text AS slug, title, description, cover_url, status, sort_order, \
             0::bigint AS article_count, created_at, updated_at",
        )
        .bind(input.slug)
        .bind(input.title)
        .bind(input.description)
        .bind(input.cover_url)
        .bind(input.status.as_str())
        .bind(input.sort_order)
        .fetch_one(&self.pool)
        .await
        .map_err(map_sqlx)?;
        row.try_into()
    }

    async fn update(&self, id: i64, input: SeriesUpdate) -> Result<Series, SeriesError> {
        let row = crate::logged::logged_query_as::<SeriesRow>(
            "UPDATE series SET slug = $2::citext, title = $3, description = $4, cover_url = $5, \
             status = $6, sort_order = $7, updated_at = now() \
             WHERE id = $1 AND deleted_at IS NULL \
             RETURNING id, slug::text AS slug, title, description, cover_url, status, sort_order, \
             (SELECT COUNT(*) FROM series_articles sa JOIN articles a ON a.id = sa.article_id \
              WHERE sa.series_id = series.id AND a.deleted_at IS NULL) AS article_count, \
             created_at, updated_at",
        )
        .bind(id)
        .bind(input.slug)
        .bind(input.title)
        .bind(input.description)
        .bind(input.cover_url)
        .bind(input.status.as_str())
        .bind(input.sort_order)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_sqlx)?
        .ok_or(SeriesError::NotFound)?;
        row.try_into()
    }

    async fn delete(&self, id: i64) -> Result<(), SeriesError> {
        let affected = crate::logged::logged_query(
            "UPDATE series SET deleted_at = now(), updated_at = now() WHERE id = $1 AND deleted_at IS NULL",
        )
        .bind(id)
        .execute(&self.pool)
        .await
        .map_err(map_sqlx)?
        .rows_affected();
        if affected == 0 {
            return Err(SeriesError::NotFound);
        }
        Ok(())
    }

    async fn list_articles(
        &self,
        series_id: i64,
        published_only: bool,
    ) -> Result<Vec<SeriesArticleItem>, SeriesError> {
        let sql = if published_only {
            "SELECT a.id AS article_id, a.slug::text AS slug, a.title, a.summary, a.status, sa.position, a.published_at \
             FROM series_articles sa \
             JOIN articles a ON a.id = sa.article_id \
             WHERE sa.series_id = $1 AND a.status = 'published' AND a.deleted_at IS NULL \
             ORDER BY sa.position ASC, a.published_at ASC, a.id ASC"
        } else {
            "SELECT a.id AS article_id, a.slug::text AS slug, a.title, a.summary, a.status, sa.position, a.published_at \
             FROM series_articles sa \
             JOIN articles a ON a.id = sa.article_id \
             WHERE sa.series_id = $1 AND a.deleted_at IS NULL \
             ORDER BY sa.position ASC, a.id ASC"
        };
        let rows = crate::logged::logged_query_as::<SeriesArticleRow>(sql)
            .bind(series_id)
            .fetch_all(&self.pool)
            .await
            .map_err(map_sqlx)?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn replace_articles(
        &self,
        series_id: i64,
        ordered_article_ids: &[i64],
    ) -> Result<(), SeriesError> {
        let mut tx = self.pool.begin().await.map_err(map_sqlx)?;
        let exists = crate::logged::logged_query_scalar::<bool>(
            "SELECT EXISTS(SELECT 1 FROM series WHERE id = $1 AND deleted_at IS NULL)",
        )
        .bind(series_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(map_sqlx)?;
        if !exists {
            return Err(SeriesError::NotFound);
        }
        crate::logged::logged_query("DELETE FROM series_articles WHERE series_id = $1")
            .bind(series_id)
            .execute(&mut *tx)
            .await
            .map_err(map_sqlx)?;

        let mut seen = std::collections::HashSet::new();
        let mut position = 0i32;
        for &article_id in ordered_article_ids {
            if !seen.insert(article_id) {
                continue;
            }
            let valid_article = crate::logged::logged_query_scalar::<bool>(
                "SELECT EXISTS(SELECT 1 FROM articles WHERE id = $1 AND deleted_at IS NULL)",
            )
            .bind(article_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(map_sqlx)?;
            if valid_article {
                crate::logged::logged_query(
                    "INSERT INTO series_articles (series_id, article_id, position) VALUES ($1, $2, $3)",
                )
                .bind(series_id)
                .bind(article_id)
                .bind(position)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx)?;
                position += 1;
            }
        }
        tx.commit().await.map_err(map_sqlx)?;
        Ok(())
    }

    async fn contexts_for_article(
        &self,
        article_id: i64,
    ) -> Result<Vec<ArticleSeriesContext>, SeriesError> {
        #[derive(FromRow)]
        struct SeriesRefRow {
            id: i64,
            slug: String,
            title: String,
        }
        let series_rows = crate::logged::logged_query_as::<SeriesRefRow>(
            "SELECT s.id, s.slug::text AS slug, s.title \
             FROM series_articles sa \
             JOIN series s ON s.id = sa.series_id \
             WHERE sa.article_id = $1 AND s.status = 'published' AND s.deleted_at IS NULL \
             ORDER BY s.sort_order ASC, s.id ASC",
        )
        .bind(article_id)
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx)?;

        let mut contexts = Vec::with_capacity(series_rows.len());
        for s in series_rows {
            let articles = self.list_articles(s.id, true).await?;
            let current_index = articles
                .iter()
                .position(|item| item.article_id == article_id)
                .unwrap_or(0) as i64;
            let total = articles.len() as i64;
            contexts.push(ArticleSeriesContext {
                slug: s.slug,
                title: s.title,
                total,
                current_index,
                articles,
            });
        }
        Ok(contexts)
    }
}

#[allow(dead_code)]
fn _status_check() -> SeriesStatus {
    SeriesStatus::Published
}
