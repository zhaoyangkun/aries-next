//! Admin 订阅者管理：分页、状态统计与隐私删除。
use aries_core::{
    auth::{AuditEvent, Permission},
    subscriptions::{Subscriber, SubscriberStatus},
};
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    routing::get,
};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use super::{auth::CurrentUser, error::ApiError};
use crate::state::AppState;

/// 注册 Admin 订阅者路由。
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/subscriptions", get(list_subscribers))
        .route(
            "/subscriptions/{id}",
            axum::routing::delete(delete_subscriber),
        )
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
struct SubscriberListParams {
    #[serde(default = "super::default_page")]
    page: u32,
    #[serde(default = "super::default_page_size")]
    page_size: u32,
    status: Option<String>,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct SubscriberResponse {
    id: i64,
    email: String,
    status: String,
    #[serde(with = "time::serde::rfc3339::option")]
    confirmed_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    unsubscribed_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    updated_at: OffsetDateTime,
}

impl From<Subscriber> for SubscriberResponse {
    fn from(subscriber: Subscriber) -> Self {
        Self {
            id: subscriber.id,
            email: subscriber.email,
            status: subscriber.status.as_str().to_owned(),
            confirmed_at: subscriber.confirmed_at,
            unsubscribed_at: subscriber.unsubscribed_at,
            created_at: subscriber.created_at,
            updated_at: subscriber.updated_at,
        }
    }
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct SubscriberPageResponse {
    items: Vec<SubscriberResponse>,
    total: i64,
    active: i64,
    page: u32,
    page_size: u32,
}

/// 分页查询订阅者；需要 `settings:manage`，响应不含任何 Token Hash。
#[utoipa::path(get, path = "/api/admin/subscriptions", tag = "Admin Subscriptions",
    operation_id = "listSubscribers", summary = "分页查询订阅者", security(("cookieAuth" = [])), params(SubscriberListParams),
    responses((status = 200, body = SubscriberPageResponse), (status = 403, body = crate::openapi::ErrorResponse)))]
async fn list_subscribers(
    State(state): State<AppState>,
    current: CurrentUser,
    Query(params): Query<SubscriberListParams>,
) -> Result<Json<SubscriberPageResponse>, ApiError> {
    current.require(Permission::ManageSettings)?;
    let status = params
        .status
        .as_deref()
        .map(|value| match value {
            "pending" => Ok(SubscriberStatus::Pending),
            "active" => Ok(SubscriberStatus::Active),
            "unsubscribed" => Ok(SubscriberStatus::Unsubscribed),
            _ => Err(ApiError::bad_request(
                "INVALID_SUBSCRIBER_STATUS",
                "Subscriber status is invalid",
            )),
        })
        .transpose()?;
    let page = state
        .subscriptions
        .list(params.page, params.page_size, status)
        .await?;
    Ok(Json(SubscriberPageResponse {
        items: page.items.into_iter().map(Into::into).collect(),
        total: page.total,
        active: page.active,
        page: page.page,
        page_size: page.page_size,
    }))
}

/// 删除订阅者及其投递关系；需要 `settings:manage`，用于隐私删除请求。
#[utoipa::path(delete, path = "/api/admin/subscriptions/{id}", tag = "Admin Subscriptions",
    operation_id = "deleteSubscriber", summary = "删除订阅者", security(("cookieAuth" = [])),
    params(("id" = i64, Path)), responses((status = 204), (status = 404, body = crate::openapi::ErrorResponse)))]
async fn delete_subscriber(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    current.require(Permission::ManageSettings)?;
    state.subscriptions.delete(id).await?;
    state
        .auth
        .write_audit(AuditEvent {
            actor_user_id: Some(current.user.id),
            action: "subscription_subscriber.deleted".to_owned(),
            target_type: "subscription_subscriber".to_owned(),
            target_id: Some(id.to_string()),
            metadata: serde_json::json!({}),
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
