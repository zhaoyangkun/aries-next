//! Owner 整站备份 Contract：ZIP、媒体、Manifest、Hash、下载与删除。
mod common;

use anyhow::{Context, ensure};
use axum::http::{StatusCode, header};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use sha2::{Digest, Sha256};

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
