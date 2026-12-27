//! aries-infra：core 契约的 PostgreSQL / Storage / Markdown 渲染 / AI / 邮件实现层。
use std::{env, str::FromStr};

use anyhow::{Context, bail};
use sqlx::{
    ConnectOptions, PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};

pub mod admin_search;
pub mod ai;
pub mod analytics;
pub mod auth;
pub mod backup_s3;
pub mod backups;
pub mod chunks;
pub mod comments;
pub mod content;
pub mod content_suggestions;
pub mod email;
pub mod feed_parser;
pub mod galleries;
pub mod homepage;
pub mod image_process;
pub mod jobs;
pub mod journals;
pub mod like;
pub mod links;
pub mod logged;
pub mod logs;
pub mod markdown;
pub mod media;
pub mod navigation;
pub mod net_guard;
pub mod pages;
pub mod password;
pub mod series;
pub mod settings;
pub mod site_settings;
pub mod storage;
pub mod subscriptions;
pub mod thumbnail;
pub mod tokens;
pub mod totp;
pub mod upload;
pub mod webhooks;
pub mod where_clause;

pub use admin_search::PostgresAdminSearchRepository;
pub use ai::{
    AnthropicProvider, DispatchingAiProvider, OpenAiCompatibleProvider, PostgresAiRequestRepository,
};
pub use analytics::PostgresAnalyticsRepository;
pub use auth::PostgresAuthRepository;
pub use backup_s3::S3BackupRemoteClient;
pub use backups::PostgresBackupRepository;
pub use chunks::PostgresChunkRepository;
pub use comments::PostgresCommentRepository;
pub use content::PostgresContentRepository;
pub use content_suggestions::PostgresContentSuggestionRepository;
pub use email::{LettreEmailSender, PostgresEmailDeliveryRepository};
pub use galleries::PostgresGalleryRepository;
pub use homepage::PostgresHomepageRepository;
pub use jobs::PostgresJobRepository;
pub use journals::PostgresJournalRepository;
pub use like::{escape_like, like_pattern};
pub use links::PostgresLinkRepository;
pub use logs::PostgresLogRepository;
pub use markdown::ComrakMarkdownRenderer;
pub use media::PostgresMediaRepository;
pub use navigation::PostgresNavigationRepository;
pub use pages::PostgresPageRepository;
pub use password::Argon2PasswordHasher;
pub use series::PostgresSeriesRepository;
pub use settings::PostgresSettingRepository;
pub use site_settings::PostgresSiteSettingsRepository;
pub use subscriptions::PostgresSubscriptionRepository;
pub use tokens::PostgresPatRepository;
pub use totp::PostgresTotpRepository;
pub use webhooks::PostgresWebhookRepository;

pub struct PostgresConfig {
    options: PgConnectOptions,
    schema: String,
    /// 慢查询阈值（毫秒）：0 表示关闭；超过阈值的 SQL 以 WARN 级记录
    ///（sqlx 原生 log_slow_statements，走 tracing 管道自动落 server_logs）。
    slow_query_ms: u64,
}

impl PostgresConfig {
    /// 结构化变量（HOST/USERNAME/PASSWORD/NAME）任一存在即走结构化配置，否则回退 DATABASE_URL。
    pub fn from_env() -> anyhow::Result<Self> {
        let schema = env::var("DATABASE_SCHEMA").unwrap_or_else(|_| "public".to_owned());
        validate_schema(&schema)?;
        let slow_query_ms =
            parse_slow_query_ms(env::var("DATABASE_SLOW_QUERY_MS").ok().as_deref())?;

        // 结构化变量与 URL 二选一：结构化任一存在就要求齐全（避免半结构化配置的隐式回退）。
        let structured_names = [
            "DATABASE_HOST",
            "DATABASE_USERNAME",
            "DATABASE_PASSWORD",
            "DATABASE_NAME",
        ];
        let has_structured_config = structured_names
            .iter()
            .any(|name| env::var_os(name).is_some());

        let options = if has_structured_config {
            let host = required_env("DATABASE_HOST")?;
            let port = env::var("DATABASE_PORT")
                .unwrap_or_else(|_| "5432".to_owned())
                .parse::<u16>()
                .context("DATABASE_PORT must be a valid port number")?;
            let username = required_env("DATABASE_USERNAME")?;
            let password = required_env("DATABASE_PASSWORD")?;
            let database = required_env("DATABASE_NAME")?;

            PgConnectOptions::new()
                .host(&host)
                .port(port)
                .username(&username)
                .password(&password)
                .database(&database)
        } else {
            let url = required_env("DATABASE_URL")?;
            PgConnectOptions::from_str(&url)
                .context("DATABASE_URL is not a valid PostgreSQL URL")?
        };

        Ok(Self {
            options,
            schema,
            slow_query_ms,
        })
    }

    /// 业务 Schema 名。
    pub fn schema(&self) -> &str {
        &self.schema
    }

    /// 派生使用自定义 search_path 的配置；集成测试用随机 Schema 隔离数据时，
    /// 需要把基础 Schema 留在 search_path 中，才能解析 citext 等扩展类型。
    pub fn with_search_path(&self, search_path: String) -> Self {
        Self {
            options: self.options.clone(),
            schema: search_path,
            slow_query_ms: self.slow_query_ms,
        }
    }

