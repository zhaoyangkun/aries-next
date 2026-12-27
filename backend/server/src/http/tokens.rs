//! 个人访问令牌（PAT）管理端点：仅允许浏览器 Session Cookie 调用，禁止使用 PAT 创建或吊销 PAT。
use std::str::FromStr;

use aries_core::auth::{AuditEvent, NewPersonalAccessToken, PatScope, PersonalAccessToken};
use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::{delete, get},
};
use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};

use crate::{
    security::{generate_token, hash_token},
    state::AppState,
};

use super::{auth::CurrentUser, error::ApiError, extract::ApiJson};

/// PAT 明文前缀，便于密钥扫描工具识别与网关鉴权快速判定。
pub const PAT_PREFIX: &str = "aries_pat_";
/// 单用户最多保留的活跃 PAT 数量。
const MAX_ACTIVE_TOKENS: usize = 20;

/// 注册 PAT 管理路由（挂载在 `/api/admin` 下）。
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/tokens", get(list_tokens).post(create_token))
        .route("/tokens/{id}", delete(revoke_token))
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct CreatePatRequest {
    /// 令牌名称（如 `Obsidian`、`PicGo`），1–80 字符。
    name: String,
    /// 授权范围：`content:manage` / `media:upload` / `dashboard:view` / `comments:moderate` / `settings:manage`。
    scopes: Vec<String>,
    /// 有效天数（1–365）；留空表示不过期。
    expires_in_days: Option<u32>,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct PatItemResponse {
    id: i64,
    name: String,
    token_prefix: String,
    scopes: Vec<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    expires_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    last_used_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    revoked_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    created_at: OffsetDateTime,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct CreatePatResponse {
    /// 明文令牌（仅创建时返回一次，请立即保存）。
    token: String,
    /// 令牌元数据。
    item: PatItemResponse,
}

impl From<PersonalAccessToken> for PatItemResponse {
    fn from(pat: PersonalAccessToken) -> Self {
        Self {
            id: pat.id,
            name: pat.name,
            token_prefix: pat.token_prefix,
            scopes: pat
                .scopes
                .into_iter()
                .map(|s| s.as_str().to_owned())
                .collect(),
            expires_at: pat.expires_at,
            last_used_at: pat.last_used_at,
            revoked_at: pat.revoked_at,
            created_at: pat.created_at,
        }
    }
}

/// 列出当前用户的全部 PAT（含已吊销记录）；仅允许 Session Cookie。
#[utoipa::path(
    get,
    path = "/api/admin/tokens",
    tag = "Admin Tokens",
    operation_id = "listPersonalAccessTokens",
    summary = "列出个人访问令牌",
    security(("cookieAuth" = [])),
    responses(
        (status = 200, body = [PatItemResponse]),
        (status = 401, body = crate::openapi::ErrorResponse),
        (status = 403, body = crate::openapi::ErrorResponse),
    )
)]
async fn list_tokens(
    State(state): State<AppState>,
    current: CurrentUser,
) -> Result<Json<Vec<PatItemResponse>>, ApiError> {
    current.require_session()?;
    let items = state.tokens.list_by_user(current.user.id).await?;
    Ok(Json(items.into_iter().map(Into::into).collect()))
}

