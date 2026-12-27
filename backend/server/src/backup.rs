//! 整站逻辑备份：一致性数据库导出、媒体复制、Manifest 与原子 ZIP 归档。
use std::{io::Read, path::Path};

use aries_core::{
    backups::{BackupCompletion, BackupError, BackupRemoteStatus, BackupStatus, BackupTrigger},
    jobs::{BackgroundJob, JobKind, NewBackgroundJob},
    settings::{BackupSettings, SettingGroup},
};
use include_dir::{Dir, include_dir};
use sha2::{Digest, Sha256};
use sqlx::{Postgres, Transaction};
use time::{Duration, OffsetDateTime};

use crate::state::AppState;

static MIGRATIONS: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/../../migrations");

#[derive(Debug, serde::Serialize)]
struct TableManifest {
    name: String,
    row_count: u64,
    columns: Vec<ColumnManifest>,
}

#[derive(Debug, serde::Serialize)]
struct ColumnManifest {
    name: String,
    data_type: String,
}

#[derive(Debug, serde::Serialize)]
struct FileManifest {
    path: String,
    size_bytes: u64,
    sha256: String,
}

/// 读取备份设置分组；缺失或损坏时回退安全默认值（关闭定时与 S3）。
pub async fn load_backup_settings(state: &AppState) -> BackupSettings {
    match state.settings.get_group(SettingGroup::Backup).await {
        Ok(record) => serde_json::from_value(record.payload).unwrap_or_default(),
        Err(error) => {
            tracing::debug!(error = %error, "backup settings unavailable; using defaults");
            BackupSettings::default()
        }
    }
}

/// 纯函数调度判定：判断当前时刻是否应触发一次定时备份。
///
/// - 间隔 `< 24h`：距离上次定时备份 ≥ `interval`（或从未运行过）即触发。
/// - 间隔 `≥ 24h`：在目标 UTC 小时触发且距离上次 ≥ `interval - 1h`（避免同一小时重复）；
///   若错过目标窗口导致距上次 ≥ `interval + 1h`，自动补跑一次。
pub fn is_scheduled_backup_due(
    settings: &BackupSettings,
    last_scheduled: Option<OffsetDateTime>,
    now: OffsetDateTime,
) -> bool {
    if !settings.schedule_enabled {
        return false;
    }
    let interval = i64::from(settings.schedule_interval_hours.max(1));
    if interval < 24 {
        return last_scheduled.is_none_or(|last| now - last >= Duration::hours(interval));
    }
    let Some(last) = last_scheduled else {
        return now.hour() == settings.schedule_hour_utc;
    };
    let elapsed = now - last;
    (elapsed >= Duration::hours(interval - 1) && now.hour() == settings.schedule_hour_utc)
        || elapsed >= Duration::hours(interval + 1)
}

/// 检查并在到期时创建定时备份任务（由 Worker 周期调用）。
pub async fn trigger_scheduled_backup_if_due(state: &AppState) {
    let settings = load_backup_settings(state).await;
    if !settings.schedule_enabled {
        return;
    }
    let now = OffsetDateTime::now_utc();
    let last = match state.backups.last_scheduled_started_at().await {
        Ok(last) => last,
        Err(error) => {
            tracing::error!(error = %error, "failed to read last scheduled backup timestamp");
            return;
        }
    };
    if !is_scheduled_backup_due(&settings, last, now) {
        return;
    }
    match state.backups.create(None, BackupTrigger::Scheduled).await {
        Ok(backup) => {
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
                    .fail(backup.id, "Failed to enqueue scheduled backup job")
                    .await;
                tracing::error!(backup_id = backup.id, error = %error, "failed to enqueue scheduled backup");
                return;
            }
            let _ = state
                .auth
                .write_audit(aries_core::auth::AuditEvent {
                    actor_user_id: None,
                    action: "backup.scheduled_created".to_owned(),
                    target_type: "site_backup".to_owned(),
                    target_id: Some(backup.id.to_string()),
                    metadata: serde_json::json!({ "interval_hours": settings.schedule_interval_hours }),
                })
                .await;
            tracing::info!(backup_id = backup.id, "scheduled site backup enqueued");
        }
        Err(BackupError::AlreadyRunning) => {
            tracing::info!("scheduled site backup skipped: another backup is running");
        }
        Err(error) => {
            tracing::error!(error = %error, "failed to create scheduled site backup record");
        }
    }
}

