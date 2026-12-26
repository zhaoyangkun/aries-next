//! AI 内链与内容巡检 HTTP 端点。
use aries_core::{
    auth::{AuditEvent, Permission},
    content_suggestions::{ContentSuggestion, SuggestionStatus},
    jobs::{JobKind, NewBackgroundJob},
};
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use super::{auth::CurrentUser, error::ApiError, extract::ApiJson};
use crate::{ai_maintenance::ensure_enabled, state::AppState};

/// 注册内容维护路由。
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/articles/{id}/internal-links", post(create_internal_links))
        .route("/articles/{id}/suggestions", get(list_article_suggestions))
        .route("/suggestions/{id}/accept", post(accept_suggestion))
        .route("/suggestions/{id}/dismiss", post(dismiss_suggestion))
        .route("/content-audits", post(create_content_audit))
        .route("/content-audits/suggestions", get(list_audit_suggestions))
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct ContentAuditRequest {
    /// 仅扫描指定文章；缺省扫描全部已发布文章。
    article_id: Option<i64>,
    /// 显式启用 AI 语义巡检；默认只运行确定性规则。
    #[serde(default)]
    include_ai: bool,
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
struct SuggestionListParams {
    #[serde(default = "super::default_page")]
    page: u32,
    #[serde(default = "super::default_page_size")]
    page_size: u32,
    kind: Option<String>,
    status: Option<String>,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct ContentSuggestionResponse {
    id: i64,
    article_id: i64,
    article_title: String,
    kind: String,
    severity: String,
    status: String,
    source_excerpt: String,
    suggested_anchor: String,
    target_article_id: Option<i64>,
    target_slug: Option<String>,
    message: String,
    reason: String,
    content_hash: String,
    #[serde(with = "time::serde::rfc3339")]
    created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    updated_at: OffsetDateTime,
}

impl From<ContentSuggestion> for ContentSuggestionResponse {
    fn from(item: ContentSuggestion) -> Self {
        Self {
            id: item.id,
            article_id: item.article_id,
            article_title: item.article_title,
            kind: item.kind,
            severity: item.severity,
            status: item.status.as_str().to_owned(),
            source_excerpt: item.source_excerpt,
            suggested_anchor: item.suggested_anchor,
            target_article_id: item.target_article_id,
            target_slug: item.target_slug,
            message: item.message,
            reason: item.reason,
            content_hash: item.content_hash,
            created_at: item.created_at,
            updated_at: item.updated_at,
        }
    }
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct SuggestionPageResponse {
    items: Vec<ContentSuggestionResponse>,
    total: i64,
    page: u32,
    page_size: u32,
}

/// 创建 AI 内链建议任务；需要 `content:manage` 与独立 Feature 开关。
#[utoipa::path(post, path = "/api/admin/articles/{id}/internal-links", tag = "Admin Content Maintenance",
    operation_id = "createInternalLinkSuggestions", summary = "生成 AI 内链建议", security(("cookieAuth" = [])),
    params(("id" = i64, Path)), responses((status = 202, body = super::jobs::JobResponse), (status = 403, body = crate::openapi::ErrorResponse)))]
async fn create_internal_links(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(article_id): Path<i64>,
) -> Result<Response, ApiError> {
    current.require(Permission::ManageContent)?;
    state
        .content
        .find_article(article_id)
        .await?
        .ok_or(aries_core::content::ContentError::NotFound)?;
    ensure_enabled(&state, aries_core::ai::AiFeature::EditorInternalLinks)
        .await
        .map_err(|_| {
            ApiError::forbidden(
                "AI_FEATURE_DISABLED",
                "AI internal links feature is disabled",
            )
        })?;
    check_limit(&state, &current)?;
    let job = state
        .jobs
        .enqueue(
            NewBackgroundJob::new(
                JobKind::AiInternalLinks,
                serde_json::json!({ "article_id": article_id }),
            )
            .with_created_by(current.user.id),
        )
        .await?;
    Ok((
        StatusCode::ACCEPTED,
        Json(super::jobs::JobResponse::from(job)),
    )
        .into_response())
}

/// 创建内容巡检任务；需要 `content:manage`，AI 巡检有独立开关。
#[utoipa::path(post, path = "/api/admin/content-audits", tag = "Admin Content Maintenance",
    operation_id = "createContentAudit", summary = "创建内容巡检任务", security(("cookieAuth" = [])),
    request_body(content = ContentAuditRequest), responses((status = 202, body = super::jobs::JobResponse)))]
async fn create_content_audit(
    State(state): State<AppState>,
    current: CurrentUser,
    ApiJson(request): ApiJson<ContentAuditRequest>,
) -> Result<Response, ApiError> {
    current.require(Permission::ManageContent)?;
    if request.include_ai {
        ensure_enabled(&state, aries_core::ai::AiFeature::ContentAudit)
            .await
            .map_err(|_| {
                ApiError::forbidden(
                    "AI_FEATURE_DISABLED",
                    "AI content audit feature is disabled",
                )
            })?;
    }
    check_limit(&state, &current)?;
    let job = state.jobs.enqueue(NewBackgroundJob::new(
        JobKind::ContentAudit, serde_json::json!({ "article_id": request.article_id, "include_ai": request.include_ai }),
    ).with_created_by(current.user.id)).await?;
    Ok((
        StatusCode::ACCEPTED,
        Json(super::jobs::JobResponse::from(job)),
    )
        .into_response())
}

