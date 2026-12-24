//! 运行日志 Repository 的 PostgreSQL 实现。
//! 查询条件统一经 `QueryBuilder` 参数化组装，避免手工维护占位符序号；
//! tail 查询保持裸 sqlx（不包参数日志），由调用方在静默 Span 中消音。

use std::collections::BTreeMap;

use aries_core::logs::{
    HttpStatusFilter, LogEntry, LogError, LogFilter, LogLevelCounts, LogList, LogRepository,
    LogStatsBucket, LogStatsResult,
};
use async_trait::async_trait;
use sqlx::{PgPool, Postgres, QueryBuilder};
use time::OffsetDateTime;

#[derive(Clone)]
pub struct PostgresLogRepository {
    pool: PgPool,
}

impl PostgresLogRepository {
    /// 新建仓储实例，持有连接池。
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// SQLx 错误到 LogError 的映射（存储故障记日志后归为 StoreUnavailable）。
fn map_sqlx(error: sqlx::Error) -> LogError {
    tracing::error!(error = %error, "log repository operation failed");
    LogError::StoreUnavailable
}

const LOG_ENTRY_COLUMNS: &str = "id, ts, level, target, message, span_name, request_id, fields";

/// 连续补零直方图的最大分桶数上限（防御超长自定义时间跨度）。
const MAX_HISTOGRAM_BUCKETS: i64 = 120;

type LogRow = (
    i64,
    OffsetDateTime,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    serde_json::Value,
);

/// `server_logs` 行转领域日志条目（fields JSON 原样透传）。
fn row_to_entry(
    (id, ts, level, target, message, span_name, request_id, fields): LogRow,
) -> LogEntry {
    LogEntry {
        id,
        ts,
        level,
        target,
        message,
        span_name,
        request_id,
        fields,
    }
}

/// 向 `QueryBuilder` 写入统一的 `WHERE true AND ...` 参数化过滤条件。
/// `include_levels` 为 `false` 时跳过级别过滤，用于计算同筛选窗口下的各级别分面计数。
fn push_filter_where(qb: &mut QueryBuilder<Postgres>, filter: &LogFilter, include_levels: bool) {
    qb.push(" WHERE true");
    if include_levels && let Some(ref levels) = filter.levels {
        qb.push(" AND level = ANY(");
        qb.push_bind(levels);
        qb.push(")");
    }
    if let Some(ref target) = filter.target {
        qb.push(" AND target = ");
        qb.push_bind(target);
    }
    if let Some(ref prefix) = filter.target_prefix {
        // 模块前缀匹配：命中精确模块本身或其子模块（`prefix::*`），并转义 LIKE 通配符。
        let pattern = format!("{}::%", crate::like::escape_like(prefix));
        qb.push(" AND (target = ");
        qb.push_bind(prefix);
        qb.push(" OR target LIKE ");
        qb.push_bind(pattern);
        qb.push(" ESCAPE '\\')");
    }
    if !filter.exclude_targets.is_empty() {
        qb.push(" AND NOT (target = ANY(");
        qb.push_bind(&filter.exclude_targets);
        qb.push("))");
    }
    if let Some(ref keyword) = filter.keyword {
        // 同时匹配 fields 的 JSON 文本：SQL 语句、HTTP 路径等都在 fields 里。
        qb.push(" AND (message ILIKE ");
        qb.push_bind(keyword);
        qb.push(" ESCAPE '\\' OR fields::text ILIKE ");
        qb.push_bind(keyword);
        qb.push(" ESCAPE '\\')");
    }
    if let Some(ref request_id) = filter.request_id {
        qb.push(" AND request_id = ");
        qb.push_bind(request_id);
    }
    if filter.slow_only {
        qb.push(
            " AND (message = 'slow request' \
             OR (target = 'sqlx::query' AND level IN ('WARN', 'ERROR')))",
        );
    }
    if let Some(status) = filter.http_status {
        match status {
            HttpStatusFilter::Exact(code) => {
                qb.push(" AND (fields->>'status' ~ '^[0-9]{3}$' AND (fields->>'status')::int = ");
                qb.push_bind(i32::from(code));
                qb.push(")");
            }
            HttpStatusFilter::Range(min, max) => {
                qb.push(
                    " AND (fields->>'status' ~ '^[0-9]{3}$' AND (fields->>'status')::int BETWEEN ",
                );
                qb.push_bind(i32::from(min));
                qb.push(" AND ");
                qb.push_bind(i32::from(max));
                qb.push(")");
            }
        }
    }
    if let Some(start) = filter.start {
        qb.push(" AND ts >= ");
        qb.push_bind(start);
    }
    if let Some(end) = filter.end {
        qb.push(" AND ts < ");
        qb.push_bind(end);
    }
}

/// 根据时间窗口跨度选择易读的分桶步长（秒），并确保总桶数不超过 `MAX_HISTOGRAM_BUCKETS`。
fn pick_bucket_seconds(span_seconds: i64) -> i64 {
    let base = match span_seconds {
        ..=1_800 => 60,            // ≤30 分钟：1 分钟
        1_801..=7_200 => 300,      // ≤2 小时：5 分钟
        7_201..=21_600 => 600,     // ≤6 小时：10 分钟
        21_601..=86_400 => 1_800,  // ≤24 小时：30 分钟
        86_401..=172_800 => 3_600, // ≤48 小时：1 小时
        _ => 86_400,               // >48 小时：1 天
    };
    if span_seconds / base <= MAX_HISTOGRAM_BUCKETS {
        base
    } else {
        // 超大自定义区间向上取整到整分钟，避免生成过多空桶。
        let min_step = (span_seconds + MAX_HISTOGRAM_BUCKETS - 1) / MAX_HISTOGRAM_BUCKETS;
        ((min_step + 59) / 60) * 60
    }
}

#[async_trait]
impl LogRepository for PostgresLogRepository {
    /// 分页查询：keyset 游标（ts, id）元组比较走复合索引；首页并行查询总数与数据，
    /// 游标翻页跳过总数聚合，由调用方复用首页结果。
    async fn list(
        &self,
        filter: &LogFilter,
        page: u32,
        page_size: u32,
        order_asc: bool,
        cursor: Option<(OffsetDateTime, i64)>,
    ) -> Result<LogList, LogError> {
        let order_dir = if order_asc { "ASC" } else { "DESC" };

        let mut count_qb = cursor
            .is_none()
            .then(|| QueryBuilder::<Postgres>::new("SELECT COUNT(*) FROM server_logs"));
        if let Some(qb) = count_qb.as_mut() {
            push_filter_where(qb, filter, true);
        }
        let count_query = count_qb.as_mut().map(|qb| qb.build_query_scalar::<i64>());

        let mut data_qb =
            QueryBuilder::<Postgres>::new(format!("SELECT {LOG_ENTRY_COLUMNS} FROM server_logs"));
        push_filter_where(&mut data_qb, filter, true);
        // 元组比较 (ts, id) < (...) 走 server_logs_ts_id_idx 复合索引，游标模式下忽略 page。
        if let Some((cursor_ts, cursor_id)) = cursor {
            data_qb.push(" AND (ts, id) < (");
            data_qb.push_bind(cursor_ts);
            data_qb.push(", ");
            data_qb.push_bind(cursor_id);
            data_qb.push(")");
        }
        let offset = if cursor.is_some() {
            0
        } else {
            i64::from(page.saturating_sub(1) * page_size)
        };
        data_qb.push(format!(" ORDER BY ts {order_dir}, id {order_dir} LIMIT "));
        data_qb.push_bind(i64::from(page_size));
        data_qb.push(" OFFSET ");
        data_qb.push_bind(offset);
        let data_query = data_qb.build_query_as::<LogRow>();

        let (total, rows) = tokio::try_join!(
            async {
                match count_query {
                    Some(query) => query
                        .fetch_one(&self.pool)
                        .await
                        .map(Some)
                        .map_err(map_sqlx),
                    None => Ok(None),
                }
            },
            async { data_query.fetch_all(&self.pool).await.map_err(map_sqlx) },
        )?;

        Ok(LogList {
            items: rows.into_iter().map(row_to_entry).collect(),
            total,
            page,
            page_size,
        })
    }

