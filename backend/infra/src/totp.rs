//! TOTP 双因素认证（2FA）的 PostgreSQL 存储实现。
use std::str::FromStr;

use aries_core::auth::{
    AuthError, NewTotpChallenge, Role, TotpChallenge, TotpRepository, User, UserStatus,
    UserTotpFactor,
};
use async_trait::async_trait;
use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::logged::{logged_query, logged_query_as};

/// PostgreSQL TOTP 仓储。
#[derive(Clone)]
pub struct PostgresTotpRepository {
    pool: PgPool,
}

impl PostgresTotpRepository {
    /// 创建 TOTP 仓储实例。
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(Debug, FromRow)]
struct FactorRow {
    user_id: i64,
    secret_ciphertext: String,
    enabled: bool,
    last_used_step: Option<i64>,
    verified_at: Option<OffsetDateTime>,
}

impl From<FactorRow> for UserTotpFactor {
    fn from(row: FactorRow) -> Self {
        Self {
            user_id: row.user_id,
            secret_ciphertext: row.secret_ciphertext,
            enabled: row.enabled,
            last_used_step: row.last_used_step,
            verified_at: row.verified_at,
        }
    }
}

#[derive(Debug, FromRow)]
struct ChallengeRow {
    challenge_id: Uuid,
    attempts: i16,
    expires_at: OffsetDateTime,
    id: i64,
    username: String,
    email: String,
    display_name: String,
    avatar_url: Option<String>,
    role: String,
    status: String,
}

impl TryFrom<ChallengeRow> for TotpChallenge {
    type Error = AuthError;

    fn try_from(row: ChallengeRow) -> Result<Self, Self::Error> {
        Ok(Self {
            id: row.challenge_id,
            user_id: row.id,
            attempts: row.attempts,
            expires_at: row.expires_at,
            user: User {
                id: row.id,
                username: row.username,
                email: row.email,
                display_name: row.display_name,
                avatar_url: row.avatar_url,
                role: Role::from_str(&row.role)?,
                status: UserStatus::from_str(&row.status)?,
            },
        })
    }
}

