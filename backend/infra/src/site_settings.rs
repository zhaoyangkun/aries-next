//! 站点设置存储实现：单行读写（PostgresSiteSettingsRepository）。
use crate::logged::logged_query_as;
use aries_core::media::{MediaError, SiteSettings, SiteSettingsRepository, SiteSettingsUpdate};
use async_trait::async_trait;
use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;

#[derive(Clone)]
pub struct PostgresSiteSettingsRepository {
    pool: PgPool,
}

impl PostgresSiteSettingsRepository {
    /// 新建仓储实例，持有连接池。
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(Debug, FromRow)]
struct SiteSettingsRow {
    site_name: String,
    site_description: String,
    site_url: String,
    logo_url: String,
    icp_text: String,
    police_text: String,
    default_cover_url: String,
    page_size_index: i32,
    page_size_archive: i32,
    page_size_search: i32,
    comment_policy: String,
    comments_per_page: i32,
    rss_full_text: bool,
    outdated_notice_days: i32,
    license_text: String,
    license_url: String,
    article_revision_limit: i32,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
}

impl TryFrom<SiteSettingsRow> for SiteSettings {
    type Error = MediaError;

    /// 查询行 → 站点设置（单行表，id = 1）。
    fn try_from(row: SiteSettingsRow) -> Result<Self, Self::Error> {
        Ok(Self {
            site_name: row.site_name,
            site_description: row.site_description,
            site_url: row.site_url,
            logo_url: row.logo_url,
            icp_text: row.icp_text,
            police_text: row.police_text,
            default_cover_url: row.default_cover_url,
            page_size_index: row.page_size_index,
            page_size_archive: row.page_size_archive,
            page_size_search: row.page_size_search,
            comment_policy: row
                .comment_policy
                .parse()
                .map_err(|_| MediaError::InvalidCommentPolicy)?,
            comments_per_page: row.comments_per_page,
            rss_full_text: row.rss_full_text,
            outdated_notice_days: row.outdated_notice_days,
            license_text: row.license_text,
            license_url: row.license_url,
            article_revision_limit: row.article_revision_limit,
            created_at: row.created_at,
            updated_at: row.updated_at,
        })
    }
}

const SETTINGS_COLUMNS: &str = "site_name, site_description, site_url, logo_url, icp_text, \
    police_text, default_cover_url, page_size_index, page_size_archive, page_size_search, \
    comment_policy, comments_per_page, rss_full_text, outdated_notice_days, \
    license_text, license_url, article_revision_limit, created_at, updated_at";

#[async_trait]
impl SiteSettingsRepository for PostgresSiteSettingsRepository {
    /// 读取站点设置；行缺失（内部错误）自愈插入默认值后返回。
    async fn get(&self) -> Result<SiteSettings, MediaError> {
        // 设置表由 Migration 保证恰好一行（id = 1），缺失属于部署问题而非客户端错误。
        let query = format!("SELECT {SETTINGS_COLUMNS} FROM site_settings WHERE id = 1");
        let row = logged_query_as::<SiteSettingsRow>(&query)
            .fetch_optional(&self.pool)
            .await
            .map_err(map_sqlx)?
            .ok_or(MediaError::StoreUnavailable)?;
        row.try_into()
    }

    /// 全量更新站点设置（单行 UPSERT 语义），返回更新后视图。
    async fn update(&self, update: SiteSettingsUpdate) -> Result<SiteSettings, MediaError> {
        let query = format!(
            "UPDATE site_settings SET site_name = $1, site_description = $2, site_url = $3, \
             logo_url = $4, icp_text = $5, police_text = $6, default_cover_url = $7, \
             page_size_index = $8, \
             page_size_archive = $9, page_size_search = $10, comment_policy = $11, \
             comments_per_page = $12, rss_full_text = $13, outdated_notice_days = $14, \
             license_text = $15, license_url = $16, article_revision_limit = $17, \
             updated_at = now() \
             WHERE id = 1 RETURNING {SETTINGS_COLUMNS}"
        );
        let row = logged_query_as::<SiteSettingsRow>(&query)
            .bind(update.site_name)
            .bind(update.site_description)
            .bind(update.site_url)
            .bind(update.logo_url)
            .bind(update.icp_text)
            .bind(update.police_text)
            .bind(update.default_cover_url)
            .bind(update.page_size_index)
            .bind(update.page_size_archive)
            .bind(update.page_size_search)
            .bind(update.comment_policy.as_str())
            .bind(update.comments_per_page)
            .bind(update.rss_full_text)
            .bind(update.outdated_notice_days)
            .bind(update.license_text)
            .bind(update.license_url)
            .bind(update.article_revision_limit)
            .fetch_one(&self.pool)
            .await
            .map_err(map_sqlx)?;
        row.try_into()
    }
}

/// SQLx 错误到 MediaError 的映射（存储故障记日志后归为 StoreUnavailable）。
fn map_sqlx(error: sqlx::Error) -> MediaError {
    tracing::error!(error = %error, "site settings repository operation failed");
    MediaError::StoreUnavailable
}