    /// 上下文锚点查询：锚点行 + 前后各 context 条；忽略分页与时间筛选，正序返回。
    async fn list_around(
        &self,
        filter: &LogFilter,
        around_id: i64,
        context: u32,
    ) -> Result<LogList, LogError> {
        // 锚点行必须存在；LOG_ENTRY_COLUMNS 为编译期常量列名，查询参数仍走 $1 绑定。
        let anchor = sqlx::query_as::<_, LogRow>(sqlx::AssertSqlSafe(format!(
            "SELECT {LOG_ENTRY_COLUMNS} FROM server_logs WHERE id = $1"
        )))
        .bind(around_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_sqlx)?
        .ok_or(LogError::NotFound)?;
        let anchor_ts = anchor.1;

        // 上下文模式显式忽略 start/end，保留其余筛选（如 exclude_targets）。
        let mut ctx_filter = filter.clone();
        ctx_filter.start = None;
        ctx_filter.end = None;

        // 前半段：早于锚点，倒序取后反转。
        let mut before_qb =
            QueryBuilder::<Postgres>::new(format!("SELECT {LOG_ENTRY_COLUMNS} FROM server_logs"));
        push_filter_where(&mut before_qb, &ctx_filter, true);
        before_qb.push(" AND (ts < ");
        before_qb.push_bind(anchor_ts);
        before_qb.push(" OR (ts = ");
        before_qb.push_bind(anchor_ts);
        before_qb.push(" AND id < ");
        before_qb.push_bind(around_id);
        before_qb.push(")) ORDER BY ts DESC, id DESC LIMIT ");
        before_qb.push_bind(i64::from(context));
        let before_rows = before_qb
            .build_query_as::<LogRow>()
            .fetch_all(&self.pool)
            .await
            .map_err(map_sqlx)?;

        // 后半段：晚于锚点。
        let mut after_qb =
            QueryBuilder::<Postgres>::new(format!("SELECT {LOG_ENTRY_COLUMNS} FROM server_logs"));
        push_filter_where(&mut after_qb, &ctx_filter, true);
        after_qb.push(" AND (ts > ");
        after_qb.push_bind(anchor_ts);
        after_qb.push(" OR (ts = ");
        after_qb.push_bind(anchor_ts);
        after_qb.push(" AND id > ");
        after_qb.push_bind(around_id);
        after_qb.push(")) ORDER BY ts ASC, id ASC LIMIT ");
        after_qb.push_bind(i64::from(context));
        let after_rows = after_qb
            .build_query_as::<LogRow>()
            .fetch_all(&self.pool)
            .await
            .map_err(map_sqlx)?;

        let mut items: Vec<LogEntry> = before_rows.into_iter().rev().map(row_to_entry).collect();
        items.push(row_to_entry(anchor));
        items.extend(after_rows.into_iter().map(row_to_entry));

        Ok(LogList {
            total: Some(items.len() as i64),
            page: 1,
            page_size: context,
            items,
        })
    }

