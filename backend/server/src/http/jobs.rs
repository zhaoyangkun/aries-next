//! Admin 任务中心：统一查看、筛选、重试和忽略后台任务。
use std::str::FromStr;

use aries_core::{
    auth::{AuditEvent, Permission},
    jobs::{BackgroundJob, JobKind, JobListQuery, JobStatus},
};
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use super::{auth::CurrentUser, error::ApiError};
use crate::state::AppState;

/// 注册任务中心路由。
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/jobs", get(list_jobs))
        .route("/jobs/{id}", get(get_job).delete(delete_failed_job))
        .route("/jobs/{id}/retry", post(retry_job))
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
struct JobListParams {
    #[serde(default = "super::default_page")]
    page: u32,
    #[serde(default = "super::default_page_size")]
    page_size: u32,
    kind: Option<String>,
    status: Option<String>,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub(super) struct JobResponse {
    id: i64,
    kind: String,
    status: String,
    progress: i16,
    result: Option<serde_json::Value>,
    attempts: i32,
    max_attempts: i32,
    #[serde(with = "time::serde::rfc3339")]
    run_at: OffsetDateTime,
    error_message: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    completed_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    updated_at: OffsetDateTime,
}

impl From<BackgroundJob> for JobResponse {
    fn from(job: BackgroundJob) -> Self {
        let error_message = job.last_error.as_ref().map(|_| {
            match job.kind {
                JobKind::CommentNotification | JobKind::WebhookDelivery => {
                    "投递失败，请查看运行日志"
                }
                JobKind::ImportMarkdown => "导入失败，请检查文件后重试",
                _ => "任务执行失败，请查看运行日志",
            }
            .to_owned()
        });
        Self {
            id: job.id,
            kind: job.kind.as_str().to_owned(),
            status: job.status.as_str().to_owned(),
            progress: job.progress,
            result: job.result,
            attempts: job.attempts,
            max_attempts: job.max_attempts,
            run_at: job.run_at,
            error_message,
            completed_at: job.completed_at,
            created_at: job.created_at,
            updated_at: job.updated_at,
        }
    }
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct JobPageResponse {
    items: Vec<JobResponse>,
    total: i64,
    page: u32,
    page_size: u32,
}

/// 分页查询后台任务；需要 `dashboard:view`，原始 Payload 和错误详情不外泄。
#[utoipa::path(
    get,
    path = "/api/admin/jobs",
    tag = "Admin Jobs",
    operation_id = "listBackgroundJobs",
    summary = "分页查询后台任务",
    security(("cookieAuth" = [])),
    params(JobListParams),
    responses((status = 200, description = "任务分页", body = JobPageResponse))
)]
async fn list_jobs(
    State(state): State<AppState>,
    current: CurrentUser,
    Query(params): Query<JobListParams>,
) -> Result<Json<JobPageResponse>, ApiError> {
    current.require(Permission::ViewDashboard)?;
    let kind = params
        .kind
        .as_deref()
        .map(|value| {
            JobKind::from_str(value).map_err(|_| {
                ApiError::bad_request("INVALID_JOB_KIND", "Background job kind is invalid")
            })
        })
        .transpose()?;
    let status = params
        .status
        .as_deref()
        .map(|value| {
            JobStatus::from_str(value).map_err(|_| {
                ApiError::bad_request("INVALID_JOB_STATUS", "Background job status is invalid")
            })
        })
        .transpose()?;
    let page = state
        .jobs
        .list(JobListQuery {
            page: params.page,
            page_size: params.page_size,
            kind,
            status,
        })
        .await?;
    Ok(Json(JobPageResponse {
        items: page.items.into_iter().map(Into::into).collect(),
        total: page.total,
        page: page.page,
        page_size: page.page_size,
    }))
}

/// 查询任务详情；需要 `dashboard:view`。
#[utoipa::path(
    get,
    path = "/api/admin/jobs/{id}",
    tag = "Admin Jobs",
    operation_id = "getBackgroundJob",
    summary = "查询后台任务详情",
    security(("cookieAuth" = [])),
    params(("id" = i64, Path, description = "任务 ID")),
    responses((status = 200, description = "任务详情", body = JobResponse))
)]
async fn get_job(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(job_id): Path<i64>,
) -> Result<Json<JobResponse>, ApiError> {
    current.require(Permission::ViewDashboard)?;
    let job = state
        .jobs
        .find(job_id)
        .await?
        .ok_or_else(|| ApiError::not_found("JOB_NOT_FOUND", "Background job was not found"))?;
    Ok(Json(job.into()))
}

/// 重试失败任务；需要 `settings:manage` 并写 Audit。
#[utoipa::path(
    post,
    path = "/api/admin/jobs/{id}/retry",
    tag = "Admin Jobs",
    operation_id = "retryBackgroundJob",
    summary = "重试失败任务",
    security(("cookieAuth" = [])),
    params(("id" = i64, Path, description = "任务 ID")),
    responses((status = 204, description = "已重新入队"))
)]
async fn retry_job(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(job_id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    current.require(Permission::ManageSettings)?;
    let job = state.jobs.retry_failed(job_id).await?;
    write_job_audit(&state, &current, "background_job.retry", &job).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// 忽略失败任务；需要 `settings:manage` 并写 Audit。
#[utoipa::path(
    delete,
    path = "/api/admin/jobs/{id}",
    tag = "Admin Jobs",
    operation_id = "dismissBackgroundJob",
    summary = "忽略失败任务",
    security(("cookieAuth" = [])),
    params(("id" = i64, Path, description = "任务 ID")),
    responses((status = 204, description = "已删除"))
)]
async fn delete_failed_job(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(job_id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    current.require(Permission::ManageSettings)?;
    let job = state.jobs.delete_failed(job_id).await?;
    write_job_audit(&state, &current, "background_job.dismiss", &job).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn write_job_audit(
    state: &AppState,
    current: &CurrentUser,
    action: &str,
    job: &BackgroundJob,
) -> Result<(), ApiError> {
    state
        .auth
        .write_audit(AuditEvent {
            actor_user_id: Some(current.user.id),
            action: action.to_owned(),
            target_type: "background_job".to_owned(),
            target_id: Some(job.id.to_string()),
            metadata: serde_json::json!({ "kind": job.kind.as_str() }),
        })
        .await?;
    Ok(())
}