/// 将指定本地 Ready 备份同步至配置的 S3 远端存储；失败时记录错误并触发告警 Webhook。
pub async fn sync_backup_to_remote(
    state: &AppState,
    backup_id: i64,
    file_name: &str,
) -> Result<String, String> {
    let settings = load_backup_settings(state).await;
    if !settings.s3_enabled {
        return Err("S3 offsite backup sync is disabled".to_owned());
    }
    let Some(target) = settings.s3_target() else {
        let msg = "S3 offsite backup configuration is incomplete".to_owned();
        let _ = state
            .backups
            .update_remote_sync(backup_id, BackupRemoteStatus::Failed, None, Some(&msg))
            .await;
        return Err(msg);
    };
    let remote_key = settings.remote_key_for(file_name);
    let local_path = state.config.backup_dir.join(file_name);
    state
        .backups
        .update_remote_sync(
            backup_id,
            BackupRemoteStatus::Pending,
            Some(&remote_key),
            None,
        )
        .await
        .map_err(|error| error.to_string())?;
    match state
        .backup_remote
        .upload_file(&target, &remote_key, &local_path)
        .await
    {
        Ok(()) => {
            state
                .backups
                .update_remote_sync(
                    backup_id,
                    BackupRemoteStatus::Synced,
                    Some(&remote_key),
                    None,
                )
                .await
                .map_err(|error| error.to_string())?;
            tracing::info!(backup_id, remote_key = %remote_key, "site backup synced to S3");
            Ok(remote_key)
        }
        Err(error) => {
            let msg = error.to_string();
            let _ = state
                .backups
                .update_remote_sync(
                    backup_id,
                    BackupRemoteStatus::Failed,
                    Some(&remote_key),
                    Some(&msg),
                )
                .await;
            crate::http::webhooks::enqueue_event(
                state,
                "backup.remote_sync_failed",
                serde_json::json!({
                    "title": "整站备份 S3 同步失败",
                    "summary": format!("备份 #{backup_id}（{file_name}）同步到远端失败"),
                    "backup_id": backup_id,
                }),
            )
            .await;
            tracing::error!(backup_id, error = %msg, "site backup S3 sync failed");
            Err(msg)
        }
    }
}

/// 执行一个备份 Job；所有失败都清理临时文件并写 Failed 状态。
pub async fn run_backup(state: &AppState, job: &BackgroundJob) -> Result<(), String> {
    let backup_id = job
        .payload
        .get("backup_id")
        .and_then(|value| value.as_i64())
        .ok_or_else(|| "backup job payload missing backup_id".to_owned())?;
    let Some(backup) = state
        .backups
        .find(backup_id)
        .await
        .map_err(|error| error.to_string())?
    else {
        return Err("backup record not found".to_owned());
    };
    let result = export(state, backup_id, &backup.file_name).await;
    match result {
        Ok(completion) => {
            state
                .backups
                .complete(backup_id, completion)
                .await
                .map_err(|error| error.to_string())?;
            let settings = load_backup_settings(state).await;
            // S3 远端同步失败不得回滚或污染本地 Ready 备份，可在管理端单独重试。
            if settings.s3_enabled {
                let _ = sync_backup_to_remote(state, backup_id, &backup.file_name).await;
            }
            enforce_retention(state, &settings).await;
            Ok(())
        }
        Err(error) => {
            tracing::error!(backup_id, error = %error, "site backup attempt failed");
            // 非终态重试期间保留 Running，成功后才允许写 Ready；最后一次失败才落 Failed。
            if job.attempts + 1 >= job.max_attempts {
                state
                    .backups
                    .fail(backup_id, "Backup generation failed; see server logs")
                    .await
                    .map_err(|error| error.to_string())?;
            }
            Err(error)
        }
    }
}

async fn export(
    state: &AppState,
    backup_id: i64,
    file_name: &str,
) -> Result<BackupCompletion, String> {
    let root = &state.config.backup_dir;
    let work = root.join(format!(".backup-{backup_id}-working"));
    let final_path = root.join(file_name);
    let temporary_path = root.join(format!(".{file_name}.tmp"));
    tokio::fs::create_dir_all(&work).await.map_err(io_error)?;
    let result = export_contents(state, &work).await;
    let completion = match result {
        Ok((tables, media_count, created_at)) => {
            let work_clone = work.clone();
            let temporary_clone = temporary_path.clone();
            let final_clone = final_path.clone();
            tokio::task::spawn_blocking(move || {
                finalize_archive(
                    &work_clone,
                    &temporary_clone,
                    &final_clone,
                    tables,
                    media_count,
                    created_at,
                )
            })
            .await
            .map_err(|error| error.to_string())?
        }
        Err(error) => Err(error),
    };
    if completion.is_err() {
        let _ = tokio::fs::remove_dir_all(&work).await;
        let _ = tokio::fs::remove_file(&temporary_path).await;
    }
    completion
}