    /// 级别趋势分桶：连续时间轴补零 + 联动筛选条件，附同窗口忽略级别条件后的分面总计。
    async fn stats(&self, filter: &LogFilter, hours: u32) -> Result<LogStatsResult, LogError> {
        let now = OffsetDateTime::now_utc();
        let (window_start, window_end, step_seconds, has_explicit_end) = if hours == 0
            && filter.start.is_none()
        {
            let end = filter.end.unwrap_or(now);
            let start =
                sqlx::query_scalar::<_, Option<OffsetDateTime>>("SELECT MIN(ts) FROM server_logs")
                    .fetch_one(&self.pool)
                    .await
                    .map_err(map_sqlx)?
                    .unwrap_or(end);
            let span = (end - start).whole_seconds().max(60);
            (start, end, pick_bucket_seconds(span), filter.end.is_some())
        } else {
            match (filter.start, filter.end) {
                (Some(start), Some(end)) if end > start => {
                    let span = (end - start).whole_seconds().max(60);
                    (start, end, pick_bucket_seconds(span), true)
                }
                _ => {
                    let end = filter.end.unwrap_or(now);
                    let start = filter
                        .start
                        .unwrap_or_else(|| end - time::Duration::hours(i64::from(hours)));
                    let step = if hours <= 48 { 3_600 } else { 86_400 };
                    (start, end, step, filter.end.is_some())
                }
            }
        };

        let mut effective_filter = filter.clone();
        if effective_filter.start.is_none() {
            effective_filter.start = Some(window_start);
        }
        // 统计聚合与补零时间轴共用同一右边界，避免未来时间戳生成额外桶。
        effective_filter.end = Some(window_end);

        let mut qb =
            QueryBuilder::<Postgres>::new("SELECT to_timestamp(floor(extract(epoch from ts) / ");
        qb.push_bind(step_seconds as f64);
        qb.push(") * ");
        qb.push_bind(step_seconds as f64);
        qb.push(") AS bucket, level, COUNT(*) FROM server_logs");
        push_filter_where(&mut qb, &effective_filter, true);
        qb.push(" GROUP BY 1, 2 ORDER BY 1");

        let rows = qb
            .build_query_as::<(OffsetDateTime, String, i64)>()
            .fetch_all(&self.pool)
            .await
            .map_err(map_sqlx)?;

        // 连续补零时间轴：避免稀疏日志时段柱状图被拉伸错位。
        let first_epoch = window_start.unix_timestamp().div_euclid(step_seconds) * step_seconds;
        let end_anchor = if has_explicit_end {
            (window_end.unix_timestamp() - 1).max(window_start.unix_timestamp())
        } else {
            window_end.unix_timestamp()
        };
        let last_epoch = end_anchor.div_euclid(step_seconds) * step_seconds;

        let mut bucket_map: BTreeMap<i64, LogLevelCounts> = BTreeMap::new();
        let mut cursor = first_epoch;
        let mut inserted = 0_i64;
        while cursor <= last_epoch && inserted <= MAX_HISTOGRAM_BUCKETS + 2 {
            bucket_map.insert(cursor, LogLevelCounts::default());
            cursor += step_seconds;
            inserted += 1;
        }
        for (bucket_ts, level, count) in rows {
            let aligned = bucket_ts.unix_timestamp().div_euclid(step_seconds) * step_seconds;
            bucket_map
                .entry(aligned)
                .or_default()
                .accumulate(&level, count);
        }

        let mut buckets = Vec::with_capacity(bucket_map.len());
        let mut buckets_total = LogLevelCounts::default();
        for (epoch, counts) in bucket_map {
            buckets_total.merge(&counts);
            let bucket = OffsetDateTime::from_unix_timestamp(epoch).unwrap_or(window_start);
            buckets.push(LogStatsBucket { bucket, counts });
        }

        // 分面级别计数：无级别过滤时直接复用分桶汇总（零额外查询）；
        // 有级别过滤时忽略 levels 再聚合一次，让前端 5 张级别芯片都保留可选数量提示。
        let level_counts = if effective_filter.levels.is_none() {
            buckets_total
        } else {
            let mut facet_qb =
                QueryBuilder::<Postgres>::new("SELECT level, COUNT(*) FROM server_logs");
            push_filter_where(&mut facet_qb, &effective_filter, false);
            facet_qb.push(" GROUP BY level");
            let facet_rows = facet_qb
                .build_query_as::<(String, i64)>()
                .fetch_all(&self.pool)
                .await
                .map_err(map_sqlx)?;
            let mut counts = LogLevelCounts::default();
            for (level, count) in facet_rows {
                counts.accumulate(&level, count);
            }
            counts
        };

        Ok(LogStatsResult {
            bucket_seconds: step_seconds as u64,
            buckets,
            level_counts,
        })
    }

