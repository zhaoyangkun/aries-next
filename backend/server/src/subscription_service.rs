//! 邮件订阅用例：确认邮件、发布调度与逐订阅者通知。
use aries_core::{
    email::{render_article_subscription, render_subscription_confirmation},
    jobs::{JobKind, NewBackgroundJob},
    settings::SettingGroup,
    subscriptions::{NewSubscriptionNotification, Subscriber, SubscriptionSettings},
};

use crate::{security::subscription_signature, state::AppState};

/// 读取订阅设置；Migration 预插默认行，损坏配置按禁用处理。
pub async fn settings(state: &AppState) -> SubscriptionSettings {
    state
        .settings
        .get_group(SettingGroup::Subscription)
        .await
        .ok()
        .and_then(|record| serde_json::from_value(record.payload).ok())
        .unwrap_or_default()
}

/// 为 Pending 订阅者登记确认邮件任务。
pub async fn enqueue_confirmation(
    state: &AppState,
    subscriber: Subscriber,
    token: String,
) -> Result<(), String> {
    let site = state
        .site_settings
        .get()
        .await
        .map_err(|error| error.to_string())?;
    let base = site.site_url.trim().trim_end_matches('/');
    if base.is_empty() {
        return Err("site URL is required for subscription email".to_owned());
    }
    let url = format!("{base}/subscription/confirm#token={token}");
    let rendered = render_subscription_confirmation(&site.site_name, &url);
    state
        .subscriptions
        .enqueue_notification(NewSubscriptionNotification {
            subscriber_id: subscriber.id,
            article_id: None,
            recipient: subscriber.email,
            subject: rendered.subject,
            text: rendered.text,
            html: rendered.html,
            template: "subscription_confirmation".to_owned(),
            created_by: None,
        })
        .await
        .map_err(|error| error.to_string())?;
    Ok(())
}

/// 文章发布后按开关入队 Dispatch；SMTP 是否可用由通知 Worker 统一处理。
pub async fn enqueue_dispatch(state: &AppState, article_id: i64) {
    let settings = settings(state).await;
    if !settings.enabled || !settings.notify_on_publish {
        return;
    }
    if let Err(error) = state
        .jobs
        .enqueue(NewBackgroundJob::new(
            JobKind::SubscriptionDispatch,
            serde_json::json!({ "article_id": article_id }),
        ))
        .await
    {
        tracing::error!(error = %error, article_id, "failed to enqueue subscription dispatch");
    }
}

/// 分批展开 Active 订阅者，单封邮件原子入队并按文章去重。
pub async fn dispatch(
    state: &AppState,
    job: &aries_core::jobs::BackgroundJob,
) -> Result<(), String> {
    let article_id = job
        .payload
        .get("article_id")
        .and_then(|value| value.as_i64())
        .ok_or_else(|| "subscription dispatch payload missing article_id".to_owned())?;
    let settings = settings(state).await;
    if !settings.enabled || !settings.notify_on_publish {
        return Ok(());
    }
    let article = state
        .content
        .find_article(article_id)
        .await
        .map_err(|error| error.to_string())?
        .filter(|article| article.status == aries_core::content::ArticleStatus::Published);
    let Some(article) = article else {
        return Ok(());
    };
    let site = state
        .site_settings
        .get()
        .await
        .map_err(|error| error.to_string())?;
    let base = site.site_url.trim().trim_end_matches('/');
    if base.is_empty() {
        return Err("site URL is required for subscription email".to_owned());
    }
    let mut after_id = None;
    loop {
        let subscribers = state
            .subscriptions
            .list_active(after_id, 100)
            .await
            .map_err(|error| error.to_string())?;
        if subscribers.is_empty() {
            break;
        }
        after_id = subscribers.last().map(|subscriber| subscriber.id);
        for subscriber in subscribers {
            let signature = subscription_signature(
                &state.config.bootstrap_secret,
                subscriber.id,
                &subscriber.email,
            );
            let article_url = format!("{base}/articles/{}", article.slug);
            let unsubscribe_url = format!(
                "{base}/subscription/unsubscribe#id={}&token={signature}",
                subscriber.id
            );
            let rendered = render_article_subscription(
                &site.site_name,
                &article.title,
                &article.summary,
                &article_url,
                &unsubscribe_url,
            );
            state
                .subscriptions
                .enqueue_notification(NewSubscriptionNotification {
                    subscriber_id: subscriber.id,
                    article_id: Some(article.id),
                    recipient: subscriber.email,
                    subject: rendered.subject,
                    text: rendered.text,
                    html: rendered.html,
                    template: "article_subscription".to_owned(),
                    created_by: job.created_by,
                })
                .await
                .map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}
