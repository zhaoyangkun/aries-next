//! AI 内链与内容巡检 Contract：候选白名单、原句校验、建议处置和审计。
mod common;

use anyhow::{Context, ensure};
use aries_core::ai::{AiChatRequest, AiProvider, AiSettings, AiStreamEvent, AiUsage};
use axum::http::StatusCode;

struct FakeMaintenanceProvider {
    target_id: i64,
}

#[async_trait::async_trait]
impl AiProvider for FakeMaintenanceProvider {
    async fn chat(
        &self,
        _settings: &AiSettings,
        request: AiChatRequest,
    ) -> Result<(String, Option<AiUsage>), aries_core::ai::AiError> {
        let system = request
            .messages
            .first()
            .map(|message| &message.content)
            .cloned()
            .unwrap_or_default();
        let text = if system.contains("内链") {
            serde_json::json!([
                { "source_excerpt": "正文 Rust", "suggested_anchor": "Rust", "target_article_id": self.target_id, "reason": "主题相关" },
                { "source_excerpt": "伪造原句", "suggested_anchor": "伪造", "target_article_id": self.target_id, "reason": "不应入库" },
                { "source_excerpt": "正文 Rust", "suggested_anchor": "Rust", "target_article_id": 99999, "reason": "不应入库" }
            ]).to_string()
        } else {
            serde_json::json!([{ "source_excerpt": "正文 Rust", "message": "内容可能需要更新", "reason": "语义巡检" }]).to_string()
        };
        Ok((
            text,
            Some(AiUsage {
                prompt_tokens: Some(20),
                completion_tokens: Some(10),
            }),
        ))
    }

    async fn chat_stream(
        &self,
        _settings: &AiSettings,
        _request: AiChatRequest,
        sender: tokio::sync::mpsc::Sender<AiStreamEvent>,
    ) -> Result<(), aries_core::ai::AiError> {
        sender
            .send(AiStreamEvent::Done)
            .await
            .map_err(|_| aries_core::ai::AiError::ProviderFailed)
    }

    async fn embed(
        &self,
        _settings: &AiSettings,
        texts: &[String],
    ) -> Result<Vec<Vec<f32>>, aries_core::ai::AiError> {
        Ok(texts.iter().map(|_| vec![]).collect())
    }

    async fn list_models(
        &self,
        _settings: &AiSettings,
    ) -> Result<Vec<String>, aries_core::ai::AiError> {
        Ok(vec!["fake".to_owned()])
    }
}

async fn create(
    app: &common::TestApp,
    cookie: &str,
    title: &str,
    slug: &str,
    content: &str,
) -> anyhow::Result<serde_json::Value> {
    let response = app
        .admin_post(
            "/api/admin/articles",
            serde_json::json!({
                "title": title, "slug": slug, "markdown_source": content
            }),
            Some(cookie),
        )
        .await?;
    ensure!(response.status == StatusCode::CREATED, "{}", response.body);
    Ok(response.body)
}

#[tokio::test]
async fn ai_internal_links_and_content_audit_require_valid_evidence() -> anyhow::Result<()> {
    let target_id = 1;
    let provider = std::sync::Arc::new(FakeMaintenanceProvider { target_id });
    let Some(app) = common::maybe_app_with_ai(Some(provider)).await? else {
        return Ok(());
    };
    let scenario = async {
        let cookie = app.bootstrap_owner().await?;
        create(&app, &cookie, "Target", "target", "# Target").await?;
        let source = create(&app, &cookie, "Source", "source", "正文 Rust\n\n![ ](image.png)\n\n[坏链](/articles/missing)").await?;
        let source_id = source["id"].as_i64().context("missing source id")?;
        let published = app.admin_patch("/api/admin/articles/1/status", serde_json::json!({
            "command": "publish", "expected_version": 1
        }), &cookie).await?;
        ensure!(published.status == StatusCode::OK, "{}", published.body);
        let ai = app.state.settings.get_group(aries_core::settings::SettingGroup::Ai).await?;
        app.state.settings.update_group(aries_core::settings::SettingGroup::Ai, aries_core::settings::SettingGroupUpdate {
            payload: serde_json::json!({
                "enabled": true, "base_url": "https://ai.example.com/v1", "model": "fake", "api_key": "test-only",
                "features": { "editor_internal_links": true, "content_audit": true }
            }),
            expected_version: ai.version, updated_by: 1,
        }).await?;

        let job = app.admin_post(&format!("/api/admin/articles/{source_id}/internal-links"), serde_json::json!({}), Some(&cookie)).await?;
        ensure!(job.status == StatusCode::ACCEPTED, "{}", job.body);
        aries_server::worker::run_pending_jobs(&app.state).await;
        let suggestions = app.admin_get(&format!("/api/admin/articles/{source_id}/suggestions?kind=internal_link"), &cookie).await?;
        ensure!(suggestions.status == StatusCode::OK, "{}", suggestions.body);
        ensure!(suggestions.body["total"] == 1, "{}", suggestions.body);
        ensure!(suggestions.body["items"][0]["target_slug"] == "target");
        let suggestion_id = suggestions.body["items"][0]["id"].as_i64().context("missing suggestion id")?;
        let accepted = app.admin_post(&format!("/api/admin/suggestions/{suggestion_id}/accept"), serde_json::json!({}), Some(&cookie)).await?;
        ensure!(accepted.status == StatusCode::OK, "{}", accepted.body);
        ensure!(accepted.body["status"] == "accepted");

        let audit = app.admin_post("/api/admin/content-audits", serde_json::json!({
            "article_id": source_id, "include_ai": true
        }), Some(&cookie)).await?;
        ensure!(audit.status == StatusCode::ACCEPTED, "{}", audit.body);
        aries_server::worker::run_pending_jobs(&app.state).await;
        let audit_job = sqlx::query_as::<_, (String, Option<String>)>(
            "SELECT status, last_error FROM background_jobs WHERE kind = 'content_audit' ORDER BY id DESC LIMIT 1",
        ).fetch_one(&app.state.database).await?;
        ensure!(audit_job.0 == "done", "audit job failed: {:?}", audit_job.1);
        let findings = app.admin_get("/api/admin/content-audits/suggestions?page_size=100", &cookie).await?;
        ensure!(findings.status == StatusCode::OK, "{}", findings.body);
        let kinds = findings.body["items"].as_array().context("missing findings")?.iter()
            .filter_map(|item| item["kind"].as_str()).collect::<Vec<_>>();
        ensure!(kinds.contains(&"missing_alt") && kinds.contains(&"broken_link") && kinds.contains(&"stale_content"), "{kinds:?}");
        let usage = app.admin_get("/api/admin/ai/usage?page=1&page_size=20", &cookie).await?;
        ensure!(usage.status == StatusCode::OK, "{}", usage.body);
        ensure!(usage.body["total"].as_i64().is_some_and(|total| total >= 2));
        Ok(())
    }.await;
    let cleanup = app.cleanup().await;
    scenario?;
    cleanup
}