/// 创建个人访问令牌；仅允许 Session Cookie，明文仅本次返回。
#[utoipa::path(
    post,
    path = "/api/admin/tokens",
    tag = "Admin Tokens",
    operation_id = "createPersonalAccessToken",
    summary = "创建个人访问令牌",
    description = "创建用于 Obsidian / PicGo / CLI 自动化的 Bearer PAT。原始令牌仅在创建响应中返回一次，服务端只存 SHA-256 Hash。仅允许浏览器 Session 调用。",
    security(("cookieAuth" = [])),
    request_body = CreatePatRequest,
    responses(
        (status = 201, body = CreatePatResponse),
        (status = 400, body = crate::openapi::ErrorResponse),
        (status = 401, body = crate::openapi::ErrorResponse),
        (status = 403, body = crate::openapi::ErrorResponse),
    )
)]
async fn create_token(
    State(state): State<AppState>,
    current: CurrentUser,
    ApiJson(request): ApiJson<CreatePatRequest>,
) -> Result<(StatusCode, Json<CreatePatResponse>), ApiError> {
    current.require_session()?;
    let name = request.name.trim();
    if !(1..=80).contains(&name.chars().count()) {
        return Err(ApiError::bad_request(
            "INVALID_TOKEN_NAME",
            "Token name must contain 1 to 80 characters",
        ));
    }
    if request.scopes.is_empty() {
        return Err(ApiError::bad_request(
            "INVALID_TOKEN_SCOPES",
            "At least one scope must be selected",
        ));
    }
    let mut scopes = Vec::with_capacity(request.scopes.len());
    for raw in &request.scopes {
        let scope = PatScope::from_str(raw.trim())
            .map_err(|_| ApiError::bad_request("INVALID_TOKEN_SCOPES", "Unknown token scope"))?;
        // 禁止签发超出当前用户角色权限的令牌。
        if !current.user.role.allows(scope.required_permission()) {
            return Err(ApiError::forbidden(
                "PERMISSION_DENIED",
                "Cannot grant a scope that exceeds your role",
            ));
        }
        if !scopes.contains(&scope) {
            scopes.push(scope);
        }
    }
    let expires_at = match request.expires_in_days {
        None => None,
        Some(days) if (1..=365).contains(&days) => {
            Some(OffsetDateTime::now_utc() + Duration::days(i64::from(days)))
        }
        Some(_) => {
            return Err(ApiError::bad_request(
                "INVALID_TOKEN_EXPIRY",
                "expires_in_days must be between 1 and 365",
            ));
        }
    };
    let existing = state.tokens.list_by_user(current.user.id).await?;
    let active_count = existing.iter().filter(|t| t.revoked_at.is_none()).count();
    if active_count >= MAX_ACTIVE_TOKENS {
        return Err(ApiError::conflict(
            "TOO_MANY_TOKENS",
            "Maximum number of active personal access tokens reached",
        ));
    }

    let raw_secret = generate_token()?;
    let plaintext = format!("{PAT_PREFIX}{raw_secret}");
    let prefix = plaintext.chars().take(16).collect::<String>();
    let token_hash = hash_token(&plaintext);
    let created = state
        .tokens
        .create(NewPersonalAccessToken {
            user_id: current.user.id,
            name: name.to_owned(),
            token_prefix: prefix,
            token_hash,
            scopes,
            expires_at,
        })
        .await?;
    state
        .auth
        .write_audit(AuditEvent {
            actor_user_id: Some(current.user.id),
            action: "auth.pat_created".to_owned(),
            target_type: "personal_access_token".to_owned(),
            target_id: Some(created.id.to_string()),
            metadata: serde_json::json!({
                "name": created.name,
                "scopes": created.scopes.iter().map(|s| s.as_str()).collect::<Vec<_>>(),
            }),
        })
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(CreatePatResponse {
            token: plaintext,
            item: created.into(),
        }),
    ))
}

/// 吊销当前用户的指定 PAT；仅允许 Session Cookie。
#[utoipa::path(
    delete,
    path = "/api/admin/tokens/{id}",
    tag = "Admin Tokens",
    operation_id = "revokePersonalAccessToken",
    summary = "吊销个人访问令牌",
    security(("cookieAuth" = [])),
    params(("id" = i64, Path)),
    responses(
        (status = 204),
        (status = 401, body = crate::openapi::ErrorResponse),
        (status = 403, body = crate::openapi::ErrorResponse),
        (status = 404, body = crate::openapi::ErrorResponse),
    )
)]
async fn revoke_token(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    current.require_session()?;
    if !state.tokens.revoke(current.user.id, id).await? {
        return Err(ApiError::not_found(
            "TOKEN_NOT_FOUND",
            "Personal access token was not found",
        ));
    }
    state
        .auth
        .write_audit(AuditEvent {
            actor_user_id: Some(current.user.id),
            action: "auth.pat_revoked".to_owned(),
            target_type: "personal_access_token".to_owned(),
            target_id: Some(id.to_string()),
            metadata: serde_json::json!({}),
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
