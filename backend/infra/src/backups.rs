//! 整站备份元数据的 PostgreSQL 实现。
use std::str::FromStr;

use aries_core::backups::{
    BackupCompletion, BackupError, BackupRemoteStatus, BackupRepository, BackupStatus,
    BackupTrigger, SiteBackup,
};
use async_trait::async_trait;
use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;

use crate::logged::{logged_query, logged_query_as};

/// PostgreSQL 备份仓储。
#[derive(Clone)]
pub struct PostgresBackupRepository {
    pool: PgPool,
}

impl PostgresBackupRepository {
    /// 创建备份仓储。
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(Debug, FromRow)]
struct BackupRow {
    id: i64,
    status: String,
    trigger_source: String,
    file_name: String,
    size_bytes: i64,
    sha256: String,
    table_count: i32,
    media_count: i32,
    remote_status: String,
    remote_key: Option<String>,
    remote_synced_at: Option<OffsetDateTime>,
    remote_error: Option<String>,
    error: Option<String>,
    created_by: Option<i64>,
    started_at: OffsetDateTime,
    completed_at: Option<OffsetDateTime>,
    created_at: OffsetDateTime,
}

impl TryFrom<BackupRow> for SiteBackup {
    type Error = BackupError;

    fn try_from(row: BackupRow) -> Result<Self, Self::Error> {
        let status = match row.status.as_str() {
            "running" => BackupStatus::Running,
            "ready" => BackupStatus::Ready,
            "failed" => BackupStatus::Failed,
            _ => return Err(BackupError::StoreUnavailable),
        };
        Ok(Self {
            id: row.id,
            status,
            trigger_source: BackupTrigger::from_str(&row.trigger_source)?,
            file_name: row.file_name,
            size_bytes: row.size_bytes,
            sha256: row.sha256,
            table_count: row.table_count,
            media_count: row.media_count,
            remote_status: BackupRemoteStatus::from_str(&row.remote_status)?,
            remote_key: row.remote_key,
            remote_synced_at: row.remote_synced_at,
            remote_error: row.remote_error,
            error: row.error,
            created_by: row.created_by,
            started_at: row.started_at,
            completed_at: row.completed_at,
            created_at: row.created_at,
        })
    }
}

const COLUMNS: &str = "id, status, trigger_source, file_name, size_bytes, sha256, table_count, \
    media_count, remote_status, remote_key, remote_synced_at, remote_error, error, created_by, \
    started_at, completed_at, created_at";

