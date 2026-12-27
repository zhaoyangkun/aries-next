//! 整站备份 S3 兼容对象存储同步客户端（支持 AWS S3 / Cloudflare R2 / MinIO / 阿里云 OSS 等）。
//!
//! 与媒体存储不同，备份目标允许在 Admin「整站备份」中动态配置，因此每次操作按
//! `BackupS3Target` 构造轻量 `Bucket` 客户端，不依赖启动期环境变量。

use std::{path::Path, time::Duration};

use aries_core::{
    backups::{BackupRemoteClient, BackupRemoteError},
    settings::BackupS3Target,
};
use async_trait::async_trait;
use s3::{Bucket, Region, creds::Credentials};

const TEST_TIMEOUT: Duration = Duration::from_secs(10);
const OPERATION_TIMEOUT: Duration = Duration::from_secs(120);

/// 基于 `rust-s3` 的异地备份同步实现。
#[derive(Debug, Default, Clone)]
pub struct S3BackupRemoteClient;

impl S3BackupRemoteClient {
    /// 创建客户端实例。
    pub fn new() -> Self {
        Self
    }

    fn build_bucket(
        target: &BackupS3Target,
        timeout: Duration,
    ) -> Result<Box<Bucket>, BackupRemoteError> {
        let credentials = Credentials::new(
            Some(&target.access_key),
            Some(&target.secret_key),
            None,
            None,
            None,
        )
        .map_err(|_| BackupRemoteError::InvalidConfig)?;
        let mut bucket = Bucket::new(
            &target.bucket,
            Region::Custom {
                region: target.region.clone(),
                endpoint: target.endpoint.clone(),
            },
            credentials,
        )
        .map_err(|_| BackupRemoteError::InvalidConfig)?;
        if target.path_style {
            bucket = bucket.with_path_style();
        }
        bucket.set_request_timeout(Some(timeout));
        Ok(bucket)
    }
}

#[async_trait]
impl BackupRemoteClient for S3BackupRemoteClient {
    /// 流式上传本地备份 ZIP 到 S3，降低大归档上传时的内存峰值。
    async fn upload_file(
        &self,
        target: &BackupS3Target,
        remote_key: &str,
        local_path: &Path,
    ) -> Result<(), BackupRemoteError> {
        validate_remote_key(remote_key)?;
        let bucket = Self::build_bucket(target, OPERATION_TIMEOUT)?;
        let mut file = tokio::fs::File::open(local_path)
            .await
            .map_err(|error| BackupRemoteError::Unavailable(error.to_string()))?;
        let response = bucket
            .put_object_stream_with_content_type(&mut file, remote_key, "application/zip")
            .await
            .map_err(map_s3_error)?;
        if response.status_code() >= 300 {
            return Err(BackupRemoteError::Unavailable(format!(
                "S3 upload returned HTTP {}",
                response.status_code()
            )));
        }
        Ok(())
    }

    /// 删除远端对象；204 与 404 均视为成功以便安全重试。
    async fn delete_object(
        &self,
        target: &BackupS3Target,
        remote_key: &str,
    ) -> Result<(), BackupRemoteError> {
        validate_remote_key(remote_key)?;
        let bucket = Self::build_bucket(target, TEST_TIMEOUT)?;
        let response = bucket
            .delete_object(remote_key)
            .await
            .map_err(map_s3_error)?;
        if response.status_code() >= 300 && response.status_code() != 404 {
            return Err(BackupRemoteError::Unavailable(format!(
                "S3 delete returned HTTP {}",
                response.status_code()
            )));
        }
        Ok(())
    }

    /// 使用前缀 List 探测连通性与 Bucket 鉴权，避免向生产桶写入临时测试对象。
    async fn test_connection(&self, target: &BackupS3Target) -> Result<(), BackupRemoteError> {
        let bucket = Self::build_bucket(target, TEST_TIMEOUT)?;
        let prefix = if target.prefix.is_empty() {
            String::new()
        } else {
            format!("{}/", target.prefix.trim_matches('/'))
        };
        bucket
            .list(prefix, Some("/".to_owned()))
            .await
            .map_err(map_s3_error)?;
        Ok(())
    }
}

/// 校验远端对象 Key，防止前导 `/` 或 `..` 路径穿越。
fn validate_remote_key(key: &str) -> Result<(), BackupRemoteError> {
    if key.is_empty()
        || key.starts_with('/')
        || key.contains("..")
        || key.contains('\\')
        || key.contains("//")
    {
        return Err(BackupRemoteError::InvalidConfig);
    }
    Ok(())
}

/// 将 `rust-s3` 错误收敛为安全的业务错误描述（不包含密钥）。
fn map_s3_error(error: s3::error::S3Error) -> BackupRemoteError {
    tracing::error!(error = %error, "S3 backup remote operation failed");
    BackupRemoteError::Unavailable(error.to_string())
}