#[async_trait]
impl TotpRepository for PostgresTotpRepository {
    /// 查询用户 TOTP 因子。
    async fn find_factor(&self, user_id: i64) -> Result<Option<UserTotpFactor>, AuthError> {
        logged_query_as::<FactorRow>(
            "SELECT user_id, secret_ciphertext, enabled, last_used_step, verified_at
             FROM user_totp_factors
             WHERE user_id = $1",
        )
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_sqlx)
        .map(|row| row.map(Into::into))
    }

    /// 写入待验证 TOTP 密钥（覆盖未完成或旧配置，状态置 `enabled = false`）。
    async fn upsert_pending_factor(
        &self,
        user_id: i64,
        secret_ciphertext: &str,
    ) -> Result<(), AuthError> {
        logged_query(
            "INSERT INTO user_totp_factors (user_id, secret_ciphertext, enabled, last_used_step, verified_at)
             VALUES ($1, $2, false, NULL, NULL)
             ON CONFLICT (user_id) DO UPDATE
             SET secret_ciphertext = EXCLUDED.secret_ciphertext,
                 enabled = false,
                 last_used_step = NULL,
                 verified_at = NULL,
                 updated_at = now()",
        )
        .bind(user_id)
        .bind(secret_ciphertext)
        .execute(&self.pool)
        .await
        .map_err(map_sqlx)?;
        Ok(())
    }

    /// 事务内启用 TOTP 因子并替换恢复码。
    async fn enable_factor(
        &self,
        user_id: i64,
        step: i64,
        recovery_code_hashes: &[Vec<u8>],
    ) -> Result<(), AuthError> {
        let mut tx = self.pool.begin().await.map_err(map_sqlx)?;
        let result = logged_query(
            "UPDATE user_totp_factors
             SET enabled = true, last_used_step = $2, verified_at = now(), updated_at = now()
             WHERE user_id = $1",
        )
        .bind(user_id)
        .bind(step)
        .execute(&mut *tx)
        .await
        .map_err(map_sqlx)?;
        if result.rows_affected() == 0 {
            return Err(AuthError::NotFound);
        }
        logged_query("DELETE FROM user_totp_recovery_codes WHERE user_id = $1")
            .bind(user_id)
            .execute(&mut *tx)
            .await
            .map_err(map_sqlx)?;
        for hash in recovery_code_hashes {
            logged_query(
                "INSERT INTO user_totp_recovery_codes (user_id, code_hash) VALUES ($1, $2)",
            )
            .bind(user_id)
            .bind(hash)
            .execute(&mut *tx)
            .await
            .map_err(map_sqlx)?;
        }
        tx.commit().await.map_err(map_sqlx)?;
        Ok(())
    }

    /// 原子记录已使用的 30s 时间步；同一或更旧时间步重复提交返回 `Ok(false)`。
    async fn record_used_step(&self, user_id: i64, step: i64) -> Result<bool, AuthError> {
        let result = logged_query(
            "UPDATE user_totp_factors
             SET last_used_step = $2, updated_at = now()
             WHERE user_id = $1
               AND enabled = true
               AND (last_used_step IS NULL OR last_used_step < $2)",
        )
        .bind(user_id)
        .bind(step)
        .execute(&self.pool)
        .await
        .map_err(map_sqlx)?;
        Ok(result.rows_affected() > 0)
    }

    /// 原子消费一枚恢复码。
    async fn consume_recovery_code(
        &self,
        user_id: i64,
        code_hash: &[u8],
    ) -> Result<bool, AuthError> {
        let result = logged_query(
            "UPDATE user_totp_recovery_codes
             SET used_at = now()
             WHERE id = (
                 SELECT id FROM user_totp_recovery_codes
                 WHERE user_id = $1 AND code_hash = $2 AND used_at IS NULL
                 LIMIT 1
             )",
        )
        .bind(user_id)
        .bind(code_hash)
        .execute(&self.pool)
        .await
        .map_err(map_sqlx)?;
        Ok(result.rows_affected() > 0)
    }

    /// 事务内替换用户的全部恢复码。
    async fn replace_recovery_codes(
        &self,
        user_id: i64,
        recovery_code_hashes: &[Vec<u8>],
    ) -> Result<(), AuthError> {
        let mut tx = self.pool.begin().await.map_err(map_sqlx)?;
        logged_query("DELETE FROM user_totp_recovery_codes WHERE user_id = $1")
            .bind(user_id)
            .execute(&mut *tx)
            .await
            .map_err(map_sqlx)?;
        for hash in recovery_code_hashes {
            logged_query(
                "INSERT INTO user_totp_recovery_codes (user_id, code_hash) VALUES ($1, $2)",
            )
            .bind(user_id)
            .bind(hash)
            .execute(&mut *tx)
            .await
            .map_err(map_sqlx)?;
        }
        tx.commit().await.map_err(map_sqlx)
    }

    /// 统计剩余可用恢复码数量。
    async fn count_remaining_recovery_codes(&self, user_id: i64) -> Result<i64, AuthError> {
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM user_totp_recovery_codes WHERE user_id = $1 AND used_at IS NULL",
        )
        .bind(user_id)
        .fetch_one(&self.pool)
        .await
        .map_err(map_sqlx)
    }

    /// 事务内清除 TOTP 因子、全部恢复码及待消费登录挑战。
    async fn disable_factor(&self, user_id: i64) -> Result<(), AuthError> {
        let mut tx = self.pool.begin().await.map_err(map_sqlx)?;
        logged_query("DELETE FROM totp_login_challenges WHERE user_id = $1")
            .bind(user_id)
            .execute(&mut *tx)
            .await
            .map_err(map_sqlx)?;
        logged_query("DELETE FROM user_totp_recovery_codes WHERE user_id = $1")
            .bind(user_id)
            .execute(&mut *tx)
            .await
            .map_err(map_sqlx)?;
        logged_query("DELETE FROM user_totp_factors WHERE user_id = $1")
            .bind(user_id)
            .execute(&mut *tx)
            .await
            .map_err(map_sqlx)?;
        tx.commit().await.map_err(map_sqlx)?;
        Ok(())
    }

    /// 创建登录第二步 TOTP 挑战。
    async fn create_challenge(&self, challenge: NewTotpChallenge) -> Result<(), AuthError> {
        logged_query(
            "INSERT INTO totp_login_challenges (id, user_id, token_hash, expires_at)
             VALUES ($1, $2, $3, $4)",
        )
        .bind(challenge.id)
        .bind(challenge.user_id)
        .bind(challenge.token_hash)
        .bind(challenge.expires_at)
        .execute(&self.pool)
        .await
        .map_err(map_sqlx)?;
        Ok(())
    }

    /// 查询活跃登录挑战。
    async fn find_active_challenge(
        &self,
        token_hash: &[u8],
    ) -> Result<Option<TotpChallenge>, AuthError> {
        logged_query_as::<ChallengeRow>(
            "SELECT c.id AS challenge_id, c.attempts, c.expires_at,
                    u.id, u.username, u.email::text AS email, u.display_name, u.avatar_url, u.role, u.status
             FROM totp_login_challenges c
             INNER JOIN users u ON u.id = c.user_id
             WHERE c.token_hash = $1 AND c.consumed_at IS NULL AND c.expires_at > now()",
        )
        .bind(token_hash)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_sqlx)?
        .map(TryInto::try_into)
        .transpose()
    }

    /// 递增挑战失败次数；达到上限时同时标记已消费。
    async fn increment_challenge_attempts(
        &self,
        challenge_id: Uuid,
        max_attempts: i16,
    ) -> Result<i16, AuthError> {
        sqlx::query_scalar::<_, i16>(
            "UPDATE totp_login_challenges
             SET attempts = attempts + 1,
                 consumed_at = CASE WHEN attempts + 1 >= $2 THEN now() ELSE consumed_at END
             WHERE id = $1 AND consumed_at IS NULL
             RETURNING attempts",
        )
        .bind(challenge_id)
        .bind(max_attempts)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_sqlx)
        .map(|v| v.unwrap_or(max_attempts))
    }

    /// 原子消费登录挑战。
    async fn consume_challenge(&self, challenge_id: Uuid) -> Result<bool, AuthError> {
        let result = logged_query(
            "UPDATE totp_login_challenges
             SET consumed_at = now()
             WHERE id = $1 AND consumed_at IS NULL AND expires_at > now()",
        )
        .bind(challenge_id)
        .execute(&self.pool)
        .await
        .map_err(map_sqlx)?;
        Ok(result.rows_affected() > 0)
    }

    /// 清理已过期或已消费的历史挑战。
    async fn delete_expired_challenges(&self) -> Result<u64, AuthError> {
        let result = logged_query(
            "DELETE FROM totp_login_challenges WHERE expires_at <= now() OR consumed_at IS NOT NULL",
        )
        .execute(&self.pool)
        .await
        .map_err(map_sqlx)?;
        Ok(result.rows_affected())
    }
}

fn map_sqlx(error: sqlx::Error) -> AuthError {
    tracing::error!(error = %error, "totp repository operation failed");
    AuthError::StoreUnavailable
}
