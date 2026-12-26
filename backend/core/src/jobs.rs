use std::{fmt, str::FromStr};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::OffsetDateTime;

/// 任务类型固定枚举，与数据库 Check Constraint 一一对应。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobKind {
    MediaCleanup,
    ImportMarkdown,
    MetadataProbe,
    CommentNotification,
    ArticleEmbed,
    LinkHealthCheck,
    FriendFeedSync,
    WebhookDelivery,
    SubscriptionDispatch,
    SubscriptionNotification,
    AiInternalLinks,
    ContentAudit,
    SiteBackup,
}

impl JobKind {
    /// 返回任务类型的小写字符串标识，与数据库 `kind` 列取值一致。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MediaCleanup => "media_cleanup",
            Self::ImportMarkdown => "import_markdown",
            Self::MetadataProbe => "metadata_probe",
            Self::CommentNotification => "comment_notification",
            Self::ArticleEmbed => "article_embed",
            Self::LinkHealthCheck => "link_health_check",
            Self::FriendFeedSync => "friend_feed_sync",
            Self::WebhookDelivery => "webhook_delivery",
            Self::SubscriptionDispatch => "subscription_dispatch",
            Self::SubscriptionNotification => "subscription_notification",
            Self::AiInternalLinks => "ai_internal_links",
            Self::ContentAudit => "content_audit",
            Self::SiteBackup => "site_backup",
        }
    }
}

impl fmt::Display for JobKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for JobKind {
    type Err = JobError;

    /// 解析任务类型字符串；未知取值返回 `JobError::InvalidKind`。
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "media_cleanup" => Ok(Self::MediaCleanup),
            "import_markdown" => Ok(Self::ImportMarkdown),
            "metadata_probe" => Ok(Self::MetadataProbe),
            "comment_notification" => Ok(Self::CommentNotification),
            "article_embed" => Ok(Self::ArticleEmbed),
            "link_health_check" => Ok(Self::LinkHealthCheck),
            "friend_feed_sync" => Ok(Self::FriendFeedSync),
            "webhook_delivery" => Ok(Self::WebhookDelivery),
            "subscription_dispatch" => Ok(Self::SubscriptionDispatch),
            "subscription_notification" => Ok(Self::SubscriptionNotification),
            "ai_internal_links" => Ok(Self::AiInternalLinks),
            "content_audit" => Ok(Self::ContentAudit),
            "site_backup" => Ok(Self::SiteBackup),
            _ => Err(JobError::InvalidKind),
        }
    }
}

/// 任务状态机：`pending` → `running` → `done`/`failed`；
/// 未超限的失败会回到 `pending` 等待重试（见 `JobRepository::fail`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    Pending,
    Running,
    Done,
    Failed,
}

impl JobStatus {
    /// 返回状态的小写字符串标识，与数据库 `status` 列取值一致。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Running => "running",
            Self::Done => "done",
            Self::Failed => "failed",
        }
    }
}

impl FromStr for JobStatus {
    type Err = JobError;

    /// 解析状态字符串；未知取值返回 `JobError::InvalidStatus`。
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "pending" => Ok(Self::Pending),
            "running" => Ok(Self::Running),
            "done" => Ok(Self::Done),
            "failed" => Ok(Self::Failed),
            _ => Err(JobError::InvalidStatus),
        }
    }
}

/// 后台任务实体；`payload` 为任务自定义的 JSON 参数，`attempts` 记录已执行次数。
#[derive(Debug, Clone)]
pub struct BackgroundJob {
    pub id: i64,
    pub kind: JobKind,
    pub payload: serde_json::Value,
    pub status: JobStatus,
    pub attempts: i32,
    pub max_attempts: i32,
    pub run_at: OffsetDateTime,
    pub last_error: Option<String>,
    pub result: Option<serde_json::Value>,
    pub progress: i16,
    pub completed_at: Option<OffsetDateTime>,
    pub created_by: Option<i64>,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
}

/// 入队新任务的输入。
#[derive(Debug, Clone)]
pub struct NewBackgroundJob {
    pub kind: JobKind,
    pub payload: serde_json::Value,
    pub max_attempts: i32,
    pub created_by: Option<i64>,
}

impl NewBackgroundJob {
    /// 默认重试 3 次：瞬时故障（如存储不可用）通常重试即可恢复。
    pub fn new(kind: JobKind, payload: serde_json::Value) -> Self {
        Self {
            kind,
            payload,
            max_attempts: 3,
            created_by: None,
        }
    }

    /// 记录发起任务的管理员；系统周期任务保持 `None`。
    pub fn with_created_by(mut self, user_id: i64) -> Self {
        self.created_by = Some(user_id);
        self
    }
}

/// 任务列表查询参数；`kind`/`status` 可选过滤，未提供时全量。
#[derive(Debug, Clone, Default)]
pub struct JobListQuery {
    pub page: u32,
    pub page_size: u32,
    pub kind: Option<JobKind>,
    pub status: Option<JobStatus>,
}

/// 分页任务列表。
#[derive(Debug, Clone)]
pub struct JobPage {
    pub items: Vec<BackgroundJob>,
    pub total: i64,
    pub page: u32,
    pub page_size: u32,
}

/// 后台任务领域错误。
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum JobError {
    #[error("invalid background job kind")]
    InvalidKind,
    #[error("invalid background job status")]
    InvalidStatus,
    #[error("background job not found")]
    NotFound,
    #[error("job store unavailable")]
    StoreUnavailable,
}

/// 后台任务队列契约；实现位于 `aries-infra`（`PostgresJobRepository`），
/// 由 `aries-server` 的 Worker 轮询驱动。
#[async_trait]
pub trait JobRepository: Send + Sync {
    /// 入队一个新任务。
    async fn enqueue(&self, job: NewBackgroundJob) -> Result<BackgroundJob, JobError>;
    /// 按 ID 查找任务。
    async fn find(&self, job_id: i64) -> Result<Option<BackgroundJob>, JobError>;
    /// 领取下一个到期的 Pending 任务并标记 Running；
    /// 实现必须使用 `FOR UPDATE SKIP LOCKED`，保证多个 Worker 不会重复执行同一任务。
    async fn claim_next(&self) -> Result<Option<BackgroundJob>, JobError>;
    /// 标记任务完成。
    async fn complete(&self, job_id: i64) -> Result<(), JobError>;
    /// 标记任务完成并保存白名单结果摘要；默认实现供简单测试替身复用。
    async fn complete_with_result(
        &self,
        job_id: i64,
        _result: serde_json::Value,
    ) -> Result<(), JobError> {
        self.complete(job_id).await
    }
    /// 记录失败并递增 attempts；未超限时回到 Pending 等待重试，超限转为 Failed。
    async fn fail(&self, job_id: i64, error: &str) -> Result<BackgroundJob, JobError>;
    /// 分页查询任务列表（Admin 端）。
    async fn list(&self, query: JobListQuery) -> Result<JobPage, JobError>;
    /// 将已失败的任务重置为立即执行的 Pending（清零 attempts 与 last_error）；
    /// 不存在或非 `failed` 状态返回 `JobError::NotFound`。
    async fn retry_failed(&self, job_id: i64) -> Result<BackgroundJob, JobError>;
    /// 删除已失败的任务（忽略/消除历史告警）；
    /// 不存在或非 `failed` 状态返回 `JobError::NotFound`。
    async fn delete_failed(&self, job_id: i64) -> Result<BackgroundJob, JobError>;
}
