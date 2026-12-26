//! 整站备份元数据与存储契约。
use async_trait::async_trait;
use thiserror::Error;
use time::OffsetDateTime;

/// 备份生命周期状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupStatus {
    Running,
    Ready,
    Failed,
}

impl BackupStatus {
    /// 返回稳定数据库与 API 标识。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Ready => "ready",
            Self::Failed => "failed",
        }
    }
}

/// 备份元数据；文件路径由 Server 根据 ID 和受信目录推导。
#[derive(Debug, Clone)]
pub struct SiteBackup {
    pub id: i64,
    pub status: BackupStatus,
    pub file_name: String,
    pub size_bytes: i64,
    pub sha256: String,
    pub table_count: i32,
    pub media_count: i32,
    pub error: Option<String>,
    pub created_by: Option<i64>,
    pub started_at: OffsetDateTime,
    pub completed_at: Option<OffsetDateTime>,
    pub created_at: OffsetDateTime,
}

/// 备份成功后的完整性摘要。
#[derive(Debug, Clone)]
pub struct BackupCompletion {
    pub size_bytes: i64,
    pub sha256: String,
    pub table_count: i32,
    pub media_count: i32,
}

/// 备份领域错误。
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum BackupError {
    #[error("another backup is already running")]
    AlreadyRunning,
    #[error("backup not found")]
    NotFound,
    #[error("backup store unavailable")]
    StoreUnavailable,
}

/// 备份元数据存储契约。
#[async_trait]
pub trait BackupRepository: Send + Sync {
    /// 创建 Running 记录；已有 Running 时返回 AlreadyRunning。
    async fn create(&self, created_by: i64) -> Result<SiteBackup, BackupError>;
    /// 按创建时间倒序列出备份。
    async fn list(&self) -> Result<Vec<SiteBackup>, BackupError>;
    /// 按 ID 查询备份。
    async fn find(&self, id: i64) -> Result<Option<SiteBackup>, BackupError>;
    /// 将 Running 记录标记为 Ready。
    async fn complete(&self, id: i64, completion: BackupCompletion) -> Result<(), BackupError>;
    /// 将 Running 记录标记为 Failed。
    async fn fail(&self, id: i64, error: &str) -> Result<(), BackupError>;
    /// 删除 Ready/Failed 元数据，文件删除由调用方协调。
    async fn delete(&self, id: i64) -> Result<SiteBackup, BackupError>;
}
