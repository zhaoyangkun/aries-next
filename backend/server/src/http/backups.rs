//! Owner 专属整站备份入口。
use aries_core::{
    auth::{AuditEvent, Permission, Role},
    backups::{BackupStatus, SiteBackup},
    jobs::{JobKind, NewBackgroundJob},
};
use axum::{
    Json, Router,
    body::Body,
    extract::{Path, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::Serialize;
use time::OffsetDateTime;
use tokio::io::AsyncReadExt;

use super::{auth::CurrentUser, error::ApiError};
use crate::state::AppState;

/// 注册整站备份路由。
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/backups", get(list_backups).post(create_backup))
        .route("/backups/{id}", axum::routing::delete(delete_backup))
        .route("/backups/{id}/download", get(download_backup))
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct BackupResponse {
    id: i64,
    status: String,
    file_name: String,
    size_bytes: i64,
    sha256: String,
    table_count: i32,
    media_count: i32,
    error: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    started_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    completed_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    created_at: OffsetDateTime,
}

impl From<SiteBackup> for BackupResponse {
    fn from(backup: SiteBackup) -> Self {
        Self {
            id: backup.id,
            status: backup.status.as_str().to_owned(),
            file_name: backup.file_name,
            size_bytes: backup.size_bytes,
            sha256: backup.sha256,
            table_count: backup.table_count,
            media_count: backup.media_count,
            error: backup.error,
            started_at: backup.started_at,
            completed_at: backup.completed_at,
            created_at: backup.created_at,
        }
    }
}

fn require_owner(current: &CurrentUser) -> Result<(), ApiError> {
    current.require(Permission::ManageSettings)?;
    if current.user.role != Role::Owner {
        return Err(ApiError::forbidden(
            "PERMISSION_DENIED",
            "Permission denied",
        ));
    }
    Ok(())
}

/// 列出备份；仅 Owner 可用，不返回服务器路径。
#[utoipa::path(get, path = "/api/admin/backups", tag = "Admin Backups",
    operation_id = "listSiteBackups", summary = "列出整站备份", security(("cookieAuth" = [])),
    responses((status = 200, body = [BackupResponse]), (status = 403, body = crate::openapi::ErrorResponse)))]
async fn list_backups(
    State(state): State<AppState>,
    current: CurrentUser,
) -> Result<Json<Vec<BackupResponse>>, ApiError> {
    require_owner(&current)?;
    Ok(Json(
        state
            .backups
            .list()
            .await?
            .into_iter()
            .map(Into::into)
            .collect(),
    ))
}

/// 创建整站备份；仅 Owner 可用，已有 Running 时返回 409。
#[utoipa::path(post, path = "/api/admin/backups", tag = "Admin Backups",
    operation_id = "createSiteBackup", summary = "创建整站备份", security(("cookieAuth" = [])),
    responses((status = 202, body = BackupResponse), (status = 409, body = crate::openapi::ErrorResponse)))]
async fn create_backup(
    State(state): State<AppState>,
    current: CurrentUser,
) -> Result<Response, ApiError> {
    require_owner(&current)?;
    let backup = state.backups.create(current.user.id).await?;
    if let Err(error) = state
        .jobs
        .enqueue(NewBackgroundJob::new(
            JobKind::SiteBackup,
            serde_json::json!({ "backup_id": backup.id }),
        ))
        .await
    {
        let _ = state
            .backups
            .fail(backup.id, "Failed to enqueue backup job")
            .await;
        return Err(error.into());
    }
    write_audit(&state, &current, "backup.created", backup.id).await?;
    Ok((StatusCode::ACCEPTED, Json(BackupResponse::from(backup))).into_response())
}

/// 下载 Ready 备份；仅 Owner 可用，禁止缓存并写 Audit。
#[utoipa::path(get, path = "/api/admin/backups/{id}/download", tag = "Admin Backups",
    operation_id = "downloadSiteBackup", summary = "下载整站备份", security(("cookieAuth" = [])),
    params(("id" = i64, Path)), responses((status = 200, content_type = "application/zip"), (status = 404, body = crate::openapi::ErrorResponse)))]
async fn download_backup(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(id): Path<i64>,
) -> Result<Response, ApiError> {
    require_owner(&current)?;
    let backup = state
        .backups
        .find(id)
        .await?
        .ok_or(aries_core::backups::BackupError::NotFound)?;
    if backup.status != BackupStatus::Ready {
        return Err(aries_core::backups::BackupError::NotFound.into());
    }
    let path = state.config.backup_dir.join(&backup.file_name);
    let file = tokio::fs::File::open(path)
        .await
        .map_err(|_| aries_core::backups::BackupError::NotFound)?;
    let stream = futures_util::stream::try_unfold(file, |mut file| async move {
        let mut buffer = vec![0_u8; 64 * 1024];
        let count = file.read(&mut buffer).await?;
        if count == 0 {
            return Ok::<_, std::io::Error>(None);
        }
        buffer.truncate(count);
        Ok(Some((buffer, file)))
    });
    write_audit(&state, &current, "backup.downloaded", id).await?;
    Ok((
        [
            (header::CONTENT_TYPE, "application/zip"),
            (header::CACHE_CONTROL, "no-store"),
            (
                header::CONTENT_DISPOSITION,
                &format!("attachment; filename=\"{}\"", backup.file_name),
            ),
        ],
        Body::from_stream(stream),
    )
        .into_response())
}

/// 删除 Ready/Failed 备份；仅 Owner 可用，Running 不可删除。
#[utoipa::path(delete, path = "/api/admin/backups/{id}", tag = "Admin Backups",
    operation_id = "deleteSiteBackup", summary = "删除整站备份", security(("cookieAuth" = [])),
    params(("id" = i64, Path)), responses((status = 204), (status = 404, body = crate::openapi::ErrorResponse)))]
async fn delete_backup(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    require_owner(&current)?;
    let backup = state.backups.delete(id).await?;
    if let Err(error) =
        tokio::fs::remove_file(state.config.backup_dir.join(&backup.file_name)).await
        && error.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(backup_id = id, error = %error, "backup metadata deleted but file removal failed");
    }
    write_audit(&state, &current, "backup.deleted", id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn write_audit(
    state: &AppState,
    current: &CurrentUser,
    action: &str,
    id: i64,
) -> Result<(), ApiError> {
    state
        .auth
        .write_audit(AuditEvent {
            actor_user_id: Some(current.user.id),
            action: action.to_owned(),
            target_type: "site_backup".to_owned(),
            target_id: Some(id.to_string()),
            metadata: serde_json::json!({}),
        })
        .await?;
    Ok(())
}
