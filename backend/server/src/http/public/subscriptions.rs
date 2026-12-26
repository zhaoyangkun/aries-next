//! Public 邮件订阅：Double Opt-in、确认与签名退订。
use std::time::Duration;

use axum::{Router, extract::State, http::HeaderMap, response::Response, routing::post};
use serde::{Deserialize, Serialize};

use super::{CACHE_NO_STORE, ClientPeer, json_with_cache, rate_limit_ip};
use crate::{
    http::{error::ApiError, extract::ApiJson},
    security::{generate_token, hash_token_hex, secrets_equal, subscription_signature},
    state::AppState,
    subscription_service::{enqueue_confirmation, settings},
};

/// 注册公开订阅路由。
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/subscriptions", post(subscribe))
        .route("/subscriptions/confirm", post(confirm))
        .route("/subscriptions/unsubscribe", post(unsubscribe))
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct SubscribeRequest {
    email: String,
    captcha_token: Option<String>,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct ConfirmSubscriptionRequest {
    token: String,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct UnsubscribeRequest {
    id: i64,
    token: String,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct SubscriptionMessageResponse {
    message: String,
}

fn message(message: &str) -> Response {
    json_with_cache(
        &SubscriptionMessageResponse {
            message: message.to_owned(),
        },
        CACHE_NO_STORE,
    )
}

fn check_rate_limit(
    state: &AppState,
    headers: &HeaderMap,
    peer: Option<&ClientPeer>,
) -> Result<(), ApiError> {
    let key = format!("subscription:{}", rate_limit_ip(headers, peer));
    let decision = state.rate_limiter.check(&key, 5, Duration::from_secs(300));
    if decision.allowed() {
        Ok(())
    } else {
        Err(ApiError::rate_limited_retry_after(decision.retry_after()))
    }
}

/// 请求邮件订阅；统一 202 响应防账号枚举，需通过限流和可选 Captcha。
#[utoipa::path(post, path = "/api/public/subscriptions", tag = "Public Subscriptions",
    operation_id = "requestSubscription", summary = "请求邮件订阅", request_body(content = SubscribeRequest),
    responses((status = 202, body = SubscriptionMessageResponse), (status = 429, body = crate::openapi::ErrorResponse)))]
async fn subscribe(
    State(state): State<AppState>,
    peer: Option<ClientPeer>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<SubscribeRequest>,
) -> Result<Response, ApiError> {
    check_rate_limit(&state, &headers, peer.as_ref())?;
    if !settings(&state).await.enabled {
        return Err(ApiError::not_found(
            "SUBSCRIPTION_DISABLED",
            "Subscription is not enabled",
        ));
    }
    let email = aries_core::comments::validate_author_email(&request.email).map_err(|_| {
        ApiError::bad_request("INVALID_SUBSCRIPTION_EMAIL", "Email address is invalid")
    })?;
    let integrations = super::anti_spam::load_integration_settings(&state).await?;
    super::captcha::verify_captcha_with_settings(
        &state.config.bootstrap_secret,
        &integrations,
        "subscription",
        request.captcha_token.as_deref(),
        Some(&rate_limit_ip(&headers, peer.as_ref())),
    )
    .await?;
    let token = generate_token()?;
    let result = state
        .subscriptions
        .request(
            &email,
            &hash_token_hex(&token),
            time::OffsetDateTime::now_utc() + time::Duration::hours(24),
        )
        .await?;
    if result.should_send {
        enqueue_confirmation(&state, result.subscriber, token)
            .await
            .map_err(|error| {
                tracing::error!(error = %error, "failed to enqueue subscription confirmation");
                ApiError::internal()
            })?;
    }
    let mut response = message("如果该邮箱可以订阅，确认邮件将很快送达。");
    *response.status_mut() = axum::http::StatusCode::ACCEPTED;
    Ok(response)
}

/// 使用一次性凭据确认订阅；Token 只以 SHA-256 摘要落库。
#[utoipa::path(post, path = "/api/public/subscriptions/confirm", tag = "Public Subscriptions",
    operation_id = "confirmSubscription", summary = "确认邮件订阅", request_body(content = ConfirmSubscriptionRequest),
    responses((status = 200, body = SubscriptionMessageResponse), (status = 400, body = crate::openapi::ErrorResponse)))]
async fn confirm(
    State(state): State<AppState>,
    ApiJson(request): ApiJson<ConfirmSubscriptionRequest>,
) -> Result<Response, ApiError> {
    if request.token.trim().is_empty() {
        return Err(ApiError::bad_request(
            "INVALID_SUBSCRIPTION_TOKEN",
            "Confirmation token is invalid or expired",
        ));
    }
    state
        .subscriptions
        .confirm(&hash_token_hex(&request.token))
        .await
        .map_err(|_| {
            ApiError::bad_request(
                "INVALID_SUBSCRIPTION_TOKEN",
                "Confirmation token is invalid or expired",
            )
        })?;
    Ok(message("订阅已确认，感谢关注。"))
}

/// 使用 HMAC 签名退订；重复退订保持成功。
#[utoipa::path(post, path = "/api/public/subscriptions/unsubscribe", tag = "Public Subscriptions",
    operation_id = "unsubscribe", summary = "退订邮件通知", request_body(content = UnsubscribeRequest),
    responses((status = 200, body = SubscriptionMessageResponse), (status = 400, body = crate::openapi::ErrorResponse)))]
async fn unsubscribe(
    State(state): State<AppState>,
    ApiJson(request): ApiJson<UnsubscribeRequest>,
) -> Result<Response, ApiError> {
    let subscriber = state.subscriptions.find(request.id).await?.ok_or_else(|| {
        ApiError::bad_request("INVALID_UNSUBSCRIBE_TOKEN", "Unsubscribe token is invalid")
    })?;
    let expected = subscription_signature(
        &state.config.bootstrap_secret,
        subscriber.id,
        &subscriber.email,
    );
    if !secrets_equal(&expected, &request.token) {
        return Err(ApiError::bad_request(
            "INVALID_UNSUBSCRIBE_TOKEN",
            "Unsubscribe token is invalid",
        ));
    }
    state.subscriptions.unsubscribe(subscriber.id).await?;
    Ok(message("已退订，不会再收到新文章通知。"))
}
