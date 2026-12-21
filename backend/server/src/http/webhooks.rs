//! Admin Webhook 管理端点与事件入队辅助函数（强制 `net_guard` SSRF 防护与 write-only secret）。
use aries_core::{
    auth::{AuditEvent, Permission},
    jobs::{JobKind, NewBackgroundJob},
    webhooks::{
        ALLOWED_WEBHOOK_EVENTS, NewWebhook, Webhook, WebhookDelivery, WebhookError,
        WebhookProvider, WebhookUpdate,
    },
};
use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::state::AppState;

use super::{auth::CurrentUser, error::ApiError, extract::ApiJson};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/webhooks", get(list_webhooks).post(create_webhook))
        .route(
            "/webhooks/{id}",
            axum::routing::put(update_webhook).delete(delete_webhook),
        )
        .route("/webhooks/{id}/test", post(test_webhook))
        .route("/webhooks/{id}/deliveries", get(list_webhook_deliveries))
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct WebhookResponse {
    id: i64,
    name: String,
    provider: String,
    url: String,
    /// `secret` 为 write-only，永不回传明文。
    secret_set: bool,
    events: Vec<String>,
    enabled: bool,
    #[serde(with = "time::serde::rfc3339")]
    created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    updated_at: OffsetDateTime,
}

impl From<Webhook> for WebhookResponse {
    fn from(w: Webhook) -> Self {
        Self {
            id: w.id,
            name: w.name,
            provider: w.provider.as_str().to_owned(),
            url: w.url,
            secret_set: w.secret.as_deref().is_some_and(|s| !s.is_empty()),
            events: w.events,
            enabled: w.enabled,
            created_at: w.created_at,
            updated_at: w.updated_at,
        }
    }
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct WebhookDeliveryResponse {
    id: i64,
    webhook_id: i64,
    event_type: String,
    payload: serde_json::Value,
    status: String,
    http_status: Option<i32>,
    attempts: i32,
    last_error: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    updated_at: OffsetDateTime,
}

impl From<WebhookDelivery> for WebhookDeliveryResponse {
    fn from(d: WebhookDelivery) -> Self {
        Self {
            id: d.id,
            webhook_id: d.webhook_id,
            event_type: d.event_type,
            payload: d.payload,
            status: d.status,
            http_status: d.http_status,
            attempts: d.attempts,
            last_error: d.last_error,
            created_at: d.created_at,
            updated_at: d.updated_at,
        }
    }
}

fn deserialize_nullable_secret<'de, D>(deserializer: D) -> Result<Option<Option<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<String>::deserialize(deserializer).map(Some)
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct WebhookPayload {
    name: String,
    provider: String,
    url: String,
    /// 三态：省略保持不变、显式 `null` 或空串清空、非空字符串更新。
    #[serde(default, deserialize_with = "deserialize_nullable_secret")]
    secret: Option<Option<String>>,
    #[serde(default)]
    events: Vec<String>,
    #[serde(default = "default_true")]
    enabled: bool,
}

const fn default_true() -> bool {
    true
}

fn validate_payload(
    payload: &WebhookPayload,
) -> Result<(String, WebhookProvider, String, Vec<String>), ApiError> {
    let name = payload.name.trim().to_owned();
    if name.is_empty() || name.chars().count() > 80 {
        return Err(ApiError::bad_request(
            "INVALID_WEBHOOK_NAME",
            "Name must be 1-80 chars",
        ));
    }
    let provider: WebhookProvider = payload
        .provider
        .parse()
        .map_err(|_| ApiError::bad_request("INVALID_WEBHOOK_PROVIDER", "Invalid provider"))?;
    let url = payload.url.trim().to_owned();
    if !(url.starts_with("https://") || url.starts_with("http://")) || url.len() > 2048 {
        return Err(ApiError::bad_request(
            "INVALID_WEBHOOK_URL",
            "URL must use http or https",
        ));
    }
    let mut events = Vec::new();
    for event in &payload.events {
        let trimmed = event.trim();
        if !ALLOWED_WEBHOOK_EVENTS.contains(&trimmed) {
            return Err(ApiError::bad_request(
                "INVALID_WEBHOOK_EVENT",
                "Unsupported webhook event",
            ));
        }
        if !events.iter().any(|e: &String| e == trimmed) {
            events.push(trimmed.to_owned());
        }
    }
    Ok((name, provider, url, events))
}

fn map_err(error: WebhookError) -> ApiError {
    match error {
        WebhookError::InvalidProvider => {
            ApiError::bad_request("INVALID_WEBHOOK_PROVIDER", "Invalid provider")
        }
        WebhookError::InvalidInput => {
            ApiError::bad_request("INVALID_WEBHOOK_INPUT", "Invalid input")
        }
        WebhookError::NotFound => ApiError::not_found("WEBHOOK_NOT_FOUND", "Webhook was not found"),
        WebhookError::StoreUnavailable => ApiError::internal(),
    }
}

#[utoipa::path(
    get,
    path = "/api/admin/webhooks",
    tag = "Admin Webhooks",
    operation_id = "listWebhooks",
    summary = "列出全部 Webhook 订阅",
    security(("cookieAuth" = [])),
    responses((status = 200, description = "Webhook 列表", body = [WebhookResponse]))
)]
async fn list_webhooks(
    State(state): State<AppState>,
    current: CurrentUser,
) -> Result<Json<Vec<WebhookResponse>>, ApiError> {
    current.require(Permission::ManageSettings)?;
    let list = state.webhooks.list().await.map_err(map_err)?;
    Ok(Json(list.into_iter().map(Into::into).collect()))
}

