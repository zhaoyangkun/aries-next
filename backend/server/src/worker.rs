//! 后台任务 Worker：轮询 `background_jobs`，执行媒体清理、尺寸补探测、评论通知邮件与文章 Embedding。
//! Markdown 导入由 HTTP 同步流程完成，Worker 遇到该类型直接标 Done，避免任务悬挂。
//! 另承载周期性的过期 Session 物理清理，防止 `admin_sessions` 无限增长。

use std::{
    panic::AssertUnwindSafe,
    time::{Duration, Instant},
};

use aries_core::jobs::{BackgroundJob, JobKind};
use futures_util::{FutureExt, StreamExt};
use tracing::Instrument;

use crate::{log_store::QUIET_INTERNAL_SPAN, state::AppState};

const POLL_INTERVAL: Duration = Duration::from_secs(5);
/// 单次执行处理的最大资产数：限制单任务耗时，剩余资产由下一次清理任务处理。
const BATCH_LIMIT: i64 = 20;
/// 过期 Session 清理周期：每天一次足够，DELETE 谓词走主键外的全表条件，不宜高频。
const SESSION_CLEANUP_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);
/// ERROR 尖峰检测周期：窗口与周期一致（最近 5 分钟的 ERROR 数）。
const SPIKE_CHECK_INTERVAL: Duration = Duration::from_secs(5 * 60);

/// 启动周期轮询任务；只在 `main.rs` 调用，集成测试直接驱动 `run_pending_jobs`。
pub fn spawn(state: AppState) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(POLL_INTERVAL);
        // 启动即视为已清理，首次实际清理发生在一天后；刚跑完 Migration 的库无历史过期 Session。
        let mut last_session_cleanup = Instant::now();
        // 尖峰检测同样跳过启动即时点：首个 5 分钟窗口从启动后算起。
        let mut last_spike_check = Instant::now();
        loop {
            ticker.tick().await;
            run_pending_jobs(&state).await;
            if last_session_cleanup.elapsed() >= SESSION_CLEANUP_INTERVAL {
                cleanup_expired_sessions(&state).await;
                last_session_cleanup = Instant::now();
            }
            if last_spike_check.elapsed() >= SPIKE_CHECK_INTERVAL {
                check_error_spike(&state).await;
                last_spike_check = Instant::now();
            }
        }
    })
}

/// ERROR 尖峰检测：最近 5 分钟 ERROR 数达到阈值打 WARN（Email Adapter 接入后可挂通知通道）。
/// 检测查询包进静默 Span：它每 5 分钟执行一次，属例行噪音；WARN 本身照常记录。
pub async fn check_error_spike(state: &AppState) {
    let threshold = state.config.log_error_spike_threshold;
    if threshold == 0 {
        return;
    }
    let since = time::OffsetDateTime::now_utc() - time::Duration::minutes(5);
    let count = async { state.logs.count_errors_since(since).await }
        .instrument(tracing::info_span!(QUIET_INTERNAL_SPAN))
        .await;
    match count {
        Ok(count) if count >= threshold.max(1) as i64 => {
            tracing::warn!(count, threshold, "error spike detected in server logs");
        }
        Ok(_) => {}
        Err(error) => tracing::error!(error = %error, "failed to check error spike"),
    }
}

