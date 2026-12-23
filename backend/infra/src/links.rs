//! 友情链接 Repository 的 PostgreSQL 实现。
//! URL scheme 白名单校验在写入前执行，防止 javascript: 等危险输入落库。

use crate::like::like_pattern;
use crate::logged::{logged_query, logged_query_as, logged_query_scalar};
use crate::where_clause::WhereBuilder;
use aries_core::links::{
    Link, LinkError, LinkFeedItem, LinkListQuery, LinkPage, LinkRepository, LinkUpdate, NewLink,
    NewLinkFeedItem,
};
use async_trait::async_trait;
use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;

#[derive(Clone)]
pub struct PostgresLinkRepository {
    pool: PgPool,
}

impl PostgresLinkRepository {
    /// 新建仓储实例，持有连接池。
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// 数据库行映射，字段名与 Migration DDL 一一对应。
#[derive(Debug, FromRow)]
struct LinkRow {
    id: i64,
    category_id: Option<i64>,
    title: String,
    url: String,
    icon_url: Option<String>,
    feed_url: Option<String>,
    owner_email: Option<String>,
    description: String,
    status: String,
    health_status: String,
    last_http_status: Option<i32>,
    last_checked_at: Option<OffsetDateTime>,
    sort_order: i32,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
}

impl TryFrom<LinkRow> for Link {
    type Error = LinkError;

    /// 查询行 → 领域对象：status 字符串解析为枚举。
    fn try_from(row: LinkRow) -> Result<Self, Self::Error> {
        Ok(Self {
            id: row.id,
            category_id: row.category_id,
            title: row.title,
            url: row.url,
            icon_url: row.icon_url,
            feed_url: row.feed_url,
            owner_email: row.owner_email,
            description: row.description,
            status: row.status.parse().map_err(|_| LinkError::InvalidStatus)?,
            health_status: row.health_status,
            last_http_status: row.last_http_status,
            last_checked_at: row.last_checked_at,
            sort_order: row.sort_order,
            created_at: row.created_at,
            updated_at: row.updated_at,
        })
    }
}

const LINK_COLUMNS: &str = "id, category_id, title, url, icon_url, feed_url, owner_email, \
    description, status, health_status, last_http_status, last_checked_at, \
    sort_order, created_at, updated_at";

/// SQLx 错误到 LinkError 的映射（存储故障记日志后归为 StoreUnavailable）。
fn map_sqlx(error: sqlx::Error) -> LinkError {
    if let sqlx::Error::Database(db) = &error {
        // 23503 = foreign_key_violation：分类不存在。
        if db.code().as_deref() == Some("23503") {
            return LinkError::NotFound;
        }
    }
    tracing::error!(error = %error, "link repository operation failed");
    LinkError::StoreUnavailable
}

#[async_trait]
impl LinkRepository for PostgresLinkRepository {
    /// 新建友链。
    async fn create(&self, link: NewLink) -> Result<Link, LinkError> {
        aries_core::links::validate_title(&link.title)?;
        aries_core::links::validate_url(&link.url)?;
        let query = format!(
            "INSERT INTO links (category_id, title, url, icon_url, feed_url, owner_email, description, status, sort_order) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) \
             RETURNING {LINK_COLUMNS}"
        );
        let row = logged_query_as::<LinkRow>(&query)
            .bind(link.category_id)
            .bind(link.title.trim())
            .bind(&link.url)
            .bind(&link.icon_url)
            .bind(&link.feed_url)
            .bind(&link.owner_email)
            .bind(link.description.trim())
            .bind(link.status.as_str())
            .bind(link.sort_order)
            .fetch_one(&self.pool)
            .await
            .map_err(map_sqlx)?;
        row.try_into()
    }