#[utoipa::path(
    post,
    path = "/api/admin/webhooks",
    tag = "Admin Webhooks",
    operation_id = "createWebhook",
    summary = "新建 Webhook",
    security(("cookieAuth" = [])),
    request_body(content = WebhookPayload, content_type = "application/json"),
    responses((status = 201, description = "创建成功", body = WebhookResponse))
)]
async fn create_webhook(
    State(state): State<AppState>,
    current: CurrentUser,
    ApiJson(payload): ApiJson<WebhookPayload>,
) -> Result<(StatusCode, Json<WebhookResponse>), ApiError> {
    current.require(Permission::ManageSettings)?;
    let (name, provider, url, events) = validate_payload(&payload)?;
    let secret = payload
        .secret
        .flatten()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    let created = state
        .webhooks
        .create(NewWebhook {
            name,
            provider,
            url,
            secret,
            events,
            enabled: payload.enabled,
            created_by: current.user.id,
        })
        .await
        .map_err(map_err)?;
    state
        .auth
        .write_audit(AuditEvent {
            actor_user_id: Some(current.user.id),
            action: "webhook.created".to_owned(),
            target_type: "webhook".to_owned(),
            target_id: Some(created.id.to_string()),
            metadata: serde_json::json!({ "provider": created.provider.as_str() }),
        })
        .await?;
    Ok((StatusCode::CREATED, Json(created.into())))
}

#[utoipa::path(
    put,
    path = "/api/admin/webhooks/{id}",
    tag = "Admin Webhooks",
    operation_id = "updateWebhook",
    summary = "更新 Webhook",
    security(("cookieAuth" = [])),
    params(("id" = i64, Path, description = "Webhook ID")),
    request_body(content = WebhookPayload, content_type = "application/json"),
    responses((status = 200, description = "更新成功", body = WebhookResponse))
)]
async fn update_webhook(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(id): Path<i64>,
    ApiJson(payload): ApiJson<WebhookPayload>,
) -> Result<Json<WebhookResponse>, ApiError> {
    current.require(Permission::ManageSettings)?;
    let (name, provider, url, events) = validate_payload(&payload)?;
    let secret = payload
        .secret
        .map(|opt| opt.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()));
    let updated = state
        .webhooks
        .update(
            id,
            WebhookUpdate {
                name,
                provider,
                url,
                secret,
                events,
                enabled: payload.enabled,
            },
        )
        .await
        .map_err(map_err)?;
    Ok(Json(updated.into()))
}

