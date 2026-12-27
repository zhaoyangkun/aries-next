//! Owner 整站备份 Contract：ZIP、媒体、Manifest、Hash、下载、删除、定时触发与 S3 异地同步。
mod common;

use std::{
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use anyhow::{Context, ensure};
use aries_core::{
    backups::{BackupRemoteClient, BackupRemoteError},
    settings::BackupS3Target,
};
use async_trait::async_trait;
use axum::http::{StatusCode, header};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use sha2::{Digest, Sha256};

#[derive(Default)]
struct RecordingBackupRemote {
    fail_uploads: AtomicBool,
    uploads: Mutex<Vec<String>>,
    deletes: Mutex<Vec<String>>,
    tests: Mutex<usize>,
}

#[async_trait]
impl BackupRemoteClient for RecordingBackupRemote {
    async fn upload_file(
        &self,
        _target: &BackupS3Target,
        remote_key: &str,
        local_path: &Path,
    ) -> Result<(), BackupRemoteError> {
        ensure_exists(local_path)?;
        if self.fail_uploads.load(Ordering::SeqCst) {
            return Err(BackupRemoteError::Unavailable(
                "simulated S3 outage".to_owned(),
            ));
        }
        self.uploads.lock().unwrap().push(remote_key.to_owned());
        Ok(())
    }

    async fn delete_object(
        &self,
        _target: &BackupS3Target,
        remote_key: &str,
    ) -> Result<(), BackupRemoteError> {
        self.deletes.lock().unwrap().push(remote_key.to_owned());
        Ok(())
    }

    async fn test_connection(&self, _target: &BackupS3Target) -> Result<(), BackupRemoteError> {
        *self.tests.lock().unwrap() += 1;
        Ok(())
    }
}

fn ensure_exists(path: &Path) -> Result<(), BackupRemoteError> {
    if path.is_file() {
        Ok(())
    } else {
        Err(BackupRemoteError::Unavailable(
            "local backup file missing".to_owned(),
        ))
    }
}

#[tokio::test]
async fn owner_can_create_download_and_delete_complete_backup() -> anyhow::Result<()> {
    let Some(app) = common::maybe_app().await? else {
        return Ok(());
    };
    let scenario = async {
        let cookie = app.bootstrap_owner().await?;
        let png = STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=")?;
        let uploaded = app.admin_post_multipart(
            "/api/admin/media",
            vec![common::MultipartFile::new("pixel.png", "image/png", png)],
            &cookie,
        ).await?;
        ensure!(uploaded.status == StatusCode::CREATED, "{}", uploaded.body);
        let object_key = uploaded.body[0]["object_key"].as_str().context("missing object key")?.to_owned();

        let created = app.admin_post("/api/admin/backups", serde_json::json!({}), Some(&cookie)).await?;
        ensure!(created.status == StatusCode::ACCEPTED, "{}", created.body);
        let backup_id = created.body["id"].as_i64().context("missing backup id")?;
        let running = app.admin_post("/api/admin/backups", serde_json::json!({}), Some(&cookie)).await?;
        ensure!(running.status == StatusCode::CONFLICT, "{}", running.body);
        aries_server::worker::run_pending_jobs(&app.state).await;

        let list = app.admin_get("/api/admin/backups", &cookie).await?;
        ensure!(list.status == StatusCode::OK, "{}", list.body);
        let backup = &list.body[0];
        ensure!(backup["status"] == "ready", "{}", backup);
        ensure!(backup["trigger_source"] == "manual", "{}", backup);
        ensure!(backup["remote_status"] == "none", "{}", backup);
        ensure!(backup["table_count"].as_i64().is_some_and(|count| count > 10));
        ensure!(backup["media_count"] == 1);
        ensure!(backup.get("path").is_none());
        let file_name = backup["file_name"].as_str().context("missing file name")?;
        let path = app.state.config.backup_dir.join(file_name);
        let expected = tokio::fs::read(&path).await?;
        let expected_hash = Sha256::digest(&expected)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        ensure!(backup["sha256"].as_str() == Some(expected_hash.as_str()));

        let downloaded = app.admin_get_raw(&format!("/api/admin/backups/{backup_id}/download"), &cookie).await?;
        ensure!(downloaded.status == StatusCode::OK);
        ensure!(downloaded.headers.get(header::CACHE_CONTROL).is_some_and(|value| value == "no-store"));
        ensure!(downloaded.bytes.as_ref() == expected);
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(expected))?;
        let manifest = archive.by_name("manifest.json")?;
        let manifest: serde_json::Value = serde_json::from_reader(manifest)?;
        ensure!(manifest["format_version"] == 1);
        ensure!(manifest["contains_sensitive_configuration"] == true);
        ensure!(manifest["files"].as_array().is_some_and(|files| files.len() > 10));
        drop(manifest);
        for entry in ["database/articles.json", "migrations/202608010001_initial_content.sql", &format!("media/{object_key}")] {
            ensure!(archive.by_name(entry).is_ok(), "missing archive entry {entry}");
        }

        let deleted = app.admin_delete(&format!("/api/admin/backups/{backup_id}"), &cookie).await?;
        ensure!(deleted.status == StatusCode::NO_CONTENT, "{}", deleted.body);
        ensure!(!path.exists());
        Ok(())
    }.await;
    let cleanup = app.cleanup().await;
    scenario?;
    cleanup
}

