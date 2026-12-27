//! 媒体自动处理管道集成测试：EXIF 剥离、智能 WebP 转码、WebP 缩略图与清理缓存。
mod common;

use std::io::Cursor;

use anyhow::{Context, ensure};
use axum::http::{StatusCode, header};
use image::{DynamicImage, ImageFormat};

const PNG_SIG: [u8; 8] = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];

fn sample_png(width: u32, height: u32) -> Vec<u8> {
    let mut buf = Vec::new();
    DynamicImage::ImageRgb8(image::RgbImage::from_fn(width, height, |x, y| {
        image::Rgb([(x % 256) as u8, (y % 256) as u8, 64])
    }))
    .write_to(&mut Cursor::new(&mut buf), ImageFormat::Png)
    .expect("encode sample png");
    buf
}

fn inject_png_exif(png: &[u8], data: &[u8]) -> Vec<u8> {
    let insert_at = PNG_SIG.len() + 12 + 13;
    let mut out = Vec::with_capacity(png.len() + data.len() + 12);
    out.extend_from_slice(&png[..insert_at]);
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(b"eXIf");
    out.extend_from_slice(data);
    out.extend_from_slice(&[0, 0, 0, 0]);
    out.extend_from_slice(&png[insert_at..]);
    out
}

#[tokio::test]
async fn media_upload_strips_exif_converts_webp_and_cleans_thumbnail_cache() -> anyhow::Result<()> {
    let Some(app) = common::maybe_app().await? else {
        return Ok(());
    };
    let scenario = async {
        let cookie = app.bootstrap_owner().await?;

        // 1. 默认设置（strip_exif=true, auto_webp=false）：剥离 eXIf 块并保持 PNG 格式。
        let dirty_png = inject_png_exif(&sample_png(64, 64), b"GPSLatitude=31.23");
        let uploaded = app
            .admin_post_multipart(
                "/api/admin/media",
                vec![common::MultipartFile::new(
                    "camera.png",
                    "image/png",
                    dirty_png,
                )],
                &cookie,
            )
            .await?;
        ensure!(uploaded.status == StatusCode::CREATED, "{}", uploaded.body);
        let first_key = uploaded.body[0]["object_key"]
            .as_str()
            .context("object_key")?
            .to_owned();
        ensure!(
            first_key.ends_with(".png"),
            "expected .png, got {first_key}"
        );
        let stored_first = app
            .state
            .storage
            .get(&first_key)
            .await?
            .context("stored file")?;
        ensure!(
            !stored_first.windows(4).any(|w| w == b"eXIf"),
            "eXIf chunk must be stripped on upload"
        );

        // 2. 开启 auto_webp 后上传 PNG：产物自动转为 WebP。
        let current = app.admin_get("/api/admin/settings/media", &cookie).await?;
        ensure!(current.status == StatusCode::OK, "{}", current.body);
        let version = current.body["version"].as_i64().context("version")?;
        let updated = app
            .admin_put(
                "/api/admin/settings/media",
                serde_json::json!({
                    "expected_version": version,
                    "settings": {
                        "strip_exif": true,
                        "auto_webp": true,
                        "jpeg_quality": 85,
                        "max_width": 320,
                        "pregenerate_thumbnails": false,
                        "thumbnail_widths": [480, 768]
                    }
                }),
                &cookie,
            )
            .await?;
        ensure!(updated.status == StatusCode::OK, "{}", updated.body);
        ensure!(updated.body["settings"]["auto_webp"] == true);

        let large_png = sample_png(640, 320);
        let webp_upload = app
            .admin_post_multipart(
                "/api/admin/media",
                vec![common::MultipartFile::new(
                    "diagram.png",
                    "image/png",
                    large_png,
                )],
                &cookie,
            )
            .await?;
        ensure!(
            webp_upload.status == StatusCode::CREATED,
            "{}",
            webp_upload.body
        );
        let webp_asset = &webp_upload.body[0];
        let webp_id = webp_asset["id"].as_i64().context("webp id")?;
        let webp_key = webp_asset["object_key"]
            .as_str()
            .context("webp key")?
            .to_owned();
        ensure!(
            webp_key.ends_with(".webp"),
            "expected .webp, got {webp_key}"
        );
        ensure!(webp_asset["mime"] == "image/webp", "{}", webp_asset);
        ensure!(
            webp_asset["width"] == 320 && webp_asset["height"] == 160,
            "{}",
            webp_asset
        );

        // 3. 请求 ?w=100&format=webp 应返回 WebP 缩略图并落盘缓存。
        let (status, headers, thumb) = app
            .get_raw(&format!(
                "{}/{webp_key}?w=100&format=webp",
                common::MEDIA_PUBLIC_BASE_URL
            ))
            .await?;
        ensure!(status == StatusCode::OK, "expected 200, got {status}");
        ensure!(
            headers
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                == Some("image/webp")
        );
        let decoded = image::load_from_memory(&thumb)?;
        ensure!(decoded.width() == 100 && decoded.height() == 50);

        // 4. 软删除 + media_cleanup 物理清理。
        let del = app
            .admin_delete(&format!("/api/admin/media/{webp_id}"), &cookie)
            .await?;
        ensure!(
            del.status == StatusCode::OK || del.status == StatusCode::NO_CONTENT,
            "{}",
            del.body
        );
        let cache_file = aries_infra::thumbnail::cache_root()
            .join("100-webp")
            .join(format!("{webp_key}.webp"));
        ensure!(
            cache_file.is_file(),
            "expected cached webp thumbnail at {}",
            cache_file.display()
        );
        app.state
            .jobs
            .enqueue(aries_core::jobs::NewBackgroundJob::new(
                aries_core::jobs::JobKind::MediaCleanup,
                serde_json::json!({}),
            ))
            .await?;
        aries_server::worker::run_pending_jobs(&app.state).await;
        ensure!(
            !cache_file.exists(),
            "thumbnail cache file should be cleaned up on purge"
        );
        Ok(())
    }
    .await;
    let cleanup = app.cleanup().await;
    scenario?;
    cleanup
}