#[async_trait]
impl BackupRepository for PostgresBackupRepository {
    /// 短表锁保证并发请求只创建一个 Running 备份。
    async fn create(
        &self,
        created_by: Option<i64>,
        trigger: BackupTrigger,
    ) -> Result<SiteBackup, BackupError> {
        let mut tx = self.pool.begin().await.map_err(map_sqlx)?;
        logged_query("LOCK TABLE site_backups IN SHARE ROW EXCLUSIVE MODE")
            .execute(&mut *tx)
            .await
            .map_err(map_sqlx)?;
        let running = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM site_backups WHERE status = 'running')",
        )
        .fetch_one(&mut *tx)
        .await
        .map_err(map_sqlx)?;
        if running {
            return Err(BackupError::AlreadyRunning);
        }
        let file_name = format!("aries-backup-{}.zip", uuid::Uuid::now_v7().simple());
        let row = logged_query_as::<BackupRow>(&format!(
            "INSERT INTO site_backups (file_name, created_by, trigger_source)
             VALUES ($1, $2, $3) RETURNING {COLUMNS}"
        ))
        .bind(file_name)
        .bind(created_by)
        .bind(trigger.as_str())
        .fetch_one(&mut *tx)
        .await
        .map_err(map_sqlx)?;
        tx.commit().await.map_err(map_sqlx)?;
        row.try_into()
    }

    /// 最新备份优先。
    async fn list(&self) -> Result<Vec<SiteBackup>, BackupError> {
        logged_query_as::<BackupRow>(&format!(
            "SELECT {COLUMNS} FROM site_backups ORDER BY created_at DESC, id DESC"
        ))
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx)?
        .into_iter()
        .map(TryInto::try_into)
        .collect()
    }

    /// 按 ID 查询备份。
    async fn find(&self, id: i64) -> Result<Option<SiteBackup>, BackupError> {
        logged_query_as::<BackupRow>(&format!("SELECT {COLUMNS} FROM site_backups WHERE id = $1"))
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(map_sqlx)?
            .map(TryInto::try_into)
            .transpose()
    }

    /// 仅允许 Running 完成，避免过期 Worker 覆盖已删除记录。
    async fn complete(&self, id: i64, completion: BackupCompletion) -> Result<(), BackupError> {
        let result = logged_query(
            "UPDATE site_backups SET status = 'ready', size_bytes = $2, sha256 = $3,
             table_count = $4, media_count = $5, error = NULL, completed_at = now()
             WHERE id = $1 AND status = 'running'",
        )
        .bind(id)
        .bind(completion.size_bytes)
        .bind(completion.sha256)
        .bind(completion.table_count)
        .bind(completion.media_count)
        .execute(&self.pool)
        .await
        .map_err(map_sqlx)?;
        if result.rows_affected() == 0 {
            return Err(BackupError::NotFound);
        }
        Ok(())
    }

    /// 记录安全截断的失败原因。
    async fn fail(&self, id: i64, error: &str) -> Result<(), BackupError> {
        let result = logged_query(
            "UPDATE site_backups SET status = 'failed', error = $2, completed_at = now()
             WHERE id = $1 AND status = 'running'",
        )
        .bind(id)
        .bind(error.chars().take(500).collect::<String>())
        .execute(&self.pool)
        .await
        .map_err(map_sqlx)?;
        if result.rows_affected() == 0 {
            return Err(BackupError::NotFound);
        }
        Ok(())
    }

    /// 更新异地 S3 同步状态；同步成功时自动记录 `remote_synced_at = now()`。
    async fn update_remote_sync(
        &self,
        id: i64,
        status: BackupRemoteStatus,
        remote_key: Option<&str>,
        error: Option<&str>,
    ) -> Result<(), BackupError> {
        let truncated_error = error.map(|msg| msg.chars().take(500).collect::<String>());
        let synced_now = status == BackupRemoteStatus::Synced;
        let result = logged_query(
            "UPDATE site_backups
             SET remote_status = $2,
                 remote_key = $3,
                 remote_synced_at = CASE WHEN $4 THEN now() ELSE remote_synced_at END,
                 remote_error = $5
             WHERE id = $1",
        )
        .bind(id)
        .bind(status.as_str())
        .bind(remote_key)
        .bind(synced_now)
        .bind(truncated_error)
        .execute(&self.pool)
        .await
        .map_err(map_sqlx)?;
        if result.rows_affected() == 0 {
            return Err(BackupError::NotFound);
        }
        Ok(())
    }

    /// 查询最近一次定时备份启动时间。
    async fn last_scheduled_started_at(&self) -> Result<Option<OffsetDateTime>, BackupError> {
        sqlx::query_scalar::<_, Option<OffsetDateTime>>(
            "SELECT MAX(started_at) FROM site_backups WHERE trigger_source = 'scheduled'",
        )
        .fetch_one(&self.pool)
        .await
        .map_err(map_sqlx)
    }

    /// Running 不可删除，避免 Worker 正在写入时移除元数据。
    async fn delete(&self, id: i64) -> Result<SiteBackup, BackupError> {
        logged_query_as::<BackupRow>(&format!(
            "DELETE FROM site_backups WHERE id = $1 AND status IN ('ready', 'failed') RETURNING {COLUMNS}"
        ))
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_sqlx)?
        .ok_or(BackupError::NotFound)?
        .try_into()
    }
}

fn map_sqlx(error: sqlx::Error) -> BackupError {
    tracing::error!(error = %error, "backup repository operation failed");
    BackupError::StoreUnavailable
}
