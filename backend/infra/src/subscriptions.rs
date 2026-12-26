//! 邮件订阅的 PostgreSQL 状态机与查询实现。
use aries_core::subscriptions::{
    NewSubscriptionNotification, Subscriber, SubscriberPage, SubscriberStatus, SubscriptionError,
    SubscriptionNotificationResult, SubscriptionRepository, SubscriptionRequest,
};
use async_trait::async_trait;
use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;

use crate::logged::{logged_query, logged_query_as, logged_query_scalar};

/// PostgreSQL 订阅仓储。
#[derive(Clone)]
pub struct PostgresSubscriptionRepository {
    pool: PgPool,
}

impl PostgresSubscriptionRepository {
    /// 创建订阅仓储。
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(Debug, FromRow)]
struct SubscriberRow {
    id: i64,
    email: String,
    status: String,
    confirmed_at: Option<OffsetDateTime>,
    unsubscribed_at: Option<OffsetDateTime>,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
}

impl TryFrom<SubscriberRow> for Subscriber {
    type Error = SubscriptionError;
    fn try_from(row: SubscriberRow) -> Result<Self, Self::Error> {
        let status = match row.status.as_str() {
            "pending" => SubscriberStatus::Pending,
            "active" => SubscriberStatus::Active,
            "unsubscribed" => SubscriberStatus::Unsubscribed,
            _ => return Err(SubscriptionError::StoreUnavailable),
        };
        Ok(Self {
            id: row.id,
            email: row.email,
            status,
            confirmed_at: row.confirmed_at,
            unsubscribed_at: row.unsubscribed_at,
            created_at: row.created_at,
            updated_at: row.updated_at,
        })
    }
}

const COLUMNS: &str =
    "id, email::text AS email, status, confirmed_at, unsubscribed_at, created_at, updated_at";

