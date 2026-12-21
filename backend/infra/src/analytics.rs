//! 隐私友好分析 PostgreSQL Repository 实现。
use aries_core::analytics::{
    AnalyticsError, AnalyticsOverview, AnalyticsRepository, DailyViewPoint, ReferrerStat,
    SearchTermStat, TopArticleStat,
};
use async_trait::async_trait;
use sqlx::{FromRow, PgPool};

#[derive(Clone)]
pub struct PostgresAnalyticsRepository {
    pool: PgPool,
}

impl PostgresAnalyticsRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

fn map_sqlx(error: sqlx::Error) -> AnalyticsError {
    tracing::error!(error = %error, "analytics repository operation failed");
    AnalyticsError::StoreUnavailable
}

#[async_trait]
impl AnalyticsRepository for PostgresAnalyticsRepository {
    async fn record_article_view(
        &self,
        article_id: i64,
        referer_host: Option<&str>,
    ) -> Result<(), AnalyticsError> {
        crate::logged::logged_query(
            "INSERT INTO article_views_daily (day, article_id, view_count) \
             VALUES (CURRENT_DATE, $1, 1) \
             ON CONFLICT (day, article_id) DO UPDATE SET view_count = article_views_daily.view_count + 1",
        )
        .bind(article_id)
        .execute(&self.pool)
        .await
        .map_err(map_sqlx)?;

        if let Some(host) = referer_host
            .map(str::trim)
            .filter(|h| !h.is_empty() && h.len() <= 200)
        {
            crate::logged::logged_query(
                "INSERT INTO traffic_referrers_daily (day, referer_host, hit_count) \
                 VALUES (CURRENT_DATE, $1, 1) \
                 ON CONFLICT (day, referer_host) DO UPDATE SET hit_count = traffic_referrers_daily.hit_count + 1",
            )
            .bind(host.to_ascii_lowercase())
            .execute(&self.pool)
            .await
            .map_err(map_sqlx)?;
        }
        Ok(())
    }

    async fn record_search_query(
        &self,
        query: &str,
        result_count: i32,
    ) -> Result<(), AnalyticsError> {
        let trimmed = query.trim();
        if trimmed.is_empty() || trimmed.chars().count() > 120 {
            return Ok(());
        }
        let normalized = trimmed.to_lowercase();
        crate::logged::logged_query(
            "INSERT INTO search_query_logs (query, normalized_query, result_count) VALUES ($1, $2, $3)",
        )
        .bind(trimmed)
        .bind(normalized)
        .bind(result_count.max(0))
        .execute(&self.pool)
        .await
        .map_err(map_sqlx)?;
        Ok(())
    }

    async fn overview(&self, days: u32) -> Result<AnalyticsOverview, AnalyticsError> {
        let days_i32 = match days {
            7 => 7,
            90 => 90,
            _ => 30,
        };
        #[derive(FromRow)]
        struct DayRow {
            day: String,
            views: i64,
        }
        let daily_rows = crate::logged::logged_query_as::<DayRow>(
            "SELECT to_char(d::date, 'YYYY-MM-DD') AS day, COALESCE(SUM(v.view_count), 0)::bigint AS views \
             FROM generate_series(CURRENT_DATE - ($1::int - 1), CURRENT_DATE, interval '1 day') AS d \
             LEFT JOIN article_views_daily v ON v.day = d::date \
             GROUP BY d ORDER BY d ASC",
        )
        .bind(days_i32)
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx)?;
        let total_views = daily_rows.iter().map(|r| r.views).sum();
        let daily_views = daily_rows
            .into_iter()
            .map(|r| DailyViewPoint {
                day: r.day,
                views: r.views,
            })
            .collect();

        #[derive(FromRow)]
        struct TopArticleRow {
            article_id: i64,
            slug: String,
            title: String,
            views: i64,
        }
        let top_articles = crate::logged::logged_query_as::<TopArticleRow>(
            "SELECT a.id AS article_id, a.slug::text AS slug, a.title, SUM(v.view_count)::bigint AS views \
             FROM article_views_daily v \
             JOIN articles a ON a.id = v.article_id \
             WHERE v.day >= CURRENT_DATE - ($1::int - 1) AND a.deleted_at IS NULL \
             GROUP BY a.id, a.slug, a.title \
             ORDER BY views DESC, a.id DESC LIMIT 10",
        )
        .bind(days_i32)
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx)?
        .into_iter()
        .map(|r| TopArticleStat {
            article_id: r.article_id,
            slug: r.slug,
            title: r.title,
            views: r.views,
        })
        .collect();

        #[derive(FromRow)]
        struct ReferrerRow {
            referer_host: String,
            hits: i64,
        }
        let top_referrers = crate::logged::logged_query_as::<ReferrerRow>(
            "SELECT referer_host, SUM(hit_count)::bigint AS hits \
             FROM traffic_referrers_daily \
             WHERE day >= CURRENT_DATE - ($1::int - 1) \
             GROUP BY referer_host \
             ORDER BY hits DESC, referer_host ASC LIMIT 10",
        )
        .bind(days_i32)
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx)?
        .into_iter()
        .map(|r| ReferrerStat {
            host: r.referer_host,
            hits: r.hits,
        })
        .collect();

        #[derive(FromRow)]
        struct SearchRow {
            query: String,
            cnt: i64,
            avg_results: f64,
        }
        let top_searches = crate::logged::logged_query_as::<SearchRow>(
            "SELECT MIN(query) AS query, COUNT(*)::bigint AS cnt, AVG(result_count)::double precision AS avg_results \
             FROM search_query_logs \
             WHERE created_at >= now() - make_interval(days => $1::int) \
             GROUP BY normalized_query \
             ORDER BY cnt DESC, query ASC LIMIT 15",
        )
        .bind(days_i32)
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx)?
        .into_iter()
        .map(|r| SearchTermStat { query: r.query, count: r.cnt, avg_results: r.avg_results })
        .collect();

        let zero_result_searches = crate::logged::logged_query_as::<SearchRow>(
            "SELECT MIN(query) AS query, COUNT(*)::bigint AS cnt, 0::double precision AS avg_results \
             FROM search_query_logs \
             WHERE created_at >= now() - make_interval(days => $1::int) AND result_count = 0 \
             GROUP BY normalized_query \
             ORDER BY cnt DESC, query ASC LIMIT 15",
        )
        .bind(days_i32)
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx)?
        .into_iter()
        .map(|r| SearchTermStat { query: r.query, count: r.cnt, avg_results: r.avg_results })
        .collect();

        Ok(AnalyticsOverview {
            days: days_i32 as u32,
            total_views,
            daily_views,
            top_articles,
            top_referrers,
            top_searches,
            zero_result_searches,
        })
    }

    async fn purge_old_search_logs(&self, retention_days: i32) -> Result<u64, AnalyticsError> {
        let affected = crate::logged::logged_query(
            "DELETE FROM search_query_logs WHERE created_at < now() - make_interval(days => $1::int)",
        )
        .bind(retention_days.max(7))
        .execute(&self.pool)
        .await
        .map_err(map_sqlx)?
        .rows_affected();
        Ok(affected)
    }
}
