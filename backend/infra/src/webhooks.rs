//! Webhook PostgreSQL Repository 与安全投递适配器（强制走 `net_guard` SSRF 防护）。
use std::time::Duration;

use aries_core::webhooks::{
    NewWebhook, Webhook, WebhookDelivery, WebhookError, WebhookProvider, WebhookRepository,
    WebhookUpdate,
};
use async_trait::async_trait;
use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;

#[derive(Clone)]
pub struct PostgresWebhookRepository {
    pool: PgPool,
}

impl PostgresWebhookRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(Debug, FromRow)]
struct WebhookRow {
    id: i64,
    name: String,
    provider: String,
    url: String,
    secret: Option<String>,
    events: Vec<String>,
    enabled: bool,
    created_by: Option<i64>,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
}

impl TryFrom<WebhookRow> for Webhook {
    type Error = WebhookError;

    fn try_from(row: WebhookRow) -> Result<Self, Self::Error> {
        Ok(Self {
            id: row.id,
            name: row.name,
            provider: row.provider.parse()?,
            url: row.url,
            secret: row.secret,
            events: row.events,
            enabled: row.enabled,
            created_by: row.created_by,
            created_at: row.created_at,
            updated_at: row.updated_at,
        })
    }
}

#[derive(Debug, FromRow)]
struct WebhookDeliveryRow {
    id: i64,
    webhook_id: i64,
    event_type: String,
    payload: serde_json::Value,
    status: String,
    http_status: Option<i32>,
    attempts: i32,
    last_error: Option<String>,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
}