/// 领取并执行所有到期的 Pending 任务，直到队列为空。
/// 单个任务失败不影响其他任务：记录 last_error 并按 max_attempts 退避重试；
/// 单个任务 panic 同样被隔离为失败，不会杀死整个轮询循环。
pub async fn run_pending_jobs(state: &AppState) {
    loop {
        // 空轮询每 5s 一次，其 SQL 属例行噪音：包进静默 Span 后三路输出层都不记录；
        // 真正领取到任务后的执行与 finalize 日志不受影响。
        let claimed = state
            .jobs
            .claim_next()
            .instrument(tracing::info_span!(QUIET_INTERNAL_SPAN))
            .await;
        match claimed {
            Ok(Some(job)) => {
                // 任务执行与 finalize 包在同一个 Span 内：span_name=background_job、
                // request_id=job-<id>（复用 server_logs 既有部分索引支持一键链路追踪）、
                // job_id/job_kind 入 fields，任务内的业务日志与 SQL 日志可整体追踪。
                // 不能用 quiet_internal（那是静默例行噪音），任务日志需要被记录。
                let trace_id = format!("job-{}", job.id);
                async {
                    let result = match AssertUnwindSafe(execute(state, &job)).catch_unwind().await {
                        Ok(result) => result,
                        Err(_) => {
                            tracing::error!(
                                job_id = job.id,
                                job_kind = job.kind.as_str(),
                                "background job panicked; marking as failed"
                            );
                            Err("background job panicked".to_owned())
                        }
                    };
                    let outcome = match result {
                        Ok(()) => state.jobs.complete(job.id).await.map_err(|e| e.to_string()),
                        Err(error) => {
                            tracing::error!(
                                job_id = job.id,
                                job_kind = job.kind.as_str(),
                                attempt = job.attempts + 1,
                                max_attempts = job.max_attempts,
                                error = %error,
                                "background job attempt failed"
                            );
                            match state.jobs.fail(job.id, &error).await {
                                Ok(_) => Ok(()),
                                Err(e) => Err(e.to_string()),
                            }
                        }
                    };
                    if let Err(error) = outcome {
                        tracing::error!(
                            error,
                            job_id = job.id,
                            "failed to finalize background job"
                        );
                    }
                }
                .instrument(tracing::info_span!(
                    "background_job",
                    request_id = %trace_id,
                    job_id = job.id,
                    job_kind = job.kind.as_str(),
                ))
                .await;
            }
            Ok(None) => break,
            Err(error) => {
                tracing::error!(error = %error, "failed to claim background job");
                break;
            }
        }
    }
}

/// 物理删除已过期或已撤销的 Session 行；失败仅记日志，不影响任务轮询。
pub async fn cleanup_expired_sessions(state: &AppState) {
    match state.auth.delete_expired_sessions().await {
        Ok(deleted) => {
            if deleted > 0 {
                tracing::info!(deleted, "expired admin sessions physically removed");
            }
        }
        Err(error) => {
            tracing::error!(error = %error, "failed to clean up expired admin sessions");
        }
    }
}

/// 任务分发：按 kind 路由到具体处理器；单任务 panic 由外层 catch_unwind 隔离。
async fn execute(state: &AppState, job: &BackgroundJob) -> Result<(), String> {
    match job.kind {
        JobKind::MediaCleanup => media_cleanup(state).await,
        JobKind::MetadataProbe => metadata_probe(state).await,
        // 导入在 Commit 端点同步完成并直接置 Done；到这里说明是历史遗留任务。
        JobKind::ImportMarkdown => Ok(()),
        // 评论通知由 Background Job 异步发送：payload 携带渲染好的正文，这里负责发送与投递回写。
        JobKind::CommentNotification => comment_notification(state, job).await,
        // 文章 Embedding：发布/更新/取消发布后由 HTTP 层入队，这里完成切分、向量化与入库。
        JobKind::ArticleEmbed => article_embed(state, job).await,
    }
}

/// 单次 embed 调用的最大批大小：限制 Provider 单次请求体积，长文自动分批。
const EMBED_BATCH_SIZE: usize = 16;

