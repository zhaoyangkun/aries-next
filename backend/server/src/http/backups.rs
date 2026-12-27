//! Owner 专属整站备份入口：创建、查询、下载、删除、手动同步到 S3 与 S3 连通性测试。
use aries_core::{
    auth::{AuditEvent, Permission, Role},
    backups::{BackupStatus, BackupTrigger, SiteBackup},
    jobs::{JobKind, NewBackgroundJob},
};
use axum::{
    Json, Router,
    body::Body,
    extract::{Path, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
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
        .route("/backups/s3/test", post(test_backup_s3))
        .route("/backups/{id}", axum::routing::delete(delete_backup))
        .route("/backups/{id}/download", get(download_backup))
        .route("/backups/{id}/sync", post(sync_backup))
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct BackupResponse {
    id: i64,
    status: String,
    trigger_source: String,
    file_name: String,
    size_bytes: i64,
    sha256: String,
    table_count: i32,
    media_count: i32,
    remote_status: String,
    remote_key: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    remote_synced_at: Option<OffsetDateTime>,
    remote_error: Option<String>,
    error: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    started_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    completed_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    created_at: OffsetDateTime,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct BackupTestResponse {
    message: &'static str,
}

impl From<SiteBackup> for BackupResponse {
    fn from(backup: SiteBackup) -> Self {
        Self {
            id: backup.id,
            status: backup.status.as_str().to_owned(),
            trigger_source: backup.trigger_source.as_str().to_owned(),
            file_name: backup.file_name,
            size_bytes: backup.size_bytes,
            sha256: backup.sha256,
            table_count: backup.table_count,
            media_count: backup.media_count,
            remote_status: backup.remote_status.as_str().to_owned(),
            remote_key: backup.remote_key,
            remote_synced_at: backup.remote_synced_at,
            remote_error: backup.remote_error,
            error: backup.error,
            started_at: backup.started_at,
            completed_at: backup.completed_at,
            created_at: backup.created_at,
        }
    }
}

/// 备份管理仅允许 Owner 的浏览器 Session 调用（防止泄露的 PAT 下载/删除整站归档）。
fn require_owner_session(current: &CurrentUser) -> Result<(), ApiError> {
    current.require_session()?;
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
    require_owner_session(&current)?;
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
    require_owner_session(&current)?;
    let backup = state
        .backups
        .create(Some(current.user.id), BackupTrigger::Manual)
        .await?;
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
    require_owner_session(&current)?;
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

/// 手动同步（或重试同步）指定 Ready 备份到 S3 异地存储。
#[utoipa::path(post, path = "/api/admin/backups/{id}/sync", tag = "Admin Backups",
    operation_id = "syncSiteBackup", summary = "同步整站备份到 S3", security(("cookieAuth" = [])),
    params(("id" = i64, Path)),
    responses(
        (status = 200, body = BackupResponse),
        (status = 400, body = crate::openapi::ErrorResponse),
        (status = 404, body = crate::openapi::ErrorResponse),
        (status = 502, body = crate::openapi::ErrorResponse),
    ))]
async fn sync_backup(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(id): Path<i64>,
) -> Result<Json<BackupResponse>, ApiError> {
    require_owner_session(&current)?;
    let backup = state
        .backups
        .find(id)
        .await?
        .ok_or(aries_core::backups::BackupError::NotFound)?;
    if backup.status != BackupStatus::Ready {
        return Err(ApiError::bad_request(
            "BACKUP_NOT_READY",
            "Only ready backups can be synced to remote storage",
        ));
    }
    let settings = crate::backup::load_backup_settings(&state).await;
    if !settings.s3_enabled || settings.s3_target().is_none() {
        return Err(ApiError::bad_request(
            "BACKUP_S3_NOT_CONFIGURED",
            "S3 offsite backup sync is not enabled or configured",
        ));
    }
    crate::backup::sync_backup_to_remote(&state, backup.id, &backup.file_name)
        .await
        .map_err(|_| {
            ApiError::bad_gateway(
                "BACKUP_S3_SYNC_FAILED",
                "Failed to sync backup to S3 storage",
            )
        })?;
    write_audit(&state, &current, "backup.remote_synced", id).await?;
    let updated = state
        .backups
        .find(id)
        .await?
        .ok_or(aries_core::backups::BackupError::NotFound)?;
    Ok(Json(BackupResponse::from(updated)))
}

/// 测试当前已保存的 S3 异地备份连接（不写入测试对象）。
#[utoipa::path(post, path = "/api/admin/backups/s3/test", tag = "Admin Backups",
    operation_id = "testBackupS3Connection", summary = "测试备份 S3 连通性", security(("cookieAuth" = [])),
    responses(
        (status = 200, body = BackupTestResponse),
        (status = 400, body = crate::openapi::ErrorResponse),
        (status = 502, body = crate::openapi::ErrorResponse),
    ))]
async fn test_backup_s3(
    State(state): State<AppState>,
    current: CurrentUser,
) -> Result<Json<BackupTestResponse>, ApiError> {
    require_owner_session(&current)?;
    let settings = crate::backup::load_backup_settings(&state).await;
    let target = settings.s3_target().ok_or_else(|| {
        ApiError::bad_request(
            "BACKUP_S3_NOT_CONFIGURED",
            "S3 offsite backup configuration is incomplete",
        )
    })?;
    state
        .backup_remote
        .test_connection(&target)
        .await
        .map_err(|_| {
            ApiError::bad_gateway(
                "BACKUP_S3_TEST_FAILED",
                "Failed to connect to S3 backup bucket",
            )
        })?;
    state
        .auth
        .write_audit(AuditEvent {
            actor_user_id: Some(current.user.id),
            action: "backup.s3_tested".to_owned(),
            target_type: "setting_group".to_owned(),
            target_id: Some("backup".to_owned()),
            metadata: serde_json::json!({}),
        })
        .await?;
    Ok(Json(BackupTestResponse {
        message: "S3 connection succeeded",
    }))
}

/// 删除 Ready/Failed 备份；仅 Owner 可用，Running 不可删除；若存在远端副本则尽力清理。
#[utoipa::path(delete, path = "/api/admin/backups/{id}", tag = "Admin Backups",
    operation_id = "deleteSiteBackup", summary = "删除整站备份", security(("cookieAuth" = [])),
    params(("id" = i64, Path)), responses((status = 204), (status = 404, body = crate::openapi::ErrorResponse)))]
async fn delete_backup(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    require_owner_session(&current)?;
    let backup = state.backups.delete(id).await?;
    if let Err(error) =
        tokio::fs::remove_file(state.config.backup_dir.join(&backup.file_name)).await
        && error.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(backup_id = id, error = %error, "backup metadata deleted but file removal failed");
    }
    if let Some(remote_key) = backup.remote_key.as_deref() {
        let settings = crate::backup::load_backup_settings(&state).await;
        if let Some(target) = settings.s3_target()
            && let Err(error) = state.backup_remote.delete_object(&target, remote_key).await
        {
            tracing::warn!(backup_id = id, error = %error, "backup metadata deleted but remote S3 removal failed");
        }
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