#[utoipa::path(
    delete,
    path = "/api/admin/webhooks/{id}",
    tag = "Admin Webhooks",
    operation_id = "deleteWebhook",
    summary = "删除 Webhook",
    security(("cookieAuth" = [])),
    params(("id" = i64, Path, description = "Webhook ID")),
    responses((status = 204, description = "已删除"))
)]
async fn delete_webhook(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    current.require(Permission::ManageSettings)?;
    state.webhooks.delete(id).await.map_err(map_err)?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/api/admin/webhooks/{id}/test",
    tag = "Admin Webhooks",
    operation_id = "testWebhook",
    summary = "发送一条测试 Webhook（同步返回状态）",
    security(("cookieAuth" = [])),
    params(("id" = i64, Path, description = "Webhook ID")),
    responses((status = 200, description = "测试投递结果", body = WebhookDeliveryResponse))
)]
async fn test_webhook(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(id): Path<i64>,
) -> Result<Json<WebhookDeliveryResponse>, ApiError> {
    current.require(Permission::ManageSettings)?;
    let webhook = state
        .webhooks
        .find(id)
        .await
        .map_err(map_err)?
        .ok_or_else(|| map_err(WebhookError::NotFound))?;
    let payload = serde_json::json!({
        "title": "Aries Next 测试通知",
        "summary": "这是一条来自管理端的 Webhook 连通性测试消息。",
    });
    let delivery = state
        .webhooks
        .create_delivery(id, "test.ping", payload.clone())
        .await
        .map_err(map_err)?;
    match aries_infra::webhooks::send_webhook(&webhook, "test.ping", &payload).await {
        Ok(status) => {
            let _ = state
                .webhooks
                .mark_delivery_result(delivery.id, "sent", Some(i32::from(status)), 1, None)
                .await;
        }
        Err(err) => {
            let _ = state
                .webhooks
                .mark_delivery_result(delivery.id, "failed", None, 1, Some(&err))
                .await;
        }
    }
    let fresh = state
        .webhooks
        .find_delivery(delivery.id)
        .await
        .map_err(map_err)?
        .unwrap_or(delivery);
    Ok(Json(fresh.into()))
}

#[utoipa::path(
    get,
    path = "/api/admin/webhooks/{id}/deliveries",
    tag = "Admin Webhooks",
    operation_id = "listWebhookDeliveries",
    summary = "查询 Webhook 投递记录",
    security(("cookieAuth" = [])),
    params(("id" = i64, Path, description = "Webhook ID")),
    responses((status = 200, description = "投递记录列表", body = [WebhookDeliveryResponse]))
)]
async fn list_webhook_deliveries(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(id): Path<i64>,
) -> Result<Json<Vec<WebhookDeliveryResponse>>, ApiError> {
    current.require(Permission::ManageSettings)?;
    let list = state
        .webhooks
        .list_deliveries(id, 50)
        .await
        .map_err(map_err)?;
    Ok(Json(list.into_iter().map(Into::into).collect()))
}

/// 业务事件触发 Webhook：查出订阅该事件的启用项并入队异步投递任务（失败仅记日志，不阻塞主业务）。
pub async fn enqueue_event(state: &AppState, event_type: &str, payload: serde_json::Value) {
    let hooks = match state.webhooks.list_enabled_for_event(event_type).await {
        Ok(hooks) => hooks,
        Err(error) => {
            tracing::warn!(error = %error, event_type, "failed to query webhooks for event");
            return;
        }
    };
    for hook in hooks {
        let delivery = match state
            .webhooks
            .create_delivery(hook.id, event_type, payload.clone())
            .await
        {
            Ok(d) => d,
            Err(error) => {
                tracing::warn!(error = %error, webhook_id = hook.id, "failed to record webhook delivery");
                continue;
            }
        };
        if let Err(error) = state
            .jobs
            .enqueue(NewBackgroundJob::new(
                JobKind::WebhookDelivery,
                serde_json::json!({ "delivery_id": delivery.id }),
            ))
            .await
        {
            tracing::warn!(error = %error, delivery_id = delivery.id, "failed to enqueue webhook job");
        }
    }
}