#[tokio::test]
async fn backup_s3_sync_failure_isolation_retry_and_schedule() -> anyhow::Result<()> {
    let remote = Arc::new(RecordingBackupRemote::default());
    let Some(app) = common::maybe_app_with_backup_remote(remote.clone()).await? else {
        return Ok(());
    };
    let scenario = async {
        let cookie = app.bootstrap_owner().await?;

        // 配置定时备份与 S3 异地同步，验证 s3_secret_key 为 write-only。
        let current = app.admin_get("/api/admin/settings/backup", &cookie).await?;
        ensure!(current.status == StatusCode::OK, "{}", current.body);
        let version = current.body["version"].as_i64().context("version")?;
        let saved = app
            .admin_put(
                "/api/admin/settings/backup",
                serde_json::json!({
                    "expected_version": version,
                    "settings": {
                        "schedule_enabled": true,
                        "schedule_interval_hours": 1,
                        "retention_count": 5,
                        "s3_enabled": true,
                        "s3_endpoint": "https://r2.example.com",
                        "s3_bucket": "blog-backups",
                        "s3_region": "auto",
                        "s3_prefix": "prod/aries",
                        "s3_access_key": "test-ak",
                        "s3_secret_key": "super-secret-sk",
                        "s3_path_style": true,
                        "s3_retention_count": 10
                    }
                }),
                &cookie,
            )
            .await?;
        ensure!(saved.status == StatusCode::OK, "{}", saved.body);
        ensure!(saved.body["settings"]["s3_secret_key_set"] == true);
        ensure!(saved.body["settings"].get("s3_secret_key").is_none());

        let tested = app
            .admin_post(
                "/api/admin/backups/s3/test",
                serde_json::json!({}),
                Some(&cookie),
            )
            .await?;
        ensure!(tested.status == StatusCode::OK, "{}", tested.body);
        ensure!(*remote.tests.lock().unwrap() == 1);

        // 模拟 S3 故障：本地备份仍须 Ready，远端标记 failed，之后手动重试成功。
        remote.fail_uploads.store(true, Ordering::SeqCst);
        let created = app
            .admin_post("/api/admin/backups", serde_json::json!({}), Some(&cookie))
            .await?;
        ensure!(created.status == StatusCode::ACCEPTED, "{}", created.body);
        let backup_id = created.body["id"].as_i64().context("backup id")?;
        aries_server::worker::run_pending_jobs(&app.state).await;

        let list = app.admin_get("/api/admin/backups", &cookie).await?;
        let item = &list.body[0];
        ensure!(item["status"] == "ready", "{}", item);
        ensure!(item["remote_status"] == "failed", "{}", item);
        ensure!(
            item["remote_error"]
                .as_str()
                .is_some_and(|s| s.contains("simulated S3 outage"))
        );

        // 恢复 S3 并手动重试同步。
        remote.fail_uploads.store(false, Ordering::SeqCst);
        let synced = app
            .admin_post(
                &format!("/api/admin/backups/{backup_id}/sync"),
                serde_json::json!({}),
                Some(&cookie),
            )
            .await?;
        ensure!(synced.status == StatusCode::OK, "{}", synced.body);
        ensure!(synced.body["remote_status"] == "synced", "{}", synced.body);
        ensure!(
            synced.body["remote_key"]
                .as_str()
                .is_some_and(|k| k.starts_with("prod/aries/")),
            "{}",
            synced.body
        );
        ensure!(remote.uploads.lock().unwrap().len() == 1);

        // 触发定时备份：应创建 trigger_source = scheduled，紧接着再调用不得重复触发。
        aries_server::backup::trigger_scheduled_backup_if_due(&app.state).await;
        aries_server::worker::run_pending_jobs(&app.state).await;
        aries_server::backup::trigger_scheduled_backup_if_due(&app.state).await;

        let after_sched = app.admin_get("/api/admin/backups", &cookie).await?;
        let scheduled_count = after_sched
            .body
            .as_array()
            .context("array")?
            .iter()
            .filter(|b| b["trigger_source"] == "scheduled")
            .count();
        ensure!(
            scheduled_count == 1,
            "expected 1 scheduled backup, got {scheduled_count}"
        );
        ensure!(remote.uploads.lock().unwrap().len() == 2);

        // 删除已同步备份时应尽力删除远端对象。
        let del = app
            .admin_delete(&format!("/api/admin/backups/{backup_id}"), &cookie)
            .await?;
        ensure!(del.status == StatusCode::NO_CONTENT, "{}", del.body);
        ensure!(remote.deletes.lock().unwrap().len() == 1);
        Ok(())
    }
    .await;
    let cleanup = app.cleanup().await;
    scenario?;
    cleanup
}
