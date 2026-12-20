//! Admin Dashboard 聚合端点：文章/评论统计 + 最近待审核评论 + 最近失败 Job 及其重试/忽略操作。

use aries_core::{
    auth::{AuditEvent, Permission},
    jobs::{BackgroundJob, JobStatus},
};
use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::{delete, get, post},
};
use serde::Serialize;
use time::OffsetDateTime;

use crate::state::AppState;

use super::{auth::CurrentUser, comments::CommentResponse, error::ApiError};

/// 注册 Dashboard 聚合与失败任务治理端点（挂载在 `/api/admin` 下）。
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/dashboard", get(get_dashboard))
        .route("/dashboard/failed-jobs/{id}/retry", post(retry_failed_job))
        .route("/dashboard/failed-jobs/{id}", delete(dismiss_failed_job))
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
#[schema(
    title = "DashboardResponse",
    description = "Dashboard 聚合：文章/评论统计、最近待审核评论与最近失败的后台任务。"
)]
struct DashboardResponse {
    articles: ArticleStats,
    comments: CommentStats,
    recent_pending_comments: Vec<CommentResponse>,
    recent_failed_jobs: Vec<FailedJobResponse>,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
#[schema(title = "ArticleStats", description = "文章计数统计。")]
struct ArticleStats {
    /// 全部文章数（不含软删除）。
    total: i64,
    /// 草稿数。
    draft: i64,
    /// 已发布数。
    published: i64,
    /// 回收站数。
    recycled: i64,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
#[schema(title = "CommentStats", description = "评论计数统计。")]
struct CommentStats {
    /// 全部评论数。
    total: i64,
    /// 待审核数。
    pending: i64,
    /// 今日新增数。
    today: i64,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
#[schema(
    title = "FailedJob",
    description = "最近失败的后台任务（status = failed）。"
)]
struct FailedJobResponse {
    id: i64,
    kind: String,
    attempts: i32,
    max_attempts: i32,
    last_error: Option<String>,
    /// 首次入队时间（RFC 3339），用于界定日志追踪时间窗起点。
    #[serde(with = "time::serde::rfc3339")]
    created_at: OffsetDateTime,
    /// 最后一次失败时间（RFC 3339）。
    #[serde(with = "time::serde::rfc3339")]
    updated_at: OffsetDateTime,
}

impl From<&BackgroundJob> for FailedJobResponse {
    /// 后台任务 → 失败任务响应 DTO。
    fn from(job: &BackgroundJob) -> Self {
        debug_assert_eq!(job.status, JobStatus::Failed);
        Self {
            id: job.id,
            kind: job.kind.as_str().to_owned(),
            attempts: job.attempts,
            max_attempts: job.max_attempts,
            last_error: job.last_error.clone(),
            created_at: job.created_at,
            updated_at: job.updated_at,
        }
    }
}

/// Dashboard 聚合统计：一次请求返回文章/评论计数、最近待审核评论与失败任务；
/// 需要 `dashboard:view` 权限。
#[utoipa::path(
    get,
    path = "/api/admin/dashboard",
    tag = "Admin Dashboard",
    operation_id = "getDashboard",
    summary = "Dashboard 聚合统计",
    description = "Dashboard 聚合：文章/评论统计、最近待审核评论与最近失败的后台任务，一次请求完成。",
    security(("cookieAuth" = [])),
    responses(
        (status = 200, description = "聚合统计", body = DashboardResponse),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无 dashboard:view 权限", body = crate::openapi::ErrorResponse),
    )
)]
async fn get_dashboard(
    State(state): State<AppState>,
    current: CurrentUser,
) -> Result<Json<DashboardResponse>, ApiError> {
    current.require(Permission::ViewDashboard)?;
    let stats = state.comments.dashboard_stats().await?;
    Ok(Json(DashboardResponse {
        articles: ArticleStats {
            total: stats.article_total,
            draft: stats.article_draft,
            published: stats.article_published,
            recycled: stats.article_recycled,
        },
        comments: CommentStats {
            total: stats.comment_total,
            pending: stats.comment_pending,
            today: stats.comment_today,
        },
        recent_pending_comments: stats
            .recent_pending_comments
            .into_iter()
            .map(Into::into)
            .collect(),
        recent_failed_jobs: stats.recent_failed_jobs.iter().map(Into::into).collect(),
    }))
}

/// 重试已失败的后台任务：重置为 `pending` 并清零重试计数，由 Worker 立即重新领取；
/// 仅 Owner（`settings:manage`）可执行，操作写入审计日志。
#[utoipa::path(
    post,
    path = "/api/admin/dashboard/failed-jobs/{id}/retry",
    tag = "Admin Dashboard",
    operation_id = "retryFailedJob",
    summary = "重试失败的后台任务",
    description = "将指定 `failed` 状态的后台任务重置为 `pending` 并立即重新调度，仅 Owner 可执行。",
    security(("cookieAuth" = [])),
    params(
        ("id" = i64, Path, description = "后台任务 ID"),
    ),
    responses(
        (status = 204, description = "已重新入队"),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无 settings:manage 权限", body = crate::openapi::ErrorResponse),
        (status = 404, description = "任务不存在或非 failed 状态", body = crate::openapi::ErrorResponse),
    )
)]
async fn retry_failed_job(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(job_id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    current.require(Permission::ManageSettings)?;
    let retried = state.jobs.retry_failed(job_id).await?;
    state
        .auth
        .write_audit(AuditEvent {
            actor_user_id: Some(current.user.id),
            action: "background_job.retry".to_owned(),
            target_type: "background_job".to_owned(),
            target_id: Some(job_id.to_string()),
            metadata: serde_json::json!({ "kind": retried.kind.as_str() }),
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// 忽略并删除已失败的后台任务记录：仅针对 `failed` 状态，避免历史已解决的告警永久挂在概览页；
/// 仅 Owner（`settings:manage`）可执行，操作写入审计日志。
#[utoipa::path(
    delete,
    path = "/api/admin/dashboard/failed-jobs/{id}",
    tag = "Admin Dashboard",
    operation_id = "dismissFailedJob",
    summary = "忽略失败的后台任务",
    description = "删除指定 `failed` 状态的后台任务记录，仅 Owner 可执行。",
    security(("cookieAuth" = [])),
    params(
        ("id" = i64, Path, description = "后台任务 ID"),
    ),
    responses(
        (status = 204, description = "已删除"),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无 settings:manage 权限", body = crate::openapi::ErrorResponse),
        (status = 404, description = "任务不存在或非 failed 状态", body = crate::openapi::ErrorResponse),
    )
)]
async fn dismiss_failed_job(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(job_id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    current.require(Permission::ManageSettings)?;
    let deleted = state.jobs.delete_failed(job_id).await?;
    state
        .auth
        .write_audit(AuditEvent {
            actor_user_id: Some(current.user.id),
            action: "background_job.dismiss".to_owned(),
            target_type: "background_job".to_owned(),
            target_id: Some(job_id.to_string()),
            metadata: serde_json::json!({ "kind": deleted.kind.as_str() }),
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
