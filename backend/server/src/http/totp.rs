//! TOTP 双因素认证（2FA）管理端点：仅允许浏览器 Session Cookie 调用。
use aries_core::auth::{AuditEvent, UserStatus};
use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::{
    security::hash_token,
    state::AppState,
    totp::{
        RECOVERY_CODE_COUNT, base32_encode, build_otpauth_uri, decrypt_secret, encrypt_secret,
        generate_recovery_codes, generate_secret, normalize_recovery_code, verify_totp,
    },
};

use super::{
    auth::{CurrentUser, verify_password},
    error::ApiError,
    extract::ApiJson,
};

const TOTP_ISSUER: &str = "Aries Next";

/// 注册 TOTP 2FA 管理路由（挂载在 `/api/admin` 下）。
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/profile/totp", get(get_totp_status))
        .route("/profile/totp/setup", post(setup_totp))
        .route("/profile/totp/verify", post(verify_totp_setup))
        .route("/profile/totp/disable", post(disable_totp))
        .route(
            "/profile/totp/recovery-codes",
            post(regenerate_recovery_codes),
        )
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct TotpStatusResponse {
    enabled: bool,
    #[serde(with = "time::serde::rfc3339::option")]
    verified_at: Option<OffsetDateTime>,
    recovery_codes_remaining: i64,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct TotpSetupRequest {
    current_password: String,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct TotpSetupResponse {
    /// Base32 编码密钥（供身份验证器手动录入）。
    secret: String,
    /// 标准 `otpauth://` URI（前端本地渲染二维码）。
    otpauth_uri: String,
    issuer: &'static str,
    account: String,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct TotpVerifyRequest {
    /// 身份验证器生成的 6 位数字验证码。
    code: String,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct TotpEnableResponse {
    enabled: bool,
    /// 8 枚一次性恢复码（仅返回一次，请妥善保存）。
    recovery_codes: Vec<String>,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct TotpActionRequest {
    current_password: String,
    /// 6 位动态码或一次性恢复码。
    code: String,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct TotpRecoveryCodesResponse {
    recovery_codes: Vec<String>,
}

/// 查询当前用户的 TOTP 2FA 状态；仅允许 Session Cookie。
#[utoipa::path(
    get,
    path = "/api/admin/profile/totp",
    tag = "Admin Profile",
    operation_id = "getTotpStatus",
    summary = "查询 TOTP 2FA 状态",
    security(("cookieAuth" = [])),
    responses(
        (status = 200, body = TotpStatusResponse),
        (status = 401, body = crate::openapi::ErrorResponse),
        (status = 403, body = crate::openapi::ErrorResponse),
    )
)]
async fn get_totp_status(
    State(state): State<AppState>,
    current: CurrentUser,
) -> Result<Json<TotpStatusResponse>, ApiError> {
    current.require_session()?;
    let factor = state.totp.find_factor(current.user.id).await?;
    let (enabled, verified_at) = match factor {
        Some(f) if f.enabled => (true, f.verified_at),
        _ => (false, None),
    };
    let recovery_codes_remaining = if enabled {
        state
            .totp
            .count_remaining_recovery_codes(current.user.id)
            .await?
    } else {
        0
    };
    Ok(Json(TotpStatusResponse {
        enabled,
        verified_at,
        recovery_codes_remaining,
    }))
}

/// 发起 TOTP 绑定：校验当前密码后生成待验证密钥并加密落库。
#[utoipa::path(
    post,
    path = "/api/admin/profile/totp/setup",
    tag = "Admin Profile",
    operation_id = "setupTotp",
    summary = "初始化 TOTP 2FA 绑定",
    security(("cookieAuth" = [])),
    request_body = TotpSetupRequest,
    responses(
        (status = 200, body = TotpSetupResponse),
        (status = 400, body = crate::openapi::ErrorResponse),
        (status = 401, body = crate::openapi::ErrorResponse),
        (status = 403, body = crate::openapi::ErrorResponse),
        (status = 409, body = crate::openapi::ErrorResponse),
    )
)]
async fn setup_totp(
    State(state): State<AppState>,
    current: CurrentUser,
    ApiJson(request): ApiJson<TotpSetupRequest>,
) -> Result<Json<TotpSetupResponse>, ApiError> {
    current.require_session()?;
    verify_current_password(&state, &current, request.current_password).await?;
    if state
        .totp
        .find_factor(current.user.id)
        .await?
        .is_some_and(|f| f.enabled)
    {
        return Err(ApiError::conflict(
            "TOTP_ALREADY_ENABLED",
            "Two-factor authentication is already enabled",
        ));
    }
    let secret = generate_secret()?;
    let ciphertext = encrypt_secret(&state.config.bootstrap_secret, &secret)?;
    state
        .totp
        .upsert_pending_factor(current.user.id, &ciphertext)
        .await?;
    let secret_b32 = base32_encode(&secret);
    let otpauth_uri = build_otpauth_uri(TOTP_ISSUER, &current.user.username, &secret_b32);
    Ok(Json(TotpSetupResponse {
        secret: secret_b32,
        otpauth_uri,
        issuer: TOTP_ISSUER,
        account: current.user.username,
    }))
}

/// 验证 6 位动态码并正式启用 TOTP 2FA，同时签发 8 枚一次性恢复码。
#[utoipa::path(
    post,
    path = "/api/admin/profile/totp/verify",
    tag = "Admin Profile",
    operation_id = "verifyTotpSetup",
    summary = "确认启用 TOTP 2FA",
    security(("cookieAuth" = [])),
    request_body = TotpVerifyRequest,
    responses(
        (status = 200, body = TotpEnableResponse),
        (status = 400, body = crate::openapi::ErrorResponse),
        (status = 401, body = crate::openapi::ErrorResponse),
        (status = 403, body = crate::openapi::ErrorResponse),
    )
)]
async fn verify_totp_setup(
    State(state): State<AppState>,
    current: CurrentUser,
    ApiJson(request): ApiJson<TotpVerifyRequest>,
) -> Result<Json<TotpEnableResponse>, ApiError> {
    current.require_session()?;
    let factor = state
        .totp
        .find_factor(current.user.id)
        .await?
        .filter(|f| !f.enabled)
        .ok_or_else(|| {
            ApiError::bad_request(
                "TOTP_SETUP_REQUIRED",
                "Please initialize two-factor setup first",
            )
        })?;
    let secret = decrypt_secret(&state.config.bootstrap_secret, &factor.secret_ciphertext)?;
    let now_unix = OffsetDateTime::now_utc().unix_timestamp();
    let step = verify_totp(&secret, &request.code, now_unix).ok_or_else(|| {
        ApiError::bad_request("INVALID_TOTP_CODE", "Verification code is invalid")
    })?;
    let recovery_codes = generate_recovery_codes(RECOVERY_CODE_COUNT)?;
    let hashes: Vec<Vec<u8>> = recovery_codes
        .iter()
        .map(|code| hash_token(&normalize_recovery_code(code)))
        .collect();
    state
        .totp
        .enable_factor(current.user.id, step, &hashes)
        .await?;
    state
        .auth
        .write_audit(AuditEvent {
            actor_user_id: Some(current.user.id),
            action: "auth.totp_enabled".to_owned(),
            target_type: "user".to_owned(),
            target_id: Some(current.user.id.to_string()),
            metadata: serde_json::json!({}),
        })
        .await?;
    Ok(Json(TotpEnableResponse {
        enabled: true,
        recovery_codes,
    }))
}