    /// 按 id 查友链。
    async fn find(&self, link_id: i64) -> Result<Option<Link>, LinkError> {
        let query =
            format!("SELECT {LINK_COLUMNS} FROM links WHERE id = $1 AND deleted_at IS NULL");
        let row = logged_query_as::<LinkRow>(&query)
            .bind(link_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(map_sqlx)?;
        match row {
            Some(r) => Ok(Some(r.try_into()?)),
            None => Ok(None),
        }
    }

    /// 管理端分页：可按状态/分类/关键字筛选。
    async fn list(&self, query: LinkListQuery) -> Result<LinkPage, LinkError> {
        let offset = (query.page.saturating_sub(1)) * query.page_size;
        let limit = i64::from(query.page_size);

        // count 与 data 共享同一份条件构建，bind 序列从构造上保持一致。
        let mut where_ = WhereBuilder::new();
        where_.push_static("deleted_at IS NULL");
        if let Some(category_id) = query.category_id {
            where_.push("category_id = {}", category_id);
        }
        if let Some(ref status) = query.status {
            where_.push("status = {}", status.as_str());
        }
        if let Some(ref keyword) = query.keyword {
            where_.push(
                "(title ILIKE {} ESCAPE '\\' \
                 OR url ILIKE {} ESCAPE '\\')",
                like_pattern(keyword),
            );
        }
        let clause = where_.clause();

        let count_sql = format!("SELECT COUNT(*) FROM links {clause}");
        let total = where_
            .bind_to(logged_query_scalar::<i64>(&count_sql))
            .fetch_one(&self.pool)
            .await
            .map_err(map_sqlx)?;

        let next_index = where_.next_index();
        let data_sql = format!(
            "SELECT {LINK_COLUMNS} FROM links {clause} \
             ORDER BY sort_order, id LIMIT ${next_index} OFFSET ${}",
            next_index + 1
        );
        let rows = where_
            .bind_to(logged_query_as::<LinkRow>(&data_sql))
            .bind(limit)
            .bind(i64::from(offset))
            .fetch_all(&self.pool)
            .await
            .map_err(map_sqlx)?;
        let items: Vec<Link> = rows
            .into_iter()
            .map(TryInto::try_into)
            .collect::<Result<_, _>>()?;

        Ok(LinkPage {
            items,
            total,
            page: query.page,
            page_size: query.page_size,
        })
    }

    /// 公开友链：仅 active，按 sort_order 排序。
    async fn list_public(&self) -> Result<Vec<Link>, LinkError> {
        let query = format!(
            "SELECT {LINK_COLUMNS} FROM links \
             WHERE status = 'active' AND deleted_at IS NULL \
             ORDER BY sort_order, id"
        );
        let rows = logged_query_as::<LinkRow>(&query)
            .fetch_all(&self.pool)
            .await
            .map_err(map_sqlx)?;
        rows.into_iter()
            .map(TryInto::try_into)
            .collect::<Result<_, _>>()
    }

    /// 更新友链。
    async fn update(&self, link_id: i64, update: LinkUpdate) -> Result<Link, LinkError> {
        aries_core::links::validate_title(&update.title)?;
        aries_core::links::validate_url(&update.url)?;
        let query = format!(
            "UPDATE links SET category_id = $2, title = $3, url = $4, icon_url = $5, \
             feed_url = $6, owner_email = $7, description = $8, status = $9, sort_order = $10, updated_at = now() \
             WHERE id = $1 AND deleted_at IS NULL \
             RETURNING {LINK_COLUMNS}"
        );
        let row = logged_query_as::<LinkRow>(&query)
            .bind(link_id)
            .bind(update.category_id)
            .bind(update.title.trim())
            .bind(&update.url)
            .bind(&update.icon_url)
            .bind(&update.feed_url)
            .bind(&update.owner_email)
            .bind(update.description.trim())
            .bind(update.status.as_str())
            .bind(update.sort_order)
            .fetch_optional(&self.pool)
            .await
            .map_err(map_sqlx)?
            .ok_or(LinkError::NotFound)?;
        row.try_into()
    }

    /// 删除友链。
    async fn delete(&self, link_id: i64) -> Result<(), LinkError> {
        let result = logged_query(
            "UPDATE links SET deleted_at = now(), updated_at = now() \
             WHERE id = $1 AND deleted_at IS NULL",
        )
        .bind(link_id)
        .execute(&self.pool)
        .await
        .map_err(map_sqlx)?;
        if result.rows_affected() == 0 {
            return Err(LinkError::NotFound);
        }
        Ok(())
    }

    async fn exists_active_or_pending_by_url(&self, url: &str) -> Result<bool, LinkError> {
        let exists = logged_query_scalar::<bool>(
            "SELECT EXISTS( \
                 SELECT 1 FROM links \
                 WHERE deleted_at IS NULL \
                   AND status IN ('pending', 'active') \
                   AND rtrim(lower(url), '/') = rtrim(lower($1), '/') \
             )",
        )
        .bind(url.trim())
        .fetch_one(&self.pool)
        .await
        .map_err(map_sqlx)?;
        Ok(exists)
    }

    async fn update_health(
        &self,
        link_id: i64,
        health_status: &str,
        http_status: Option<i32>,
    ) -> Result<(), LinkError> {
        logged_query(
            "UPDATE links SET health_status = $2, last_http_status = $3, last_checked_at = now() \
             WHERE id = $1 AND deleted_at IS NULL",
        )
        .bind(link_id)
        .bind(health_status)
        .bind(http_status)
        .execute(&self.pool)
        .await
        .map_err(map_sqlx)?;
        Ok(())
    }

    async fn upsert_feed_items(
        &self,
        link_id: i64,
        items: &[NewLinkFeedItem],
        keep_per_link: i64,
    ) -> Result<usize, LinkError> {
        let mut inserted = 0usize;
        for item in items.iter().take(keep_per_link.max(1) as usize) {
            let affected = logged_query(
                "INSERT INTO link_feed_items (link_id, guid, title, url, summary, published_at, fetched_at) \
                 VALUES ($1, $2, $3, $4, $5, $6, now()) \
                 ON CONFLICT (link_id, guid) DO UPDATE SET \
                     title = EXCLUDED.title, url = EXCLUDED.url, summary = EXCLUDED.summary, \
                     published_at = EXCLUDED.published_at, fetched_at = now()",
            )
            .bind(link_id)
            .bind(&item.guid)
            .bind(&item.title)
            .bind(&item.url)
            .bind(&item.summary)
            .bind(item.published_at)
            .execute(&self.pool)
            .await
            .map_err(map_sqlx)?
            .rows_affected();
            if affected > 0 {
                inserted += 1;
            }
        }
        // 只保留每条友链最新 N 篇动态，防止表膨胀。
        logged_query(
            "DELETE FROM link_feed_items WHERE link_id = $1 AND id NOT IN ( \
                 SELECT id FROM link_feed_items WHERE link_id = $1 \
                 ORDER BY published_at DESC, id DESC LIMIT $2 \
             )",
        )
        .bind(link_id)
        .bind(keep_per_link.max(1))
        .execute(&self.pool)
        .await
        .map_err(map_sqlx)?;
        Ok(inserted)
    }

    async fn list_feed_items(
        &self,
        page: u32,
        page_size: u32,
    ) -> Result<(Vec<LinkFeedItem>, i64), LinkError> {
        #[derive(FromRow)]
        struct FeedRow {
            id: i64,
            link_id: i64,
            link_title: String,
            link_url: String,
            link_icon_url: Option<String>,
            title: String,
            url: String,
            summary: String,
            published_at: OffsetDateTime,
        }
        let page = page.max(1);
        let page_size = page_size.clamp(1, 50);
        let offset = i64::from(page - 1) * i64::from(page_size);
        let total = logged_query_scalar::<i64>(
            "SELECT COUNT(*) FROM link_feed_items fi \
             JOIN links l ON l.id = fi.link_id \
             WHERE l.status = 'active' AND l.deleted_at IS NULL",
        )
        .fetch_one(&self.pool)
        .await
        .map_err(map_sqlx)?;
        let rows = logged_query_as::<FeedRow>(
            "SELECT fi.id, fi.link_id, l.title AS link_title, l.url AS link_url, \
                 l.icon_url AS link_icon_url, fi.title, fi.url, fi.summary, fi.published_at \
             FROM link_feed_items fi \
             JOIN links l ON l.id = fi.link_id \
             WHERE l.status = 'active' AND l.deleted_at IS NULL \
             ORDER BY fi.published_at DESC, fi.id DESC \
             LIMIT $1 OFFSET $2",
        )
        .bind(i64::from(page_size))
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx)?;
        let items = rows
            .into_iter()
            .map(|row| LinkFeedItem {
                id: row.id,
                link_id: row.link_id,
                link_title: row.link_title,
                link_url: row.link_url,
                link_icon_url: row.link_icon_url,
                title: row.title,
                url: row.url,
                summary: row.summary,
                published_at: row.published_at,
            })
            .collect();
        Ok((items, total))
    }
}