#[async_trait]
impl SubscriptionRepository for PostgresSubscriptionRepository {
    /// 行锁保证同一 Email 的并发请求只有一个状态迁移。
    async fn request(
        &self,
        email: &str,
        token_hash: &str,
        expires_at: OffsetDateTime,
    ) -> Result<SubscriptionRequest, SubscriptionError> {
        let mut tx = self.pool.begin().await.map_err(map_sqlx)?;
        let existing = logged_query_as::<SubscriberRow>(&format!(
            "SELECT {COLUMNS} FROM subscription_subscribers WHERE email = $1::citext FOR UPDATE"
        ))
        .bind(email)
        .fetch_optional(&mut *tx)
        .await
        .map_err(map_sqlx)?;
        if let Some(row) = existing {
            let subscriber = Subscriber::try_from(row)?;
            if subscriber.status == SubscriberStatus::Active {
                return Ok(SubscriptionRequest {
                    subscriber,
                    should_send: false,
                });
            }
            let row = logged_query_as::<SubscriberRow>(
                &format!("UPDATE subscription_subscribers SET status = 'pending', confirm_token_hash = $2,
                    confirm_expires_at = $3, confirmed_at = NULL, unsubscribed_at = NULL, updated_at = now()
                    WHERE id = $1 RETURNING {COLUMNS}"),
            )
            .bind(subscriber.id).bind(token_hash).bind(expires_at)
            .fetch_one(&mut *tx).await.map_err(map_sqlx)?;
            tx.commit().await.map_err(map_sqlx)?;
            return Ok(SubscriptionRequest {
                subscriber: row.try_into()?,
                should_send: true,
            });
        }
        let row = logged_query_as::<SubscriberRow>(&format!(
            "INSERT INTO subscription_subscribers (email, confirm_token_hash, confirm_expires_at)
                VALUES ($1::citext, $2, $3) RETURNING {COLUMNS}"
        ))
        .bind(email)
        .bind(token_hash)
        .bind(expires_at)
        .fetch_one(&mut *tx)
        .await
        .map_err(map_sqlx)?;
        tx.commit().await.map_err(map_sqlx)?;
        Ok(SubscriptionRequest {
            subscriber: row.try_into()?,
            should_send: true,
        })
    }

    /// 同一确认 Token 可幂等重放，但过期 Pending 不能转为 Active。
    async fn confirm(&self, token_hash: &str) -> Result<Subscriber, SubscriptionError> {
        let row = logged_query_as::<SubscriberRow>(
            &format!("UPDATE subscription_subscribers SET status = 'active',
                confirmed_at = COALESCE(confirmed_at, now()), unsubscribed_at = NULL, updated_at = now()
                WHERE confirm_token_hash = $1 AND (status = 'active'
                    OR (status = 'pending' AND confirm_expires_at > now())) RETURNING {COLUMNS}"),
        )
        .bind(token_hash).fetch_optional(&self.pool).await.map_err(map_sqlx)?
        .ok_or(SubscriptionError::InvalidConfirmation)?;
        row.try_into()
    }

    /// 退订后清除确认凭据，后续新文调度不再命中。
    async fn unsubscribe(&self, subscriber_id: i64) -> Result<Subscriber, SubscriptionError> {
        let row = logged_query_as::<SubscriberRow>(
            &format!("UPDATE subscription_subscribers SET status = 'unsubscribed', confirm_token_hash = NULL,
                confirm_expires_at = NULL, unsubscribed_at = now(), updated_at = now()
                WHERE id = $1 RETURNING {COLUMNS}"),
        )
        .bind(subscriber_id).fetch_optional(&self.pool).await.map_err(map_sqlx)?
        .ok_or(SubscriptionError::NotFound)?;
        row.try_into()
    }

    /// 按 ID 查询订阅者。
    async fn find(&self, subscriber_id: i64) -> Result<Option<Subscriber>, SubscriptionError> {
        logged_query_as::<SubscriberRow>(&format!(
            "SELECT {COLUMNS} FROM subscription_subscribers WHERE id = $1"
        ))
        .bind(subscriber_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_sqlx)?
        .map(TryInto::try_into)
        .transpose()
    }

    /// Keyset 分批避免 Offset 在退订/新增时跳过地址。
    async fn list_active(
        &self,
        after_id: Option<i64>,
        limit: u32,
    ) -> Result<Vec<Subscriber>, SubscriptionError> {
        logged_query_as::<SubscriberRow>(&format!(
            "SELECT {COLUMNS} FROM subscription_subscribers
                WHERE status = 'active' AND ($1::bigint IS NULL OR id > $1) ORDER BY id LIMIT $2"
        ))
        .bind(after_id)
        .bind(i64::from(limit.clamp(1, 100)))
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx)?
        .into_iter()
        .map(TryInto::try_into)
        .collect()
    }

    /// Admin 分页，并独立返回 Active 总数。
    async fn list(
        &self,
        page: u32,
        page_size: u32,
        status: Option<SubscriberStatus>,
    ) -> Result<SubscriberPage, SubscriptionError> {
        let page = page.max(1);
        let page_size = page_size.clamp(1, 100);
        let status = status.map(|status| status.as_str());
        let total = logged_query_scalar::<i64>(
            "SELECT count(*) FROM subscription_subscribers WHERE ($1::text IS NULL OR status = $1)",
        )
        .bind(status)
        .fetch_one(&self.pool)
        .await
        .map_err(map_sqlx)?;
        let active = logged_query_scalar::<i64>(
            "SELECT count(*) FROM subscription_subscribers WHERE status = 'active'",
        )
        .fetch_one(&self.pool)
        .await
        .map_err(map_sqlx)?;
        let rows = logged_query_as::<SubscriberRow>(&format!(
            "SELECT {COLUMNS} FROM subscription_subscribers WHERE ($1::text IS NULL OR status = $1)
                ORDER BY created_at DESC, id DESC LIMIT $2 OFFSET $3"
        ))
        .bind(status)
        .bind(i64::from(page_size))
        .bind(i64::from((page - 1) * page_size))
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx)?;
        Ok(SubscriberPage {
            items: rows
                .into_iter()
                .map(TryInto::try_into)
                .collect::<Result<_, _>>()?,
            total,
            active,
            page,
            page_size,
        })
    }

    /// 隐私删除同时清理订阅邮件、含 Email 的 Job Payload 和审计正文，避免只删主表留下副本。
    async fn delete(&self, subscriber_id: i64) -> Result<(), SubscriptionError> {
        let mut tx = self.pool.begin().await.map_err(map_sqlx)?;
        let email = logged_query_scalar::<String>(
            "SELECT email::text FROM subscription_subscribers WHERE id = $1 FOR UPDATE",
        )
        .bind(subscriber_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(map_sqlx)?
        .ok_or(SubscriptionError::NotFound)?;
        logged_query(
            "DELETE FROM background_jobs WHERE kind = 'subscription_notification' \
             AND payload->>'recipient_email' = $1",
        )
        .bind(&email)
        .execute(&mut *tx)
        .await
        .map_err(map_sqlx)?;
        logged_query(
            "DELETE FROM email_deliveries WHERE recipient_email = $1 \
             AND template IN ('subscription_confirmation', 'article_subscription')",
        )
        .bind(&email)
        .execute(&mut *tx)
        .await
        .map_err(map_sqlx)?;
        logged_query("DELETE FROM subscription_subscribers WHERE id = $1")
            .bind(subscriber_id)
            .execute(&mut *tx)
            .await
            .map_err(map_sqlx)?;
        tx.commit().await.map_err(map_sqlx)
    }

    /// 每个收件人的审计与任务原子提交；文章通知由唯一关系去重。
    async fn enqueue_notification(
        &self,
        notification: NewSubscriptionNotification,
    ) -> Result<SubscriptionNotificationResult, SubscriptionError> {
        let mut tx = self.pool.begin().await.map_err(map_sqlx)?;
        if let Some(article_id) = notification.article_id {
            let existing = logged_query_scalar::<i64>(
                "SELECT job_id FROM subscription_deliveries WHERE subscriber_id = $1 AND article_id = $2",
            )
            .bind(notification.subscriber_id).bind(article_id)
            .fetch_optional(&mut *tx).await.map_err(map_sqlx)?;
            if let Some(job_id) = existing {
                return Ok(SubscriptionNotificationResult {
                    job_id,
                    created: false,
                });
            }
        }
        let delivery_id = logged_query_scalar::<i64>(
            "INSERT INTO email_deliveries (comment_id, recipient_email, subject, template)
             VALUES (NULL, $1, $2, $3) RETURNING id",
        )
        .bind(&notification.recipient)
        .bind(&notification.subject)
        .bind(&notification.template)
        .fetch_one(&mut *tx)
        .await
        .map_err(map_sqlx)?;
        let payload = serde_json::json!({
            "delivery_id": delivery_id,
            "recipient_email": notification.recipient,
            "subject": notification.subject,
            "text": notification.text,
            "html": notification.html,
        });
        let job_id = logged_query_scalar::<i64>(
            "INSERT INTO background_jobs (kind, payload, created_by) VALUES ('subscription_notification', $1, $2) RETURNING id",
        )
        .bind(payload).bind(notification.created_by).fetch_one(&mut *tx).await.map_err(map_sqlx)?;
        if let Some(article_id) = notification.article_id {
            logged_query(
                "INSERT INTO subscription_deliveries (subscriber_id, article_id, email_delivery_id, job_id)
                 VALUES ($1, $2, $3, $4)",
            )
            .bind(notification.subscriber_id).bind(article_id).bind(delivery_id).bind(job_id)
            .execute(&mut *tx).await.map_err(map_sqlx)?;
        }
        tx.commit().await.map_err(map_sqlx)?;
        Ok(SubscriptionNotificationResult {
            job_id,
            created: true,
        })
    }
}

fn map_sqlx(error: sqlx::Error) -> SubscriptionError {
    tracing::error!(error = %error, "subscription repository operation failed");
    SubscriptionError::StoreUnavailable
}