impl From<WebhookDeliveryRow> for WebhookDelivery {
    fn from(row: WebhookDeliveryRow) -> Self {
        Self {
            id: row.id,
            webhook_id: row.webhook_id,
            event_type: row.event_type,
            payload: row.payload,
            status: row.status,
            http_status: row.http_status,
            attempts: row.attempts,
            last_error: row.last_error,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

fn map_sqlx(error: sqlx::Error) -> WebhookError {
    tracing::error!(error = %error, "webhook repository operation failed");
    WebhookError::StoreUnavailable
}

#[async_trait]
impl WebhookRepository for PostgresWebhookRepository {
    async fn list(&self) -> Result<Vec<Webhook>, WebhookError> {
        let rows = crate::logged::logged_query_as::<WebhookRow>(
            "SELECT id, name, provider, url, secret, events, enabled, created_by, created_at, updated_at \
             FROM webhooks ORDER BY id DESC",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx)?;
        rows.into_iter().map(TryInto::try_into).collect()
    }

    async fn list_enabled_for_event(&self, event_type: &str) -> Result<Vec<Webhook>, WebhookError> {
        let rows = crate::logged::logged_query_as::<WebhookRow>(
            "SELECT id, name, provider, url, secret, events, enabled, created_by, created_at, updated_at \
             FROM webhooks WHERE enabled = true AND $1 = ANY(events)",
        )
        .bind(event_type)
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx)?;
        rows.into_iter().map(TryInto::try_into).collect()
    }

    async fn find(&self, id: i64) -> Result<Option<Webhook>, WebhookError> {
        let row = crate::logged::logged_query_as::<WebhookRow>(
            "SELECT id, name, provider, url, secret, events, enabled, created_by, created_at, updated_at \
             FROM webhooks WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_sqlx)?;
        row.map(TryInto::try_into).transpose()
    }

    async fn create(&self, input: NewWebhook) -> Result<Webhook, WebhookError> {
        let row = crate::logged::logged_query_as::<WebhookRow>(
            "INSERT INTO webhooks (name, provider, url, secret, events, enabled, created_by) \
             VALUES ($1, $2, $3, $4, $5, $6, $7) \
             RETURNING id, name, provider, url, secret, events, enabled, created_by, created_at, updated_at",
        )
        .bind(input.name)
        .bind(input.provider.as_str())
        .bind(input.url)
        .bind(input.secret)
        .bind(input.events)
        .bind(input.enabled)
        .bind(input.created_by)
        .fetch_one(&self.pool)
        .await
        .map_err(map_sqlx)?;
        row.try_into()
    }

    async fn update(&self, id: i64, input: WebhookUpdate) -> Result<Webhook, WebhookError> {
        let row = match input.secret {
            Some(new_secret) => {
                crate::logged::logged_query_as::<WebhookRow>(
                    "UPDATE webhooks SET name = $2, provider = $3, url = $4, secret = $5, \
                     events = $6, enabled = $7, updated_at = now() \
                     WHERE id = $1 \
                     RETURNING id, name, provider, url, secret, events, enabled, created_by, created_at, updated_at",
                )
                .bind(id)
                .bind(input.name)
                .bind(input.provider.as_str())
                .bind(input.url)
                .bind(new_secret)
                .bind(input.events)
                .bind(input.enabled)
                .fetch_optional(&self.pool)
                .await
                .map_err(map_sqlx)?
            }
            None => {
                crate::logged::logged_query_as::<WebhookRow>(
                    "UPDATE webhooks SET name = $2, provider = $3, url = $4, \
                     events = $5, enabled = $6, updated_at = now() \
                     WHERE id = $1 \
                     RETURNING id, name, provider, url, secret, events, enabled, created_by, created_at, updated_at",
                )
                .bind(id)
                .bind(input.name)
                .bind(input.provider.as_str())
                .bind(input.url)
                .bind(input.events)
                .bind(input.enabled)
                .fetch_optional(&self.pool)
                .await
                .map_err(map_sqlx)?
            }
        }
        .ok_or(WebhookError::NotFound)?;
        row.try_into()
    }

    async fn delete(&self, id: i64) -> Result<(), WebhookError> {
        let affected = crate::logged::logged_query("DELETE FROM webhooks WHERE id = $1")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(map_sqlx)?
            .rows_affected();
        if affected == 0 {
            return Err(WebhookError::NotFound);
        }
        Ok(())
    }

    async fn create_delivery(
        &self,
        webhook_id: i64,
        event_type: &str,
        payload: serde_json::Value,
    ) -> Result<WebhookDelivery, WebhookError> {
        let row = crate::logged::logged_query_as::<WebhookDeliveryRow>(
            "INSERT INTO webhook_deliveries (webhook_id, event_type, payload) \
             VALUES ($1, $2, $3) \
             RETURNING id, webhook_id, event_type, payload, status, http_status, attempts, last_error, created_at, updated_at",
        )
        .bind(webhook_id)
        .bind(event_type)
        .bind(payload)
        .fetch_one(&self.pool)
        .await
        .map_err(map_sqlx)?;
        Ok(row.into())
    }

    async fn find_delivery(&self, id: i64) -> Result<Option<WebhookDelivery>, WebhookError> {
        let row = crate::logged::logged_query_as::<WebhookDeliveryRow>(
            "SELECT id, webhook_id, event_type, payload, status, http_status, attempts, last_error, created_at, updated_at \
             FROM webhook_deliveries WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_sqlx)?;
        Ok(row.map(Into::into))
    }

    async fn mark_delivery_result(
        &self,
        id: i64,
        status: &str,
        http_status: Option<i32>,
        attempts: i32,
        last_error: Option<&str>,
    ) -> Result<(), WebhookError> {
        crate::logged::logged_query(
            "UPDATE webhook_deliveries SET status = $2, http_status = $3, attempts = $4, \
             last_error = $5, updated_at = now() WHERE id = $1",
        )
        .bind(id)
        .bind(status)
        .bind(http_status)
        .bind(attempts)
        .bind(last_error)
        .execute(&self.pool)
        .await
        .map_err(map_sqlx)?;
        Ok(())
    }

    async fn list_deliveries(
        &self,
        webhook_id: i64,
        limit: i64,
    ) -> Result<Vec<WebhookDelivery>, WebhookError> {
        let rows = crate::logged::logged_query_as::<WebhookDeliveryRow>(
            "SELECT id, webhook_id, event_type, payload, status, http_status, attempts, last_error, created_at, updated_at \
             FROM webhook_deliveries WHERE webhook_id = $1 ORDER BY created_at DESC, id DESC LIMIT $2",
        )
        .bind(webhook_id)
        .bind(limit.clamp(1, 100))
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx)?;
        Ok(rows.into_iter().map(Into::into).collect())
    }
}

/// 格式化不同 Provider 的 JSON 请求体。
pub fn format_provider_body(
    provider: WebhookProvider,
    event_type: &str,
    payload: &serde_json::Value,
) -> serde_json::Value {
    let summary = payload
        .get("summary")
        .and_then(|v| v.as_str())
        .unwrap_or(event_type);
    let title = payload
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("Aries Next 通知");
    match provider {
        WebhookProvider::Generic => serde_json::json!({
            "event": event_type,
            "data": payload,
        }),
        WebhookProvider::Feishu => serde_json::json!({
            "msg_type": "text",
            "content": { "text": format!("[{title}] {summary}") }
        }),
        WebhookProvider::Discord => serde_json::json!({
            "content": format!("**{title}**\n{summary}")
        }),
        WebhookProvider::Telegram => serde_json::json!({
            "text": format!("{title}\n{summary}")
        }),
        WebhookProvider::Bark => serde_json::json!({
            "title": title,
            "body": summary,
        }),
    }
}

/// 执行单次 Webhook 出站投递（强制经过 SSRF 防护与 10 秒超时；generic 附带 `X-Aries-Signature`）。
pub async fn send_webhook(
    webhook: &Webhook,
    event_type: &str,
    payload: &serde_json::Value,
) -> Result<u16, String> {
    let url = crate::net_guard::validate_outbound_url(&webhook.url)
        .await
        .map_err(|e| format!("ssrf guard blocked webhook url: {e}"))?;
    let client =
        crate::net_guard::safe_http_client(Duration::from_secs(10)).map_err(|e| e.to_string())?;
    let body = serde_json::to_vec(&format_provider_body(webhook.provider, event_type, payload))
        .map_err(|e| format!("serialize webhook body failed: {e}"))?;

    let mut req = client
        .post(url)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .header("X-Aries-Event", event_type)
        .body(body.clone());

    if webhook.provider == WebhookProvider::Generic
        && let Some(secret) = webhook.secret.as_deref().filter(|s| !s.is_empty())
    {
        // RFC 2104 HMAC-SHA256 实现（避免给 infra 额外引入 hmac 依赖）。
        let sig = hmac_sha256_hex(secret.as_bytes(), &body);
        req = req.header("X-Aries-Signature", format!("sha256={sig}"));
    }

    let response = req
        .send()
        .await
        .map_err(|e| format!("webhook send failed: {e}"))?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(format!("webhook returned HTTP {status}"));
    }
    Ok(status)
}

/// 轻量 RFC 2104 HMAC-SHA256（十六进制小写），复用已有的 `sha2` crate。
fn hmac_sha256_hex(key: &[u8], msg: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    const BLOCK_SIZE: usize = 64;
    let mut k = [0u8; BLOCK_SIZE];
    if key.len() > BLOCK_SIZE {
        let digest = Sha256::digest(key);
        k[..32].copy_from_slice(&digest);
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; BLOCK_SIZE];
    let mut opad = [0x5cu8; BLOCK_SIZE];
    for i in 0..BLOCK_SIZE {
        ipad[i] ^= k[i];
        opad[i] ^= k[i];
    }
    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(msg);
    let inner_hash = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_hash);
    outer
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hmac_sha256_matches_rfc4231_vector() {
        let sig = hmac_sha256_hex(b"key", b"The quick brown fox jumps over the lazy dog");
        assert_eq!(
            sig,
            "f7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8"
        );
    }
}
