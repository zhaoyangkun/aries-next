//! 个人访问令牌（PAT）的 PostgreSQL 存储实现。
use std::str::FromStr;

use aries_core::auth::{
    AuthError, AuthenticatedPat, NewPersonalAccessToken, PatScope, PersonalAccessToken,
    PersonalAccessTokenRepository, Role, User, UserStatus,
};
use async_trait::async_trait;
use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;

use crate::logged::{logged_query, logged_query_as};

/// PostgreSQL 个人访问令牌仓储。
#[derive(Clone)]
pub struct PostgresPatRepository {
    pool: PgPool,
}

impl PostgresPatRepository {
    /// 创建 PAT 仓储实例。
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(Debug, FromRow)]
struct PatRow {
    id: i64,
    user_id: i64,
    name: String,
    token_prefix: String,
    scopes: Vec<String>,
    expires_at: Option<OffsetDateTime>,
    last_used_at: Option<OffsetDateTime>,
    revoked_at: Option<OffsetDateTime>,
    created_at: OffsetDateTime,
}

impl TryFrom<PatRow> for PersonalAccessToken {
    type Error = AuthError;

    fn try_from(row: PatRow) -> Result<Self, Self::Error> {
        let scopes = row
            .scopes
            .iter()
            .map(|value| PatScope::from_str(value))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            id: row.id,
            user_id: row.user_id,
            name: row.name,
            token_prefix: row.token_prefix,
            scopes,
            expires_at: row.expires_at,
            last_used_at: row.last_used_at,
            revoked_at: row.revoked_at,
            created_at: row.created_at,
        })
    }
}

#[derive(Debug, FromRow)]
struct AuthPatRow {
    pat_id: i64,
    scopes: Vec<String>,
    expires_at: Option<OffsetDateTime>,
    id: i64,
    username: String,
    email: String,
    display_name: String,
    avatar_url: Option<String>,
    role: String,
    status: String,
}

impl TryFrom<AuthPatRow> for AuthenticatedPat {
    type Error = AuthError;

    fn try_from(row: AuthPatRow) -> Result<Self, Self::Error> {
        let scopes = row
            .scopes
            .iter()
            .map(|value| PatScope::from_str(value))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            id: row.pat_id,
            scopes,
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

const COLUMNS: &str =
    "id, user_id, name, token_prefix, scopes, expires_at, last_used_at, revoked_at, created_at";

#[async_trait]
impl PersonalAccessTokenRepository for PostgresPatRepository {
    /// 创建新 PAT 记录（仅落库 SHA-256 Hash）。
    async fn create(
        &self,
        token: NewPersonalAccessToken,
    ) -> Result<PersonalAccessToken, AuthError> {
        let scopes: Vec<&str> = token.scopes.iter().map(|s| s.as_str()).collect();
        let row = logged_query_as::<PatRow>(&format!(
            "INSERT INTO personal_access_tokens (user_id, name, token_prefix, token_hash, scopes, expires_at)
             VALUES ($1, $2, $3, $4, $5, $6)
             RETURNING {COLUMNS}"
        ))
        .bind(token.user_id)
        .bind(token.name)
        .bind(token.token_prefix)
        .bind(token.token_hash)
        .bind(scopes)
        .bind(token.expires_at)
        .fetch_one(&self.pool)
        .await
        .map_err(map_sqlx)?;
        row.try_into()
    }

    /// 列出指定用户的全部 PAT，按创建时间倒序。
    async fn list_by_user(&self, user_id: i64) -> Result<Vec<PersonalAccessToken>, AuthError> {
        logged_query_as::<PatRow>(&format!(
            "SELECT {COLUMNS} FROM personal_access_tokens
             WHERE user_id = $1
             ORDER BY created_at DESC, id DESC"
        ))
        .bind(user_id)
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx)?
        .into_iter()
        .map(TryInto::try_into)
        .collect()
    }

    /// 按 Token Hash 查找未吊销的活跃 PAT 及所属用户。
    async fn find_active_by_hash(
        &self,
        token_hash: &[u8],
    ) -> Result<Option<AuthenticatedPat>, AuthError> {
        logged_query_as::<AuthPatRow>(
            "SELECT p.id AS pat_id, p.scopes, p.expires_at,
                    u.id, u.username, u.email::text AS email, u.display_name, u.avatar_url, u.role, u.status
             FROM personal_access_tokens p
             INNER JOIN users u ON u.id = p.user_id
             WHERE p.token_hash = $1 AND p.revoked_at IS NULL",
        )
        .bind(token_hash)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_sqlx)?
        .map(TryInto::try_into)
        .transpose()
    }

    /// 节流刷新 `last_used_at`（距上次超过 1 分钟才更新，减少高并发读请求写放大）。
    async fn touch_last_used(&self, token_id: i64) -> Result<(), AuthError> {
        logged_query(
            "UPDATE personal_access_tokens
             SET last_used_at = now()
             WHERE id = $1
               AND (last_used_at IS NULL OR last_used_at < now() - interval '1 minute')",
        )
        .bind(token_id)
        .execute(&self.pool)
        .await
        .map_err(map_sqlx)?;
        Ok(())
    }

    /// 吊销当前用户的指定令牌。
    async fn revoke(&self, user_id: i64, token_id: i64) -> Result<bool, AuthError> {
        let result = logged_query(
            "UPDATE personal_access_tokens
             SET revoked_at = now()
             WHERE id = $1 AND user_id = $2 AND revoked_at IS NULL",
        )
        .bind(token_id)
        .bind(user_id)
        .execute(&self.pool)
        .await
        .map_err(map_sqlx)?;
        Ok(result.rows_affected() > 0)
    }
}

fn map_sqlx(error: sqlx::Error) -> AuthError {
    tracing::error!(error = %error, "personal access token repository operation failed");
    AuthError::StoreUnavailable
}