/// 文章 Embedding 任务：开关关闭或 Embedding 未配置时不调 Provider（静默完成）；
/// 文章未发布时清除已有 chunks（含 ON DELETE CASCADE 之外的取消发布场景）。
async fn article_embed(state: &AppState, job: &BackgroundJob) -> Result<(), String> {
    let article_id = job
        .payload
        .get("article_id")
        .and_then(|v| v.as_i64())
        .ok_or_else(|| "article_embed payload missing article_id".to_owned())?;

    let settings: aries_core::ai::AiSettings = {
        let record = state
            .settings
            .get_group(aries_core::settings::SettingGroup::Ai)
            .await
            .map_err(|error| error.to_string())?;
        serde_json::from_value(record.payload)
            .map_err(|error| format!("invalid ai settings payload: {error}"))?
    };
    if !settings.features.smart_search {
        tracing::info!(article_id, "article_embed skipped: smart_search disabled");
        return Ok(());
    }
    if !settings.is_embedding_configured() {
        tracing::info!(
            article_id,
            "article_embed skipped: embedding not configured"
        );
        return Ok(());
    }

    let article = state
        .content
        .find_article(article_id)
        .await
        .map_err(|error| error.to_string())?;
    let Some(article) = article else {
        // 文章已删除：chunks 由外键级联清除，任务直接完成。
        return Ok(());
    };
    if article.status != aries_core::content::ArticleStatus::Published {
        state
            .chunks
            .delete_chunks(article_id)
            .await
            .map_err(|error| error.to_string())?;
        return Ok(());
    }

    let chunks = aries_core::chunking::split_markdown(&article.markdown_source);
    if chunks.is_empty() {
        state
            .chunks
            .delete_chunks(article_id)
            .await
            .map_err(|error| error.to_string())?;
        return Ok(());
    }

    // 分批向量化，保持与 chunks 顺序一致后整体替换入库。
    let mut embeddings = Vec::with_capacity(chunks.len());
    for batch in chunks.chunks(EMBED_BATCH_SIZE) {
        let texts: Vec<String> = batch.iter().map(|chunk| chunk.to_embed_text()).collect();
        let mut vectors = state
            .ai
            .embed(&settings, &texts)
            .await
            .map_err(|error| error.to_string())?;
        if vectors.len() != texts.len() {
            return Err(format!(
                "embedding provider returned {} vectors for {} texts",
                vectors.len(),
                texts.len()
            ));
        }
        embeddings.append(&mut vectors);
    }
    state
        .chunks
        .replace_chunks(article_id, &chunks, &embeddings)
        .await
        .map_err(|error| error.to_string())?;
    tracing::info!(article_id, chunks = chunks.len(), "article embedded");
    Ok(())
}

/// 物理清除已软删除且零引用的资产：先在事务内复核引用并删除数据库行，成功后再删存储对象。
/// 顺序不可调换：若先删文件，purge 随后返回 Referenced 会造成已发布内容引用坏图。
async fn media_cleanup(state: &AppState) -> Result<(), String> {
    let purgeable = state
        .media
        .list_purgeable(BATCH_LIMIT)
        .await
        .map_err(|error| error.to_string())?;
    for asset in purgeable {
        // purge 在事务内复核引用数；被并发引用的资产会返回 Referenced，
        // 此时存储对象必须保持完好，不得触碰。
        match state.media.purge(asset.id).await {
            Ok(()) => {}
            Err(aries_core::media::MediaError::Referenced { .. }) => continue,
            // 行已被并发清理（含资产被恢复引用导致 status 变化）：对象归属不明，跳过删除，
            // 宁可留下孤儿文件也不误删仍被引用的对象。
            Err(aries_core::media::MediaError::NotFound) => continue,
            Err(error) => return Err(error.to_string()),
        }
        // 数据库行已删；存储对象删除失败只产生无害的孤儿文件，记日志即可，不阻断任务。
        if let Err(error) = state.storage.delete(&asset.object_key).await {
            tracing::error!(
                error = %error,
                asset_id = asset.id,
                object_key = %asset.object_key,
                "media asset purged from database but storage object deletion failed; orphan file left behind"
            );
        }
    }
    Ok(())
}

