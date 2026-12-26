//! 首页策划与邮件订阅的真实 PostgreSQL + Worker Contract。
mod common;

use anyhow::{Context, ensure};
use aries_core::settings::{SettingGroup, SettingGroupUpdate};
use axum::http::StatusCode;
use common::TestApp;

async fn configure_group(
    app: &TestApp,
    group: SettingGroup,
    payload: serde_json::Value,
) -> anyhow::Result<()> {
    let current = app.state.settings.get_group(group).await?;
    app.state
        .settings
        .update_group(
            group,
            SettingGroupUpdate {
                payload,
                expected_version: current.version,
                updated_by: 1,
            },
        )
        .await?;
    Ok(())
}

async fn create_article(app: &TestApp, cookie: &str) -> anyhow::Result<serde_json::Value> {
    let response = app
        .admin_post(
            "/api/admin/articles",
            serde_json::json!({
                "title": "Subscription Post", "slug": "subscription-post",
                "summary": "订阅通知摘要", "markdown_source": "# 正文"
            }),
            Some(cookie),
        )
        .await?;
    ensure!(response.status == StatusCode::CREATED, "{}", response.body);
    Ok(response.body)
}

#[tokio::test]
async fn homepage_and_subscription_delivery_flow() -> anyhow::Result<()> {
    let sender = common::RecordingEmailSender::new();
    let Some(app) = common::maybe_app_with_email(Some(sender.clone())).await? else {
        return Ok(());
    };
    let scenario =
        async {
            let cookie = app.bootstrap_owner().await?;
            let article = create_article(&app, &cookie).await?;
            let article_id = article["id"].as_i64().context("missing article id")?;
            sqlx::query("UPDATE site_settings SET site_url = 'https://blog.example.com'")
                .execute(&app.state.database)
                .await?;
            configure_group(
                &app,
                SettingGroup::Email,
                serde_json::json!({
                    "enabled": true, "smtp_host": "smtp.example.com", "smtp_port": 465,
                    "smtp_username": "blog", "smtp_password": "test-only",
                    "from_address": "blog@example.com", "from_name": "Blog"
                }),
            )
            .await?;
            configure_group(
                &app,
                SettingGroup::Subscription,
                serde_json::json!({
                    "enabled": true, "notify_on_publish": true
                }),
            )
            .await?;
            let site = app.get("/api/public/site").await?;
            ensure!(site.body["subscription_enabled"] == true, "{}", site.body);

            let subscription = app
                .post_with_headers(
                    "/api/public/subscriptions",
                    serde_json::json!({
                        "email": "reader@example.com", "captcha_token": null
                    }),
                    &[],
                )
                .await?;
            ensure!(
                subscription.status == StatusCode::ACCEPTED,
                "{}",
                subscription.body
            );
            aries_server::worker::run_pending_jobs(&app.state).await;
            let captured = sender.captured();
            ensure!(captured.len() == 1, "confirmation email was not sent");
            let token = captured[0]
                .text
                .split("#token=")
                .nth(1)
                .and_then(|value| value.split_whitespace().next())
                .context("missing confirmation token")?;
            let confirmed = app
                .post_with_headers(
                    "/api/public/subscriptions/confirm",
                    serde_json::json!({ "token": token }),
                    &[],
                )
                .await?;
            ensure!(confirmed.status == StatusCode::OK, "{}", confirmed.body);
            // 确认链接幂等，但不会重复创建订阅者。
            let replay = app
                .post_with_headers(
                    "/api/public/subscriptions/confirm",
                    serde_json::json!({ "token": token }),
                    &[],
                )
                .await?;
            ensure!(replay.status == StatusCode::OK, "{}", replay.body);

            let section = app
                .admin_post(
                    "/api/admin/homepage-sections",
                    serde_json::json!({
                        "kind": "manual_articles", "title": "编辑精选", "article_ids": [article_id],
                        "item_count": 6, "enabled": true
                    }),
                    Some(&cookie),
                )
                .await?;
            ensure!(section.status == StatusCode::CREATED, "{}", section.body);
            let before = app.get("/api/public/homepage").await?;
            ensure!(
                before.body[0]["articles"]
                    .as_array()
                    .is_some_and(Vec::is_empty)
            );

            let published = app
                .admin_patch(
                    &format!("/api/admin/articles/{article_id}/status"),
                    serde_json::json!({
                        "command": "publish", "expected_version": 1
                    }),
                    &cookie,
                )
                .await?;
            ensure!(published.status == StatusCode::OK, "{}", published.body);
            aries_server::worker::run_pending_jobs(&app.state).await;
            ensure!(
                sender.captured().len() == 2,
                "article email was not sent exactly once"
            );
            let homepage = app.get("/api/public/homepage").await?;
            ensure!(
                homepage.body[0]["articles"][0]["id"] == article_id,
                "{}",
                homepage.body
            );

            app.state
                .jobs
                .enqueue(aries_core::jobs::NewBackgroundJob::new(
                    aries_core::jobs::JobKind::SubscriptionDispatch,
                    serde_json::json!({ "article_id": article_id }),
                ))
                .await?;
            aries_server::worker::run_pending_jobs(&app.state).await;
            ensure!(
                sender.captured().len() == 2,
                "duplicate dispatch sent another email"
            );

            let messages = sender.captured();
            let unsubscribe = messages[1]
                .text
                .lines()
                .find_map(|line| line.strip_prefix("退订："))
                .context("missing unsubscribe URL")?;
            let fragment = unsubscribe
                .split('#')
                .nth(1)
                .context("missing unsubscribe fragment")?;
            let mut id = 0;
            let mut unsubscribe_token = "";
            for pair in fragment.split('&') {
                if let Some(value) = pair.strip_prefix("id=") {
                    id = value.parse()?;
                }
                if let Some(value) = pair.strip_prefix("token=") {
                    unsubscribe_token = value;
                }
            }
            let unsubscribed = app
                .post_with_headers(
                    "/api/public/subscriptions/unsubscribe",
                    serde_json::json!({
                        "id": id, "token": unsubscribe_token
                    }),
                    &[],
                )
                .await?;
            ensure!(
                unsubscribed.status == StatusCode::OK,
                "{}",
                unsubscribed.body
            );
            let subscribers = app
                .admin_get("/api/admin/subscriptions?status=unsubscribed", &cookie)
                .await?;
            ensure!(subscribers.body["total"] == 1);
            ensure!(
                subscribers.body["items"][0]
                    .get("confirm_token_hash")
                    .is_none()
            );
            let subscriber_id = subscribers.body["items"][0]["id"]
                .as_i64()
                .context("missing subscriber id")?;
            let deleted = app
                .admin_delete(
                    &format!("/api/admin/subscriptions/{subscriber_id}"),
                    &cookie,
                )
                .await?;
            ensure!(deleted.status == StatusCode::NO_CONTENT, "{}", deleted.body);
            let remaining_deliveries = sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM email_deliveries WHERE recipient_email = 'reader@example.com'",
        ).fetch_one(&app.state.database).await?;
            let remaining_jobs = sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM background_jobs WHERE kind = 'subscription_notification' \
             AND payload->>'recipient_email' = 'reader@example.com'",
            )
            .fetch_one(&app.state.database)
            .await?;
            ensure!(remaining_deliveries == 0 && remaining_jobs == 0);
            Ok(())
        }
        .await;
    let cleanup = app.cleanup().await;
    scenario?;
    cleanup
}