    /// 导出查询：按筛选与排序取前 `limit` 条（跳过 COUNT）。
    async fn list_for_export(
        &self,
        filter: &LogFilter,
        order_asc: bool,
        limit: u32,
    ) -> Result<Vec<LogEntry>, LogError> {
        let order_dir = if order_asc { "ASC" } else { "DESC" };
        let mut qb =
            QueryBuilder::<Postgres>::new(format!("SELECT {LOG_ENTRY_COLUMNS} FROM server_logs"));
        push_filter_where(&mut qb, filter, true);
        qb.push(format!(" ORDER BY ts {order_dir}, id {order_dir} LIMIT "));
        qb.push_bind(i64::from(limit));
        let rows = qb
            .build_query_as::<LogRow>()
            .fetch_all(&self.pool)
            .await
            .map_err(map_sqlx)?;
        Ok(rows.into_iter().map(row_to_entry).collect())
    }

    /// 日志来源模块列表（筛选下拉，LIMIT 200）。
    async fn list_targets(&self) -> Result<Vec<String>, LogError> {
        sqlx::query_scalar::<_, String>(
            "SELECT DISTINCT target FROM server_logs ORDER BY 1 LIMIT 200",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx)
    }

    /// 实时 tail 的起始游标：当前最大 id。
    async fn tail_anchor(&self) -> Result<i64, LogError> {
        sqlx::query_scalar::<_, i64>("SELECT COALESCE(MAX(id), 0) FROM server_logs")
            .fetch_one(&self.pool)
            .await
            .map_err(map_sqlx)
    }