/// 评论通知任务：payload 携带入队时渲染好的正文与 delivery_id，这里只负责发送与投递状态回写。
/// 瞬时失败返回 Err 交给 Job 既有退避重试（30s、最多 max_attempts 次）；
/// 永久失败/未配置标记投递终态后直接完成，不浪费重试。
async fn comment_notification(state: &AppState, job: &BackgroundJob) -> Result<(), String> {
    // 历史遗留任务（Email Adapter 接入前入队的）没有 delivery_id：记录后直接完成。
    let Some(delivery_id) = job.payload.get("delivery_id").and_then(|v| v.as_i64()) else {
        tracing::info!(
            comment_id = job
                .payload
                .get("comment_id")
                .and_then(|v| v.as_i64())
                .unwrap_or(0),
            "legacy comment notification job without delivery_id; skipping"
        );
        return Ok(());
    };
    let recipient = job
        .payload
        .get("recipient_email")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_owned();
    let subject = job
        .payload
        .get("subject")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_owned();
    let text = job
        .payload
        .get("text")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_owned();
    let html = job
        .payload
        .get("html")
        .and_then(|v| v.as_str())
        .map(str::to_owned);
    if recipient.is_empty() || subject.is_empty() || text.is_empty() {
        state
            .email_deliveries
            .mark_failed(delivery_id, "comment_notification payload incomplete")
            .await
            .map_err(|error| error.to_string())?;
        return Ok(());
    }

    let settings = crate::notify::load_email_settings(state).await?;
    if !settings.enabled {
        // 配置变更前重试无意义：标记终态失败，管理端可在投递列表中看到原因。
        state
            .email_deliveries
            .mark_failed(delivery_id, "email not configured")
            .await
            .map_err(|error| error.to_string())?;
        return Ok(());
    }

    let message = aries_core::email::EmailMessage {
        to: recipient,
        subject,
        text,
        html,
    };
    match state.email.send(&settings, &message).await {
        Ok(()) => {
            state
                .email_deliveries
                .mark_sent(delivery_id)
                .await
                .map_err(|error| error.to_string())?;
            Ok(())
        }
        Err(error @ aries_core::email::EmailError::Transient(_)) => {
            state
                .email_deliveries
                .record_attempt(delivery_id, &error.to_string())
                .await
                .map_err(|error| error.to_string())?;
            Err(error.to_string())
        }
        Err(error) => {
            // NotConfigured / Permanent：终态，不重试。
            state
                .email_deliveries
                .mark_failed(delivery_id, &error.to_string())
                .await
                .map_err(|error| error.to_string())?;
            Ok(())
        }
    }
}
/// 尺寸回填任务：探测缺少宽高信息的活跃图片并回写结果。
async fn metadata_probe(state: &AppState) -> Result<(), String> {
    let missing = state
        .media
        .list_missing_dimensions(BATCH_LIMIT)
        .await
        .map_err(|error| error.to_string())?;
    // 单个资产探测失败（如存储对象缺失/损坏）只记 WARN 并继续处理下一个，
    // 与 media_cleanup 的孤儿文件处理哲学一致：坏资产不得让整个 job 失败。
    // buffered 限流并发读取存储对象，避免 S3 等远程存储下 20 个资产串行排队。
    let results: Vec<Result<(), String>> = futures_util::stream::iter(missing)
        .map(|asset| probe_asset_dimensions(state, asset))
        .buffered(4)
        .collect()
        .await;
    for result in results {
        result?;
    }
    Ok(())
}

/// 探测单个资产的尺寸并回写；存储读取失败记 WARN 跳过（Ok），
/// 只有尺寸回写失败才返回 Err 让 job 失败重试。
async fn probe_asset_dimensions(
    state: &AppState,
    asset: aries_core::media::MediaAsset,
) -> Result<(), String> {
    let bytes = match state.storage.get(&asset.object_key).await {
        Ok(Some(bytes)) => bytes,
        Ok(None) => return Ok(()),
        Err(error) => {
            tracing::warn!(
                error = %error,
                asset_id = asset.id,
                object_key = %asset.object_key,
                "metadata probe failed to read storage object; skipping asset"
            );
            return Ok(());
        }
    };
    if let Some((width, height)) = aries_infra::upload::probe_dimensions(&bytes) {
        state
            .media
            .update_dimensions(asset.id, width, height)
            .await
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}