/// 查询指定文章的建议。
#[utoipa::path(get, path = "/api/admin/articles/{id}/suggestions", tag = "Admin Content Maintenance",
    operation_id = "listArticleSuggestions", summary = "查询文章建议", security(("cookieAuth" = [])), params(("id" = i64, Path), SuggestionListParams),
    responses((status = 200, body = SuggestionPageResponse)))]
async fn list_article_suggestions(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(article_id): Path<i64>,
    Query(params): Query<SuggestionListParams>,
) -> Result<Json<SuggestionPageResponse>, ApiError> {
    list_suggestions(state, current, Some(article_id), params).await
}

/// 查询全局巡检建议。
#[utoipa::path(get, path = "/api/admin/content-audits/suggestions", tag = "Admin Content Maintenance",
    operation_id = "listContentAuditSuggestions", summary = "查询内容巡检结果", security(("cookieAuth" = [])), params(SuggestionListParams),
    responses((status = 200, body = SuggestionPageResponse)))]
async fn list_audit_suggestions(
    State(state): State<AppState>,
    current: CurrentUser,
    Query(params): Query<SuggestionListParams>,
) -> Result<Json<SuggestionPageResponse>, ApiError> {
    list_suggestions(state, current, None, params).await
}

async fn list_suggestions(
    state: AppState,
    current: CurrentUser,
    article_id: Option<i64>,
    params: SuggestionListParams,
) -> Result<Json<SuggestionPageResponse>, ApiError> {
    current.require(Permission::ManageContent)?;
    let status = params
        .status
        .as_deref()
        .map(|status| match status {
            "pending" => Ok(SuggestionStatus::Pending),
            "accepted" => Ok(SuggestionStatus::Accepted),
            "dismissed" => Ok(SuggestionStatus::Dismissed),
            "resolved" => Ok(SuggestionStatus::Resolved),
            _ => Err(ApiError::bad_request(
                "INVALID_SUGGESTION_STATUS",
                "Suggestion status is invalid",
            )),
        })
        .transpose()?;
    let page = state
        .suggestions
        .list(
            article_id,
            params.kind,
            status,
            params.page,
            params.page_size,
        )
        .await?;
    Ok(Json(SuggestionPageResponse {
        items: page.items.into_iter().map(Into::into).collect(),
        total: page.total,
        page: page.page,
        page_size: page.page_size,
    }))
}

/// 接受建议；只改变建议状态，正文由编辑器单独保存。
#[utoipa::path(post, path = "/api/admin/suggestions/{id}/accept", tag = "Admin Content Maintenance",
    operation_id = "acceptContentSuggestion", summary = "接受内容建议", security(("cookieAuth" = [])), params(("id" = i64, Path)),
    responses((status = 200, body = ContentSuggestionResponse)))]
async fn accept_suggestion(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(id): Path<i64>,
) -> Result<Json<ContentSuggestionResponse>, ApiError> {
    set_suggestion_status(state, current, id, SuggestionStatus::Accepted).await
}

/// 忽略建议；重扫不会自动复活 Dismissed 项。
#[utoipa::path(post, path = "/api/admin/suggestions/{id}/dismiss", tag = "Admin Content Maintenance",
    operation_id = "dismissContentSuggestion", summary = "忽略内容建议", security(("cookieAuth" = [])), params(("id" = i64, Path)),
    responses((status = 200, body = ContentSuggestionResponse)))]
async fn dismiss_suggestion(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(id): Path<i64>,
) -> Result<Json<ContentSuggestionResponse>, ApiError> {
    set_suggestion_status(state, current, id, SuggestionStatus::Dismissed).await
}

async fn set_suggestion_status(
    state: AppState,
    current: CurrentUser,
    id: i64,
    status: SuggestionStatus,
) -> Result<Json<ContentSuggestionResponse>, ApiError> {
    current.require(Permission::ManageContent)?;
    let suggestion = state.suggestions.set_status(id, status).await?;
    state
        .auth
        .write_audit(AuditEvent {
            actor_user_id: Some(current.user.id),
            action: format!("content_suggestion.{}", status.as_str()),
            target_type: "content_suggestion".to_owned(),
            target_id: Some(id.to_string()),
            metadata: serde_json::json!({}),
        })
        .await?;
    Ok(Json(suggestion.into()))
}

fn check_limit(state: &AppState, current: &CurrentUser) -> Result<(), ApiError> {
    let decision = state.rate_limiter.check(
        &format!("content-maintenance:{}", current.user.id),
        10,
        std::time::Duration::from_secs(60),
    );
    if decision.allowed() {
        Ok(())
    } else {
        Err(ApiError::rate_limited_retry_after(decision.retry_after()))
    }
}