    /// 连接参数：注入 search_path（业务 Schema）；慢查询阈值 >0 时启用 sqlx 原生 WARN 日志。
    fn options(&self) -> PgConnectOptions {
        let options = self
            .options
            .clone()
            .options([("search_path", self.schema.as_str())]);
        if self.slow_query_ms > 0 {
            options.log_slow_statements(
                log::LevelFilter::Warn,
                std::time::Duration::from_millis(self.slow_query_ms),
            )
        } else {
            options
        }
    }
}

/// 建池（max 10 连接），用定制 options 连接。
pub async fn connect_postgres(config: &PostgresConfig) -> anyhow::Result<PgPool> {
    PgPoolOptions::new()
        .max_connections(10)
        .connect_with(config.options())
        .await
        .context("failed to connect to PostgreSQL")
}

/// CREATE SCHEMA IF NOT EXISTS（Schema 名事先经 validate_schema 白名单校验）。
pub async fn ensure_schema(pool: &PgPool, schema: &str) -> anyhow::Result<()> {
    let statement = format!("CREATE SCHEMA IF NOT EXISTS \"{schema}\"");
    // Schema 名已在调用前经 validate_schema 白名单校验，安全断言绕过 sqlx 0.9 静态字符串检查。
    sqlx::query(sqlx::AssertSqlSafe(statement))
        .execute(pool)
        .await
        .with_context(|| format!("failed to create PostgreSQL schema {schema}"))?;
    Ok(())
}

/// 执行 SQLx Migration。
///
/// Migration 202608010001 使用 `citext` 扩展。并发集成测试共用同一数据库、各自跑
/// Migration 时，多个事务同时 `CREATE EXTENSION IF NOT EXISTS` 会竞争（IF NOT EXISTS
/// 不保证并发安全），且扩展对象会落入执行者 search_path 的首个 Schema（测试里是
/// 随机 Schema，teardown 即被 DROP）。因此这里先取 search_path 的最后一项（测试
/// 约定为 `{test_schema},{base}`，生产连接只有业务 Schema），在 autocommit 下把扩展
/// 固定建到该 Schema，并对并发竞争做重试；Migration 内的 CREATE EXTENSION 随之恒为
/// no-op，已应用库的行为不变。
pub async fn run_migrations(pool: &PgPool) -> anyhow::Result<()> {
    ensure_citext_extension(pool).await?;
    sqlx::migrate!("../../migrations")
        .run(pool)
        .await
        .context("failed to run PostgreSQL migrations")
}

/// 把 citext 扩展固定建到 search_path 末位 Schema（并发竞争重试），规避多事务并发 CREATE EXTENSION 竞争；细节见 run_migrations 文档。
async fn ensure_citext_extension(pool: &PgPool) -> anyhow::Result<()> {
    let (search_path,): (String,) = sqlx::query_as("SHOW search_path")
        .fetch_one(pool)
        .await
        .context("failed to read search_path before creating extensions")?;
    let base_schema = search_path
        .rsplit(',')
        .next()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .context("search_path is empty")?
        .trim_matches('"');

    for attempt in 1..=5 {
        let statement = format!(
            "CREATE EXTENSION IF NOT EXISTS citext WITH SCHEMA \"{}\"",
            base_schema.replace('"', "\"\"")
        );
        // base_schema 来自 PostgreSQL `SHOW search_path` 并已双引号转义。
        match sqlx::query(sqlx::AssertSqlSafe(statement))
            .execute(pool)
            .await
        {
            Ok(_) => return Ok(()),
            Err(error) if attempt < 5 => {
                log::warn!("create citext extension attempt {attempt} failed: {error}; retrying");
                tokio::time::sleep(std::time::Duration::from_millis(100 * attempt)).await;
            }
            Err(error) => {
                return Err(error).context("failed to create citext extension");
            }
        }
    }
    Ok(())
}

/// 读取必填环境变量：未设置或空串时报错（错误信息带变量名）。
fn required_env(name: &str) -> anyhow::Result<String> {
    env::var(name).with_context(|| format!("missing required environment variable {name}"))
}

/// 慢查询阈值解析：未设置默认 500ms；0 关闭；负数/非数字报错。
fn parse_slow_query_ms(value: Option<&str>) -> anyhow::Result<u64> {
    match value {
        None => Ok(500),
        Some(raw) => raw
            .parse::<u64>()
            .context("DATABASE_SLOW_QUERY_MS must be a non-negative integer (milliseconds)"),
    }
}
/// 校验 Schema 名称为简单标识符（字母/数字/下划线），防 SQL 注入。
fn validate_schema(schema: &str) -> anyhow::Result<()> {
    let mut chars = schema.chars();
    let valid_start = chars
        .next()
        .is_some_and(|character| character == '_' || character.is_ascii_alphabetic());
    let valid_rest = chars.all(|character| character == '_' || character.is_ascii_alphanumeric());
    if !valid_start || !valid_rest {
        bail!("DATABASE_SCHEMA must be a simple PostgreSQL identifier")
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::parse_slow_query_ms;

    #[test]
    fn slow_query_ms_defaults_and_boundaries() {
        // 未设置 → 默认 500ms。
        assert_eq!(parse_slow_query_ms(None).unwrap(), 500);
        // 0 → 关闭。
        assert_eq!(parse_slow_query_ms(Some("0")).unwrap(), 0);
        assert_eq!(parse_slow_query_ms(Some("250")).unwrap(), 250);
        // 负数与非法值报错。
        assert!(parse_slow_query_ms(Some("-1")).is_err());
        assert!(parse_slow_query_ms(Some("abc")).is_err());
        assert!(parse_slow_query_ms(Some("")).is_err());
    }
}