async fn export_contents(
    state: &AppState,
    work: &Path,
) -> Result<(Vec<TableManifest>, usize, time::OffsetDateTime), String> {
    let created_at = time::OffsetDateTime::now_utc();
    let mut tx = state
        .database
        .begin()
        .await
        .map_err(|error| error.to_string())?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await
        .map_err(|error| error.to_string())?;
    let schema = sqlx::query_scalar::<_, String>("SELECT current_schema()")
        .fetch_one(&mut *tx)
        .await
        .map_err(|error| error.to_string())?;
    let table_names = sqlx::query_scalar::<_, String>(
        "SELECT table_name FROM information_schema.tables
         WHERE table_schema = current_schema() AND table_type = 'BASE TABLE' ORDER BY table_name",
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(|error| error.to_string())?;
    let database_dir = work.join("database");
    tokio::fs::create_dir_all(&database_dir)
        .await
        .map_err(io_error)?;
    let mut tables = Vec::new();
    for table in table_names {
        validate_identifier(&table)?;
        let columns = sqlx::query_as::<_, (String, String)>(
            "SELECT column_name, data_type FROM information_schema.columns
             WHERE table_schema = current_schema() AND table_name = $1 ORDER BY ordinal_position",
        )
        .bind(&table)
        .fetch_all(&mut *tx)
        .await
        .map_err(|error| error.to_string())?
        .into_iter()
        .map(|(name, data_type)| ColumnManifest { name, data_type })
        .collect();
        let row_count = export_table(&mut tx, &schema, &table, &database_dir).await?;
        tables.push(TableManifest {
            name: table,
            row_count,
            columns,
        });
    }
    let media_rows = sqlx::query_as::<_, (String,)>(
        "SELECT object_key FROM media_assets WHERE deleted_at IS NULL ORDER BY id",
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(|error| error.to_string())?;
    let media_dir = work.join("media");
    tokio::fs::create_dir_all(&media_dir)
        .await
        .map_err(io_error)?;
    for (object_key,) in &media_rows {
        let bytes = state
            .storage
            .get(object_key)
            .await
            .map_err(|error| error.to_string())?
            .ok_or_else(|| "media object disappeared during backup".to_owned())?;
        if Path::new(object_key)
            .components()
            .any(|part| !matches!(part, std::path::Component::Normal(_)))
        {
            return Err("media object key is not a safe relative path".to_owned());
        }
        let target = media_dir.join(object_key);
        if let Some(parent) = target.parent() {
            tokio::fs::create_dir_all(parent).await.map_err(io_error)?;
        }
        tokio::fs::write(target, bytes).await.map_err(io_error)?;
    }
    tx.commit().await.map_err(|error| error.to_string())?;

    let migrations_dir = work.join("migrations");
    tokio::fs::create_dir_all(&migrations_dir)
        .await
        .map_err(io_error)?;
    for file in MIGRATIONS.files() {
        let Some(name) = file.path().file_name() else {
            continue;
        };
        tokio::fs::write(migrations_dir.join(name), file.contents())
            .await
            .map_err(io_error)?;
    }
    Ok((tables, media_rows.len(), created_at))
}

async fn export_table(
    tx: &mut Transaction<'_, Postgres>,
    schema: &str,
    table: &str,
    directory: &Path,
) -> Result<u64, String> {
    validate_identifier(schema)?;
    let query = format!(
        "DECLARE backup_cursor NO SCROLL CURSOR FOR SELECT to_jsonb(row) FROM \"{}\".\"{}\" AS row",
        schema.replace('"', "\"\""),
        table.replace('"', "\"\""),
    );
    sqlx::query(sqlx::AssertSqlSafe(query))
        .execute(&mut **tx)
        .await
        .map_err(|error| error.to_string())?;
    let path = directory.join(format!("{table}.json"));
    let mut file = tokio::fs::File::create(path).await.map_err(io_error)?;
    tokio::io::AsyncWriteExt::write_all(&mut file, b"[")
        .await
        .map_err(io_error)?;
    let mut count = 0_u64;
    loop {
        // 游标批次是编译期固定值，SQL 使用静态文本。
        let rows = sqlx::query_scalar::<_, serde_json::Value>("FETCH 500 FROM backup_cursor")
            .fetch_all(&mut **tx)
            .await
            .map_err(|error| error.to_string())?;
        if rows.is_empty() {
            break;
        }
        for row in rows {
            if count > 0 {
                tokio::io::AsyncWriteExt::write_all(&mut file, b",")
                    .await
                    .map_err(io_error)?;
            }
            let bytes = serde_json::to_vec(&row).map_err(|error| error.to_string())?;
            tokio::io::AsyncWriteExt::write_all(&mut file, &bytes)
                .await
                .map_err(io_error)?;
            count += 1;
        }
    }
    tokio::io::AsyncWriteExt::write_all(&mut file, b"]")
        .await
        .map_err(io_error)?;
    file.sync_all().await.map_err(io_error)?;
    sqlx::query("CLOSE backup_cursor")
        .execute(&mut **tx)
        .await
        .map_err(|error| error.to_string())?;
    Ok(count)
}

fn finalize_archive(
    work: &Path,
    temporary: &Path,
    final_path: &Path,
    tables: Vec<TableManifest>,
    media_count: usize,
    created_at: time::OffsetDateTime,
) -> Result<BackupCompletion, String> {
    let mut files = Vec::new();
    collect_files(work, work, &mut files)?;
    files.sort_by(|left, right| left.path.cmp(&right.path));
    let table_count = tables.len();
    let manifest = serde_json::json!({
        "format_version": 1, "application": "aries-next", "created_at": created_at,
        "contains_sensitive_configuration": true, "tables": tables,
        "table_count": table_count, "media_count": media_count, "files": files,
    });
    std::fs::write(
        work.join("manifest.json"),
        serde_json::to_vec_pretty(&manifest).map_err(|error| error.to_string())?,
    )
    .map_err(io_error)?;
    let mut all_files = Vec::new();
    collect_files(work, work, &mut all_files)?;
    all_files.sort_by(|left, right| left.path.cmp(&right.path));
    let file = std::fs::File::create(temporary).map_err(io_error)?;
    let mut zip = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for entry in all_files {
        zip.start_file(&entry.path, options)
            .map_err(|error| error.to_string())?;
        let mut source = std::fs::File::open(work.join(&entry.path)).map_err(io_error)?;
        std::io::copy(&mut source, &mut zip).map_err(io_error)?;
    }
    zip.finish().map_err(|error| error.to_string())?;
    std::fs::rename(temporary, final_path).map_err(io_error)?;
    let sha256 = hash_file(final_path)?;
    let size_bytes = std::fs::metadata(final_path).map_err(io_error)?.len();
    std::fs::remove_dir_all(work).map_err(io_error)?;
    Ok(BackupCompletion {
        size_bytes: i64::try_from(size_bytes).map_err(|error| error.to_string())?,
        sha256,
        table_count: i32::try_from(table_count).map_err(|error| error.to_string())?,
        media_count: i32::try_from(media_count).map_err(|error| error.to_string())?,
    })
}

fn collect_files(
    root: &Path,
    directory: &Path,
    output: &mut Vec<FileManifest>,
) -> Result<(), String> {
    for entry in std::fs::read_dir(directory).map_err(io_error)? {
        let entry = entry.map_err(io_error)?;
        let path = entry.path();
        if path.is_dir() {
            collect_files(root, &path, output)?;
        } else {
            let relative = path
                .strip_prefix(root)
                .map_err(|error| error.to_string())?
                .to_string_lossy()
                .replace('\\', "/");
            output.push(FileManifest {
                size_bytes: entry.metadata().map_err(io_error)?.len(),
                sha256: hash_file(&path)?,
                path: relative,
            });
        }
    }
    Ok(())
}

fn hash_file(path: &Path) -> Result<String, String> {
    let mut file = std::fs::File::open(path).map_err(io_error)?;
    let mut hash = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let count = file.read(&mut buffer).map_err(io_error)?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    Ok(hash
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

fn validate_identifier(value: &str) -> Result<(), String> {
    let valid = value
        .chars()
        .next()
        .is_some_and(|c| c == '_' || c.is_ascii_alphabetic())
        && value.chars().all(|c| c == '_' || c.is_ascii_alphanumeric());
    if valid {
        Ok(())
    } else {
        Err("database identifier is invalid".to_owned())
    }
}

fn io_error(error: std::io::Error) -> String {
    error.to_string()
}

async fn enforce_retention(state: &AppState, settings: &BackupSettings) {
    let Ok(mut backups) = state.backups.list().await else {
        return;
    };
    backups.retain(|backup| backup.status == BackupStatus::Ready);
    let local_keep = settings.retention_count.max(1) as usize;
    let remote_keep = settings.s3_retention_count.max(1) as usize;
    let target = settings.s3_target();

    // 远端保留策略：仅保留最新的 s3_retention_count 份已同步远端对象。
    if let Some(target) = target.as_ref() {
        let mut synced_seen = 0_usize;
        for backup in &backups {
            if backup.remote_status == BackupRemoteStatus::Synced
                && let Some(key) = backup.remote_key.as_deref()
            {
                synced_seen += 1;
                if synced_seen > remote_keep {
                    match state.backup_remote.delete_object(target, key).await {
                        Ok(()) => {
                            let _ = state
                                .backups
                                .update_remote_sync(backup.id, BackupRemoteStatus::None, None, None)
                                .await;
                        }
                        Err(error) => {
                            tracing::warn!(backup_id = backup.id, error = %error, "failed to prune remote backup object");
                        }
                    }
                }
            }
        }
    }

    // 本地保留策略：超过 local_keep 的旧备份清理本地文件与元数据；若远端对象已同步且也超出保留期则一并删远端。
    for (index, backup) in backups.into_iter().enumerate() {
        if index < local_keep {
            continue;
        }
        if state.backups.delete(backup.id).await.is_ok() {
            let path = state.config.backup_dir.join(&backup.file_name);
            if let Err(error) = tokio::fs::remove_file(path).await
                && error.kind() != std::io::ErrorKind::NotFound
            {
                tracing::warn!(backup_id = backup.id, error = %error, "failed to remove retained backup file");
            }
            if let Some(target) = target.as_ref()
                && let Some(key) = backup.remote_key.as_deref()
                && backup.remote_status == BackupRemoteStatus::Synced
                && index >= remote_keep
                && let Err(error) = state.backup_remote.delete_object(target, key).await
            {
                tracing::warn!(backup_id = backup.id, error = %error, "failed to remove remote backup object during local prune");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::datetime;

    #[test]
    fn identifiers_are_limited_to_simple_postgres_names() {
        assert!(validate_identifier("articles").is_ok());
        assert!(validate_identifier("_sqlx_migrations").is_ok());
        assert!(validate_identifier("articles; DROP TABLE users").is_err());
        assert!(validate_identifier("").is_err());
    }

    #[test]
    fn scheduled_backup_respects_enabled_flag_and_hourly_interval() {
        let now = datetime!(2026-12-27 10:00 UTC);
        let disabled = BackupSettings::default();
        assert!(!is_scheduled_backup_due(&disabled, None, now));

        let hourly = BackupSettings {
            schedule_enabled: true,
            schedule_interval_hours: 6,
            ..BackupSettings::default()
        };
        assert!(is_scheduled_backup_due(&hourly, None, now));
        assert!(!is_scheduled_backup_due(
            &hourly,
            Some(now - Duration::hours(5)),
            now
        ));
        assert!(is_scheduled_backup_due(
            &hourly,
            Some(now - Duration::hours(6)),
            now
        ));
    }

    #[test]
    fn scheduled_backup_daily_triggers_at_target_hour_and_catches_up() {
        let daily = BackupSettings {
            schedule_enabled: true,
            schedule_interval_hours: 24,
            schedule_hour_utc: 2,
            ..BackupSettings::default()
        };
        let wrong_hour = datetime!(2026-12-27 05:00 UTC);
        let target_hour = datetime!(2026-12-27 02:15 UTC);
        assert!(!is_scheduled_backup_due(&daily, None, wrong_hour));
        assert!(is_scheduled_backup_due(&daily, None, target_hour));
        // 同一小时内不重复触发。
        assert!(!is_scheduled_backup_due(
            &daily,
            Some(datetime!(2026-12-27 02:01 UTC)),
            target_hour
        ));
        // 次日目标小时触发。
        assert!(is_scheduled_backup_due(
            &daily,
            Some(datetime!(2026-12-26 02:05 UTC)),
            target_hour
        ));
        // 停机错过窗口超过 interval + 1h 后自动补跑。
        assert!(is_scheduled_backup_due(
            &daily,
            Some(datetime!(2026-12-25 20:00 UTC)),
            datetime!(2026-12-27 05:00 UTC)
        ));
    }
}