/// 禁用 TOTP 2FA：校验当前密码 + 动态码或恢复码。
#[utoipa::path(
    post,
    path = "/api/admin/profile/totp/disable",
    tag = "Admin Profile",
    operation_id = "disableTotp",
    summary = "禁用 TOTP 2FA",
    security(("cookieAuth" = [])),
    request_body = TotpActionRequest,
    responses(
        (status = 204),
        (status = 400, body = crate::openapi::ErrorResponse),
        (status = 401, body = crate::openapi::ErrorResponse),
        (status = 403, body = crate::openapi::ErrorResponse),
    )
)]
async fn disable_totp(
    State(state): State<AppState>,
    current: CurrentUser,
    ApiJson(request): ApiJson<TotpActionRequest>,
) -> Result<StatusCode, ApiError> {
    current.require_session()?;
    verify_current_password(&state, &current, request.current_password).await?;
    let factor = state
        .totp
        .find_factor(current.user.id)
        .await?
        .filter(|f| f.enabled)
        .ok_or_else(|| {
            ApiError::bad_request(
                "TOTP_NOT_ENABLED",
                "Two-factor authentication is not enabled",
            )
        })?;
    verify_totp_or_recovery(
        &state,
        current.user.id,
        &factor.secret_ciphertext,
        &request.code,
    )
    .await?;
    state.totp.disable_factor(current.user.id).await?;
    state
        .auth
        .write_audit(AuditEvent {
            actor_user_id: Some(current.user.id),
            action: "auth.totp_disabled".to_owned(),
            target_type: "user".to_owned(),
            target_id: Some(current.user.id.to_string()),
            metadata: serde_json::json!({}),
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// 重新生成 8 枚一次性恢复码（旧恢复码立即失效）。
#[utoipa::path(
    post,
    path = "/api/admin/profile/totp/recovery-codes",
    tag = "Admin Profile",
    operation_id = "regenerateTotpRecoveryCodes",
    summary = "重置 TOTP 恢复码",
    security(("cookieAuth" = [])),
    request_body = TotpActionRequest,
    responses(
        (status = 200, body = TotpRecoveryCodesResponse),
        (status = 400, body = crate::openapi::ErrorResponse),
        (status = 401, body = crate::openapi::ErrorResponse),
        (status = 403, body = crate::openapi::ErrorResponse),
    )
)]
async fn regenerate_recovery_codes(
    State(state): State<AppState>,
    current: CurrentUser,
    ApiJson(request): ApiJson<TotpActionRequest>,
) -> Result<Json<TotpRecoveryCodesResponse>, ApiError> {
    current.require_session()?;
    verify_current_password(&state, &current, request.current_password).await?;
    let factor = state
        .totp
        .find_factor(current.user.id)
        .await?
        .filter(|f| f.enabled)
        .ok_or_else(|| {
            ApiError::bad_request(
                "TOTP_NOT_ENABLED",
                "Two-factor authentication is not enabled",
            )
        })?;
    let secret = decrypt_secret(&state.config.bootstrap_secret, &factor.secret_ciphertext)?;
    let now_unix = OffsetDateTime::now_utc().unix_timestamp();
    let step = verify_totp(&secret, &request.code, now_unix).ok_or_else(|| {
        ApiError::bad_request("INVALID_TOTP_CODE", "Verification code is invalid")
    })?;
    if !state.totp.record_used_step(current.user.id, step).await? {
        return Err(ApiError::bad_request(
            "INVALID_TOTP_CODE",
            "Verification code has already been used",
        ));
    }
    let recovery_codes = generate_recovery_codes(RECOVERY_CODE_COUNT)?;
    let hashes: Vec<Vec<u8>> = recovery_codes
        .iter()
        .map(|code| hash_token(&normalize_recovery_code(code)))
        .collect();
    state
        .totp
        .replace_recovery_codes(current.user.id, &hashes)
        .await?;
    state
        .auth
        .write_audit(AuditEvent {
            actor_user_id: Some(current.user.id),
            action: "auth.totp_recovery_regenerated".to_owned(),
            target_type: "user".to_owned(),
            target_id: Some(current.user.id.to_string()),
            metadata: serde_json::json!({}),
        })
        .await?;
    Ok(Json(TotpRecoveryCodesResponse { recovery_codes }))
}

async fn verify_current_password(
    state: &AppState,
    current: &CurrentUser,
    password: String,
) -> Result<(), ApiError> {
    let credentials = state
        .auth
        .find_credentials(&current.user.username)
        .await?
        .filter(|c| c.user.id == current.user.id && c.user.status == UserStatus::Active)
        .ok_or_else(ApiError::unauthorized)?;
    if !verify_password(state, password, credentials.password_hash).await? {
        return Err(ApiError::bad_request(
            "INVALID_CURRENT_PASSWORD",
            "Current password is invalid",
        ));
    }
    Ok(())
}

async fn verify_totp_or_recovery(
    state: &AppState,
    user_id: i64,
    secret_ciphertext: &str,
    code: &str,
) -> Result<(), ApiError> {
    let secret = decrypt_secret(&state.config.bootstrap_secret, secret_ciphertext)?;
    let now_unix = OffsetDateTime::now_utc().unix_timestamp();
    if let Some(step) = verify_totp(&secret, code, now_unix) {
        if state.totp.record_used_step(user_id, step).await? {
            return Ok(());
        }
        return Err(ApiError::bad_request(
            "INVALID_TOTP_CODE",
            "Verification code has already been used",
        ));
    }
    let normalized = normalize_recovery_code(code);
    if normalized.len() == 8
        && state
            .totp
            .consume_recovery_code(user_id, &hash_token(&normalized))
            .await?
    {
        return Ok(());
    }
    Err(ApiError::bad_request(
        "INVALID_TOTP_CODE",
        "Verification code is invalid",
    ))
}
