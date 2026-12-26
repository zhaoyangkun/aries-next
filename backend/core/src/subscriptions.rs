//! 邮件订阅的领域模型与存储契约。
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::OffsetDateTime;

/// 订阅功能设置；默认关闭，必须显式完成 SMTP 配置后启用。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SubscriptionSettings {
    pub enabled: bool,
    pub notify_on_publish: bool,
}

impl Default for SubscriptionSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            notify_on_publish: true,
        }
    }
}

/// 订阅者状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubscriberStatus {
    Pending,
    Active,
    Unsubscribed,
}

impl SubscriberStatus {
    /// 返回稳定数据库标识。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Active => "active",
            Self::Unsubscribed => "unsubscribed",
        }
    }
}

/// 订阅者记录；Email 只允许进入 Owner 管理端和邮件投递流程。
#[derive(Debug, Clone)]
pub struct Subscriber {
    pub id: i64,
    pub email: String,
    pub status: SubscriberStatus,
    pub confirmed_at: Option<OffsetDateTime>,
    pub unsubscribed_at: Option<OffsetDateTime>,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
}

/// 订阅请求结果；`should_send` 防止 Active 地址被重复邮件轰炸。
#[derive(Debug, Clone)]
pub struct SubscriptionRequest {
    pub subscriber: Subscriber,
    pub should_send: bool,
}

/// Admin 订阅者分页结果。
#[derive(Debug, Clone)]
pub struct SubscriberPage {
    pub items: Vec<Subscriber>,
    pub total: i64,
    pub active: i64,
    pub page: u32,
    pub page_size: u32,
}

/// 一封订阅邮件的完整投递输入；正文由受信模板生成。
#[derive(Debug, Clone)]
pub struct NewSubscriptionNotification {
    pub subscriber_id: i64,
    pub article_id: Option<i64>,
    pub recipient: String,
    pub subject: String,
    pub text: String,
    pub html: String,
    pub template: String,
    pub created_by: Option<i64>,
}

/// 订阅通知入队结果；`created = false` 表示相同文章已登记。
#[derive(Debug, Clone, Copy)]
pub struct SubscriptionNotificationResult {
    pub job_id: i64,
    pub created: bool,
}

/// 订阅领域错误。
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum SubscriptionError {
    #[error("subscription confirmation is invalid or expired")]
    InvalidConfirmation,
    #[error("subscriber not found")]
    NotFound,
    #[error("subscription store unavailable")]
    StoreUnavailable,
}

/// 邮件订阅存储契约。
#[async_trait]
pub trait SubscriptionRepository: Send + Sync {
    /// 新建或轮换 Pending 确认 Token；Active 不轮换且不要求重发。
    async fn request(
        &self,
        email: &str,
        token_hash: &str,
        expires_at: OffsetDateTime,
    ) -> Result<SubscriptionRequest, SubscriptionError>;
    /// 确认 Pending 订阅；相同 Token 重放保持幂等。
    async fn confirm(&self, token_hash: &str) -> Result<Subscriber, SubscriptionError>;
    /// 按 ID 退订；签名验证属于 HTTP/Worker 边界。
    async fn unsubscribe(&self, subscriber_id: i64) -> Result<Subscriber, SubscriptionError>;
    /// 按 ID 查询订阅者。
    async fn find(&self, subscriber_id: i64) -> Result<Option<Subscriber>, SubscriptionError>;
    /// 按 ID 顺序分批读取 Active 订阅者。
    async fn list_active(
        &self,
        after_id: Option<i64>,
        limit: u32,
    ) -> Result<Vec<Subscriber>, SubscriptionError>;
    /// Admin 分页与状态过滤。
    async fn list(
        &self,
        page: u32,
        page_size: u32,
        status: Option<SubscriberStatus>,
    ) -> Result<SubscriberPage, SubscriptionError>;
    /// 为隐私请求删除订阅者及其关联投递关系。
    async fn delete(&self, subscriber_id: i64) -> Result<(), SubscriptionError>;
    /// 原子创建 Email Delivery、Background Job 和可选的文章去重关系。
    async fn enqueue_notification(
        &self,
        notification: NewSubscriptionNotification,
    ) -> Result<SubscriptionNotificationResult, SubscriptionError>;
}
