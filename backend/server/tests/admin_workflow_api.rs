//! 第一批工作流 Contract：预检、SEO、全局搜索、任务脱敏与历史 Slug 解析。
mod common;

use anyhow::{Context, ensure};
use axum::http::StatusCode;
use common::TestApp;

async fn create_workflow_article(app: &TestApp, cookie: &str) -> anyhow::Result<serde_json::Value> {
    let response = app
        .admin_post(
            "/api/admin/articles",
            serde_json::json!({
                "title": "Workflow Search Post",
                "slug": "workflow-old",
                "summary": "用于工作流集成验证的摘要",
                "markdown_source": "# 正文\n\n[缺失链接](/articles/not-published)",
                "seo_title": "自定义 SEO 标题",
                "seo_description": "自定义 SEO 描述",
                "canonical_url": "https://example.com/custom-canonical",
                "noindex": true
            }),
            Some(cookie),
        )
        .await?;
    ensure!(response.status == StatusCode::CREATED, "{}", response.body);
    Ok(response.body)
}

#[tokio::test]
async fn workflow_preflight_search_jobs_and_slug_redirects() -> anyhow::Result<()> {
    let Some(app) = common::maybe_app().await? else {
        return Ok(());
    };
    let scenario = async {
        let cookie = app.bootstrap_owner().await?;
        let invalid = app.admin_post(
            "/api/admin/articles/preflight",
            serde_json::json!({
                "article_id": null, "title": "检查", "slug": "workflow-old",
                "markdown_source": "正文", "canonical_url": "javascript:alert(1)"
            }),
            Some(&cookie),
        ).await?;
        ensure!(invalid.status == StatusCode::OK, "{}", invalid.body);
        ensure!(invalid.body["status"] == "blocked");
        ensure!(invalid.body["issues"].as_array().is_some_and(|issues| issues.iter().any(|issue| issue["code"] == "CANONICAL_INVALID")));

        let created = create_workflow_article(&app, &cookie).await?;
        ensure!(created["seo_title"] == "自定义 SEO 标题");
        ensure!(created["noindex"] == true);
        let id = created["id"].as_i64().context("missing article id")?;
        let published = app.admin_patch(
            &format!("/api/admin/articles/{id}/status"),
            serde_json::json!({ "command": "publish", "expected_version": 1 }),
            &cookie,
        ).await?;
        ensure!(published.status == StatusCode::OK, "{}", published.body);

        let detail = app.get("/api/public/articles/workflow-old").await?;
        ensure!(detail.status == StatusCode::OK, "{}", detail.body);
        ensure!(detail.body["canonical_url"] == "https://example.com/custom-canonical");
        ensure!(detail.body["noindex"] == true);
        ensure!(detail.body.get("markdown_source").is_none());

        let search = app.admin_get("/api/admin/search?q=Workflow%20Search&limit=20", &cookie).await?;
        ensure!(search.status == StatusCode::OK, "{}", search.body);
        ensure!(search.body["items"].as_array().is_some_and(|items| items.iter().any(|item| item["id"] == id && item["resource_type"] == "article")));

        let jobs = app.admin_get("/api/admin/jobs?page=1&page_size=20", &cookie).await?;
        ensure!(jobs.status == StatusCode::OK, "{}", jobs.body);
        ensure!(jobs.body["items"].as_array().is_some_and(|items| items.iter().all(|item| item.get("payload").is_none() && item.get("last_error").is_none())));

        for (version, slug) in [(2, "workflow-middle"), (3, "workflow-current")] {
            let updated = app.admin_put(
                &format!("/api/admin/articles/{id}"),
                serde_json::json!({
                    "title": "Workflow Search Post", "slug": slug,
                    "summary": "用于工作流集成验证的摘要", "markdown_source": "# 正文",
                    "seo_title": "自定义 SEO 标题", "seo_description": "自定义 SEO 描述",
                    "canonical_url": "https://example.com/custom-canonical", "noindex": true,
                    "expected_version": version
                }),
                &cookie,
            ).await?;
            ensure!(updated.status == StatusCode::OK, "{}", updated.body);
        }
        for old_slug in ["workflow-old", "workflow-middle"] {
            let redirect = app.get(&format!("/api/public/article-redirects/{old_slug}")).await?;
            ensure!(redirect.status == StatusCode::OK, "{}", redirect.body);
            ensure!(redirect.body["target_path"] == "/articles/workflow-current");
        }
        let reused = app.admin_post(
            "/api/admin/articles",
            serde_json::json!({ "title": "占用历史链接", "slug": "workflow-old", "markdown_source": "正文" }),
            Some(&cookie),
        ).await?;
        ensure!(reused.status == StatusCode::CONFLICT, "{}", reused.body);
        Ok(())
    }.await;
    let cleanup = app.cleanup().await;
    scenario?;
    cleanup
}