    /// 实时 tail 轮询：取 id 大于游标的新行（正序）。
    async fn tail_poll(
        &self,
        filter: &LogFilter,
        after_id: i64,
        limit: i64,
    ) -> Result<Vec<LogEntry>, LogError> {
        let mut qb =
            QueryBuilder::<Postgres>::new(format!("SELECT {LOG_ENTRY_COLUMNS} FROM server_logs"));
        push_filter_where(&mut qb, filter, true);
        qb.push(" AND id > ");
        qb.push_bind(after_id);
        qb.push(" ORDER BY id ASC LIMIT ");
        qb.push_bind(limit);
        let rows = qb
            .build_query_as::<LogRow>()
            .fetch_all(&self.pool)
            .await
            .map_err(map_sqlx)?;
        Ok(rows.into_iter().map(row_to_entry).collect())
    }

    /// 指定时间点以来的 ERROR 计数（尖峰检测）。
    async fn count_errors_since(&self, since: OffsetDateTime) -> Result<i64, LogError> {
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM server_logs WHERE level = 'ERROR' AND ts > $1",
        )
        .bind(since)
        .fetch_one(&self.pool)
        .await
        .map_err(map_sqlx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pick_bucket_seconds_scales_with_window_span() {
        assert_eq!(pick_bucket_seconds(900), 60);
        assert_eq!(pick_bucket_seconds(3_600), 300);
        assert_eq!(pick_bucket_seconds(21_600), 600);
        assert_eq!(pick_bucket_seconds(86_400), 1_800);
        assert_eq!(pick_bucket_seconds(172_800), 3_600);
        assert_eq!(pick_bucket_seconds(7 * 86_400), 86_400);
        // 超长跨度（如 1 年）动态放大步长，总桶数受控在 MAX_HISTOGRAM_BUCKETS 内。
        let year_step = pick_bucket_seconds(365 * 86_400);
        assert!(365 * 86_400 / year_step <= MAX_HISTOGRAM_BUCKETS);
    }
}
