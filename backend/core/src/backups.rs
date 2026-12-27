//! 整站备份元数据、异地 S3 同步契约与存储接口。
use std::{path::Path, str::FromStr};

use async_trait::async_trait;
use thiserror::Error;
use time::OffsetDateTime;

use crate::settings::BackupS3Target;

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

/// 备份触发来源：手动或定时计划。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupTrigger {
    Manual,
    Scheduled,
}

impl BackupTrigger {
    /// 返回稳定数据库与 API 标识。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Scheduled => "scheduled",
        }
    }
}

impl FromStr for BackupTrigger {
    type Err = BackupError;

    /// 解析触发来源字符串。
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "manual" => Ok(Self::Manual),
            "scheduled" => Ok(Self::Scheduled),
            _ => Err(BackupError::StoreUnavailable),
        }
    }
}

/// 异地 S3 同步状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupRemoteStatus {
    None,
    Pending,
    Synced,
    Failed,
}

impl BackupRemoteStatus {
    /// 返回稳定数据库与 API 标识。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Pending => "pending",
            Self::Synced => "synced",
            Self::Failed => "failed",
        }
    }
}

impl FromStr for BackupRemoteStatus {
    type Err = BackupError;

    /// 解析异地同步状态字符串。
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "none" => Ok(Self::None),
            "pending" => Ok(Self::Pending),
            "synced" => Ok(Self::Synced),
            "failed" => Ok(Self::Failed),
            _ => Err(BackupError::StoreUnavailable),
        }
    }
}

/// 备份元数据；文件路径由 Server 根据 ID 和受信目录推导。
#[derive(Debug, Clone)]
pub struct SiteBackup {
    pub id: i64,
    pub status: BackupStatus,
    pub trigger_source: BackupTrigger,
    pub file_name: String,
    pub size_bytes: i64,
    pub sha256: String,
    pub table_count: i32,
    pub media_count: i32,
    pub remote_status: BackupRemoteStatus,
    pub remote_key: Option<String>,
    pub remote_synced_at: Option<OffsetDateTime>,
    pub remote_error: Option<String>,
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

/// 异地 S3 备份同步错误。
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum BackupRemoteError {
    #[error("invalid S3 backup configuration")]
    InvalidConfig,
    #[error("S3 backup operation failed: {0}")]
    Unavailable(String),
}

/// 异地备份对象存储抽象；实现位于 `aries-infra`（`S3BackupRemoteClient`）。
#[async_trait]
pub trait BackupRemoteClient: Send + Sync {
    /// 将本地备份归档上传到目标 Bucket 的指定 Key。
    async fn upload_file(
        &self,
        target: &BackupS3Target,
        remote_key: &str,
        local_path: &Path,
    ) -> Result<(), BackupRemoteError>;

    /// 删除远端备份对象；对象不存在视为成功。
    async fn delete_object(
        &self,
        target: &BackupS3Target,
        remote_key: &str,
    ) -> Result<(), BackupRemoteError>;

    /// 探测目标 Bucket 的连通性与读权限（不写入测试文件）。
    async fn test_connection(&self, target: &BackupS3Target) -> Result<(), BackupRemoteError>;
}

/// 备份元数据存储契约。
#[async_trait]
pub trait BackupRepository: Send + Sync {
    /// 创建 Running 记录；已有 Running 时返回 AlreadyRunning。
    async fn create(
        &self,
        created_by: Option<i64>,
        trigger: BackupTrigger,
    ) -> Result<SiteBackup, BackupError>;
    /// 按创建时间倒序列出备份。
    async fn list(&self) -> Result<Vec<SiteBackup>, BackupError>;
    /// 按 ID 查询备份。
    async fn find(&self, id: i64) -> Result<Option<SiteBackup>, BackupError>;
    /// 将 Running 记录标记为 Ready。
    async fn complete(&self, id: i64, completion: BackupCompletion) -> Result<(), BackupError>;
    /// 将 Running 记录标记为 Failed。
    async fn fail(&self, id: i64, error: &str) -> Result<(), BackupError>;
    /// 更新备份的异地 S3 同步状态与错误信息。
    async fn update_remote_sync(
        &self,
        id: i64,
        status: BackupRemoteStatus,
        remote_key: Option<&str>,
        error: Option<&str>,
    ) -> Result<(), BackupError>;
    /// 查询最近一次定时备份的启动时间（用于调度判定）。
    async fn last_scheduled_started_at(&self) -> Result<Option<OffsetDateTime>, BackupError>;
    /// 删除 Ready/Failed 元数据，文件删除由调用方协调。
    async fn delete(&self, id: i64) -> Result<SiteBackup, BackupError>;
}
