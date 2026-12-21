//! Webhook 通知域：事件订阅配置、投递审计与 Provider 枚举。
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::OffsetDateTime;

/// 支持的 Webhook 事件类型白名单。
pub const ALLOWED_WEBHOOK_EVENTS: [&str; 4] = [
    "article.published",
    "comment.created",
    "link.applied",
    "system.error_spike",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WebhookProvider {
    Generic,
    Telegram,
    Feishu,
    Discord,
    Bark,
}

impl WebhookProvider {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Generic => "generic",
            Self::Telegram => "telegram",
            Self::Feishu => "feishu",
            Self::Discord => "discord",
            Self::Bark => "bark",
        }
    }
}

impl std::str::FromStr for WebhookProvider {
    type Err = WebhookError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "generic" => Ok(Self::Generic),
            "telegram" => Ok(Self::Telegram),
            "feishu" => Ok(Self::Feishu),
            "discord" => Ok(Self::Discord),
            "bark" => Ok(Self::Bark),
            _ => Err(WebhookError::InvalidProvider),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Webhook {
    pub id: i64,
    pub name: String,
    pub provider: WebhookProvider,
    pub url: String,
    pub secret: Option<String>,
    pub events: Vec<String>,
    pub enabled: bool,
    pub created_by: Option<i64>,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
}

#[derive(Debug, Clone)]
pub struct NewWebhook {
    pub name: String,
    pub provider: WebhookProvider,
    pub url: String,
    pub secret: Option<String>,
    pub events: Vec<String>,
    pub enabled: bool,
    pub created_by: i64,
}

#[derive(Debug, Clone)]
pub struct WebhookUpdate {
    pub name: String,
    pub provider: WebhookProvider,
    pub url: String,
    /// 三态：`None` 保持不变，`Some(None)` 清空，`Some(Some(s))` 覆盖。
    pub secret: Option<Option<String>>,
    pub events: Vec<String>,
    pub enabled: bool,
}

#[derive(Debug, Clone)]
pub struct WebhookDelivery {
    pub id: i64,
    pub webhook_id: i64,
    pub event_type: String,
    pub payload: serde_json::Value,
    pub status: String,
    pub http_status: Option<i32>,
    pub attempts: i32,
    pub last_error: Option<String>,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum WebhookError {
    #[error("invalid webhook provider")]
    InvalidProvider,
    #[error("invalid webhook input")]
    InvalidInput,
    #[error("webhook not found")]
    NotFound,
    #[error("webhook store unavailable")]
    StoreUnavailable,
}

#[async_trait]
pub trait WebhookRepository: Send + Sync {
    async fn list(&self) -> Result<Vec<Webhook>, WebhookError>;
    async fn list_enabled_for_event(&self, event_type: &str) -> Result<Vec<Webhook>, WebhookError>;
    async fn find(&self, id: i64) -> Result<Option<Webhook>, WebhookError>;
    async fn create(&self, input: NewWebhook) -> Result<Webhook, WebhookError>;
    async fn update(&self, id: i64, input: WebhookUpdate) -> Result<Webhook, WebhookError>;
    async fn delete(&self, id: i64) -> Result<(), WebhookError>;
    async fn create_delivery(
        &self,
        webhook_id: i64,
        event_type: &str,
        payload: serde_json::Value,
    ) -> Result<WebhookDelivery, WebhookError>;
    async fn find_delivery(&self, id: i64) -> Result<Option<WebhookDelivery>, WebhookError>;
    async fn mark_delivery_result(
        &self,
        id: i64,
        status: &str,
        http_status: Option<i32>,
        attempts: i32,
        last_error: Option<&str>,
    ) -> Result<(), WebhookError>;
    async fn list_deliveries(
        &self,
        webhook_id: i64,
        limit: i64,
    ) -> Result<Vec<WebhookDelivery>, WebhookError>;
}
