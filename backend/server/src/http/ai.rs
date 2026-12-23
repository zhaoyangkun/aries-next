//! Admin AI 端点：编辑器助手（rewrite/summary/metadata，SSE 流式）+ 用量审计查询。
//! 端点挂在 /api/admin/ai 下：Session Cookie 的 Path 限定 /api/admin，
//! 挂在别处浏览器不会带 Cookie；同时自动获得 admin_router 的 Origin 校验。
//! AI 只做建议，不自动 Publish/Delete/Approve（Phase 08 §3）。

use std::convert::Infallible;
use std::time::{Duration, Instant};

use aries_core::ai::{
    AiChatRequest, AiError, AiFeature, AiRequestListQuery, AiRequestStatus, AiSettings,
    AiStreamEvent, AiUsage, NewAiRequest,
};
use aries_core::ai_prompts;
use aries_core::auth::{AuditEvent, Permission};
use aries_core::settings::SettingGroup;
use axum::{
    Json, Router,
    extract::{Query, State},
    response::sse::{Event, Sse},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use tokio::sync::mpsc;

use crate::state::AppState;

use super::{auth::CurrentUser, error::ApiError, extract::ApiJson};

/// 编辑器助手限流：每用户每分钟 10 次（内存滑动窗口，进程重启清零）。
const AI_RATE_LIMIT: usize = 10;
const AI_RATE_WINDOW: Duration = Duration::from_secs(60);
/// 输入长度上限：防止超长正文刷 Token 费用。
/// 正文类功能（摘要/SEO/标签/导读）上限按字符计：中文技术长文（含代码块）常超 2 万字，
/// 60k 字符约对应主流模型 60k Token 量级的输入上限，超出应明确报错而非静默截断。
const MAX_SNIPPET_LENGTH: usize = 8_000;
const MAX_CONTENT_LENGTH: usize = 60_000;

/// 注册 AI 端点：编辑器助手（SSE 流式）、模型列表、用量审计（挂载在 `/api/admin` 与 `/api/ai` 下）。
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/ai/editor/rewrite", post(editor_rewrite))
        .route("/ai/editor/summary", post(editor_summary))
        .route("/ai/editor/metadata", post(editor_metadata))
        .route("/ai/editor/tags", post(editor_tags))
        .route("/ai/editor/brief", post(editor_brief))
        .route("/ai/models", get(list_ai_models))
        .route("/ai/usage", get(list_ai_usage))
}

// ============================================================
// 设置加载与门禁
// ============================================================

/// 加载 AI 设置并做门禁：未启用 → 403，未配置 → 400，Feature 关闭 → 403。
/// 设置按请求实时读取，settings 更新后下一次请求即生效（无需重启重建 Provider）。
pub(super) async fn load_ai_settings(
    state: &AppState,
    feature_toggle: bool,
) -> Result<AiSettings, ApiError> {
    let record = state.settings.get_group(SettingGroup::Ai).await?;
    let settings: AiSettings =
        serde_json::from_value(record.payload).map_err(|_| ApiError::internal())?;
    if !settings.enabled {
        return Err(AiError::Disabled.into());
    }
    if !feature_toggle {
        return Err(AiError::FeatureDisabled.into());
    }
    if !settings.is_configured() {
        return Err(AiError::Unconfigured.into());
    }
    Ok(settings)
}

// ============================================================
// SSE 事件格式（与前端约定）
// ============================================================

/// 出站 SSE 事件：start → delta* → usage? → done；失败时 error 终止。
enum SseOut {
    Start,
    Delta(String),
    Usage(AiUsage),
    Done,
    Error(&'static str),
}

impl SseOut {
    /// 领域事件 → SSE 事件（事件名与前端协议约定：start/delta/usage/done/error）。
    fn into_event(self, feature: AiFeature, model: &str) -> Event {
        match self {
            Self::Start => Event::default().event("start").data(
                serde_json::json!({
                    "feature": feature.as_str(),
                    "model": model,
                    "prompt_version": ai_prompts::PROMPT_VERSION,
                })
                .to_string(),
            ),
            Self::Delta(text) => Event::default()
                .event("delta")
                .data(serde_json::json!({ "text": text }).to_string()),
            Self::Usage(usage) => Event::default()
                .event("usage")
                .data(serde_json::to_string(&usage).unwrap_or_default()),
            Self::Done => Event::default().event("done").data("{}"),
            Self::Error(code) => Event::default()
                .event("error")
                .data(serde_json::json!({ "code": code }).to_string()),
        }
    }
}

/// 一次流式编辑器请求的完整上下文（收敛参数，避免过长签名）。
struct EditorStreamJob {
    state: AppState,
    feature: AiFeature,
    settings: AiSettings,
    request: AiChatRequest,
    operator_id: i64,
    input_len: usize,
    validate_json_output: bool,
    sender: mpsc::Sender<Result<Event, Infallible>>,
}

/// 驱动一次流式 AI 请求：启动事件 → 转发 Provider 增量 → 收尾（done/error）→ 落审计。
/// metadata 类 Feature 在 done 前校验累积文本为合法 JSON，不合格按 invalid_output 失败处理。
async fn run_editor_stream(job: EditorStreamJob) {
    let EditorStreamJob {
        state,
        feature,
        settings,
        request,
        operator_id,
        input_len,
        validate_json_output,
        sender,
    } = job;
    let started = Instant::now();
    let model = settings.model.clone().unwrap_or_default();

    let send = |event: SseOut| {
        let sender = sender.clone();
        let model = model.clone();
        async move {
            sender
                .send(Ok(event.into_event(feature, &model)))
                .await
                .is_ok()
        }
    };

    if !send(SseOut::Start).await {
        return record_ai_request(
            &state,
            build_ai_request(
                feature,
                &model,
                started,
                None,
                AiRequestStatus::Cancelled,
                None,
                Some(operator_id),
            ),
        )
        .await;
    }

    let (inner_tx, mut inner_rx) = mpsc::channel::<AiStreamEvent>(64);
    let provider = state.ai.clone();
    let provider_settings = settings.clone();
    let provider_handle = tokio::spawn(async move {
        provider
            .chat_stream(&provider_settings, request, inner_tx)
            .await
    });

    let mut accumulated = String::new();
    let mut usage: Option<AiUsage> = None;
    let mut failure: Option<AiError> = None;
    let mut cancelled = false;

    while let Some(event) = inner_rx.recv().await {
        let out = match event {
            AiStreamEvent::Delta(delta) => {
                accumulated.push_str(&delta);
                SseOut::Delta(delta)
            }
            AiStreamEvent::Usage(value) => {
                usage = Some(value);
                SseOut::Usage(value)
            }
            AiStreamEvent::Done => break,
        };
        if !send(out).await {
            // 客户端断开：取消流，落 cancelled 审计。
            cancelled = true;
            provider_handle.abort();
            break;
        }
    }

    if !cancelled && failure.is_none() {
        match provider_handle.await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => failure = Some(error),
            Err(_) => failure = Some(AiError::ProviderFailed),
        }
    }

    // metadata：Provider 必须输出合法 JSON，服务端校验通过才发 done。
    if !cancelled
        && failure.is_none()
        && validate_json_output
        && serde_json::from_str::<serde_json::Value>(accumulated.trim()).is_err()
    {
        failure = Some(AiError::InvalidOutput);
    }

    let (status, terminal) = if cancelled {
        (AiRequestStatus::Cancelled, None)
    } else if let Some(error) = &failure {
        let code = match error {
            AiError::Timeout => "AI_PROVIDER_TIMEOUT",
            AiError::RateLimited => "AI_RATE_LIMITED",
            AiError::InvalidOutput => "AI_INVALID_OUTPUT",
            _ => "AI_PROVIDER_FAILED",
        };
        (AiRequestStatus::Failed, Some(SseOut::Error(code)))
    } else {
        (AiRequestStatus::Success, Some(SseOut::Done))
    };
    if let Some(event) = terminal {
        let _ = send(event).await;
    }

    let error_category = failure.as_ref().map(|error| error.category().to_owned());
    record_ai_request(
        &state,
        build_ai_request(
            feature,
            &model,
            started,
            usage,
            status,
            error_category,
            Some(operator_id),
        ),
    )
    .await;
    write_ai_audit(&state, operator_id, feature, input_len, status).await;
}

/// 组装审计记录（latency 从 started 算起）。
fn build_ai_request(
    feature: AiFeature,
    model: &str,
    started: Instant,
    usage: Option<AiUsage>,
    status: AiRequestStatus,
    error_category: Option<String>,
    operator_user_id: Option<i64>,
) -> NewAiRequest {
    let usage = usage.unwrap_or_default();
    NewAiRequest {
        feature,
        operator_user_id,
        model: model.to_owned(),
        status,
        prompt_tokens: usage.prompt_tokens,
        completion_tokens: usage.completion_tokens,
        latency_ms: i32::try_from(started.elapsed().as_millis()).unwrap_or(i32::MAX),
        error_category,
    }
}

/// 记录 AI 请求审计；审计失败只记日志，不中断主流程。
async fn record_ai_request(state: &AppState, request: NewAiRequest) {
    if let Err(error) = state.ai_requests.record(request).await {
        // 审计写入失败只记日志，不影响已完成的流式响应。
        tracing::warn!(error = %error, "failed to record ai request");
    }
}

/// 写 AI 审计事件（best-effort：失败只记日志）。
async fn write_ai_audit(
    state: &AppState,
    operator_id: i64,
    feature: AiFeature,
    input_len: usize,
    status: AiRequestStatus,
) {
    // Audit 不保存完整 Prompt：只记录输入长度与 Hash（Phase 08 §6）。
    let event = AuditEvent {
        actor_user_id: Some(operator_id),
        action: format!("ai.{feature}"),
        target_type: "ai_request".to_owned(),
        target_id: None,
        metadata: serde_json::json!({
            "input_len": input_len,
            "status": status.as_str(),
        }),
    };
    if let Err(error) = state.auth.write_audit(event).await {
        tracing::warn!(error = %error, "failed to write ai audit");
    }
}

// ============================================================
// 编辑器助手端点
// ============================================================

#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[schema(
    title = "AiRewriteRequest",
    description = "编辑器改写入参：选中的 Markdown 片段（trim 后 1–8000 字符）。"
)]
struct RewriteRequest {
    /// 选中的 Markdown 片段。
    text: String,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[schema(
    title = "AiArticleContextRequest",
    description = "文章上下文入参：标题 + 正文 Markdown，合计 1–60000 字符。"
)]
struct SummaryRequest {
    /// 文章标题。
    title: String,
    /// 正文 Markdown；标题 + 正文合计不超过 60000 字符。
    content: String,
}

/// 构造 AI SSE 响应：包装流事件为标准 SSE 格式（delta/usage/error/done）。
fn ai_sse_response(
    state: AppState,
    feature: AiFeature,
    settings: AiSettings,
    request: AiChatRequest,
    operator_id: i64,
    input_len: usize,
    validate_json_output: bool,
) -> Response {
    let (tx, mut rx) = mpsc::channel::<Result<Event, Infallible>>(64);
    tokio::spawn(run_editor_stream(EditorStreamJob {
        state,
        feature,
        settings,
        request,
        operator_id,
        input_len,
        validate_json_output,
        sender: tx,
    }));
    Sse::new(futures_util::stream::poll_fn(move |cx| rx.poll_recv(cx))).into_response()
}

/// 编辑器 AI 调用的公共准备：总开关/feature 开关/配置完整性校验与 Prompt 组装。
async fn prepare_editor_call(
    state: &AppState,
    current: &CurrentUser,
    input_len: usize,
    max_len: usize,
) -> Result<AiSettings, ApiError> {
    current.require(Permission::ManageContent)?;
    if input_len == 0 || input_len > max_len {
        return Err(ApiError::bad_request(
            "INVALID_AI_INPUT",
            "AI input length is invalid",
        ));
    }
    // 限流先于 Provider 调用，避免刷 Token 费用。
    let rate_key = format!("ai-editor:{}", current.user.id);
    let decision = state
        .rate_limiter
        .check(&rate_key, AI_RATE_LIMIT, AI_RATE_WINDOW);
    if !decision.allowed() {
        return Err(ApiError::rate_limited_retry_after(decision.retry_after()));
    }
    load_ai_settings(state, true).await
}

#[utoipa::path(
    post,
    path = "/api/admin/ai/editor/rewrite",
    tag = "Admin AI",
    operation_id = "aiEditorRewrite",
    summary = "改写选中的 Markdown 片段（SSE 流式）",
    description = "需要 `content:manage` 权限与 `editor_assist` 功能开关。事件序列：`start`（feature/model/prompt_version）→ `delta` × N（`{text}`）→ `usage`（可选，token 用量）→ `done`；失败时以 `error`（`{code}`：`AI_PROVIDER_FAILED` / `AI_PROVIDER_TIMEOUT` / `AI_RATE_LIMITED` / `AI_INVALID_OUTPUT`）终止。每用户每分钟限 10 次。每次请求落 `ai_requests` 审计并写 Audit（不含完整 Prompt）。",
    security(("cookieAuth" = [])),
    request_body(content = RewriteRequest, content_type = "application/json"),
    responses(
        (status = 200, description = "SSE 流", content_type = "text/event-stream"),
        (status = 400, description = "输入长度非法（INVALID_AI_INPUT）或 AI 未配置（AI_NOT_CONFIGURED）", body = crate::openapi::ErrorResponse),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无 content:manage 权限、AI 未启用（AI_DISABLED）或该功能未开启（AI_FEATURE_DISABLED）", body = crate::openapi::ErrorResponse),
        (status = 429, description = "触发每用户每分钟 10 次限流", body = crate::openapi::ErrorResponse),
    )
)]
/// 编辑器改写：SSE 流式返回改写片段；done 前记审计（latency/token）。
async fn editor_rewrite(
    State(state): State<AppState>,
    current: CurrentUser,
    ApiJson(request): ApiJson<RewriteRequest>,
) -> Result<Response, ApiError> {
    let text = request.text.trim().to_owned();
    let settings =
        prepare_editor_call(&state, &current, text.chars().count(), MAX_SNIPPET_LENGTH).await?;
    if !settings.features.editor_assist {
        return Err(AiError::FeatureDisabled.into());
    }
    let messages = ai_prompts::editor_rewrite_messages(&text);
    Ok(ai_sse_response(
        state,
        AiFeature::EditorRewrite,
        settings,
        AiChatRequest {
            messages,
            ..AiChatRequest::default()
        },
        current.user.id,
        text.chars().count(),
        false,
    ))
}

#[utoipa::path(
    post,
    path = "/api/admin/ai/editor/summary",
    tag = "Admin AI",
    operation_id = "aiEditorSummary",
    summary = "根据标题与正文生成摘要草稿（SSE 流式）",
    description = "需要 `content:manage` 权限与 `editor_assist` 功能开关；事件序列与门禁同 `aiEditorRewrite`。",
    security(("cookieAuth" = [])),
    request_body(content = SummaryRequest, content_type = "application/json"),
    responses(
        (status = 200, description = "SSE 流", content_type = "text/event-stream"),
        (status = 400, description = "输入长度非法（INVALID_AI_INPUT）或 AI 未配置（AI_NOT_CONFIGURED）", body = crate::openapi::ErrorResponse),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无 content:manage 权限、AI 未启用（AI_DISABLED）或该功能未开启（AI_FEATURE_DISABLED）", body = crate::openapi::ErrorResponse),
        (status = 429, description = "触发每用户每分钟 10 次限流", body = crate::openapi::ErrorResponse),
    )
)]
/// 生成摘要草稿：SSE 流式返回 120 字以内摘要。
async fn editor_summary(
    State(state): State<AppState>,
    current: CurrentUser,
    ApiJson(request): ApiJson<SummaryRequest>,
) -> Result<Response, ApiError> {
    let input_len = request.title.chars().count() + request.content.chars().count();
    let settings = prepare_editor_call(&state, &current, input_len, MAX_CONTENT_LENGTH).await?;
    if !settings.features.editor_assist {
        return Err(AiError::FeatureDisabled.into());
    }
    let messages = ai_prompts::editor_summary_messages(&request.title, &request.content);
    Ok(ai_sse_response(
        state,
        AiFeature::EditorSummary,
        settings,
        AiChatRequest {
            messages,
            ..AiChatRequest::default()
        },
        current.user.id,
        input_len,
        false,
    ))
}

#[utoipa::path(
    post,
    path = "/api/admin/ai/editor/metadata",
    tag = "Admin AI",
    operation_id = "aiEditorMetadata",
    summary = "建议 slug/keywords/description（SSE 流式）",
    description = "Provider 被要求输出 JSON，服务端在 `done` 前校验累积文本为合法 JSON，不合格以 `error`（`AI_INVALID_OUTPUT`）终止；前端自行解析 delta 拼接的 JSON 文本。",
    security(("cookieAuth" = [])),
    request_body(content = SummaryRequest, content_type = "application/json"),
    responses(
        (status = 200, description = "SSE 流", content_type = "text/event-stream"),
        (status = 400, description = "输入长度非法（INVALID_AI_INPUT）或 AI 未配置（AI_NOT_CONFIGURED）", body = crate::openapi::ErrorResponse),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无 content:manage 权限、AI 未启用（AI_DISABLED）或该功能未开启（AI_FEATURE_DISABLED）", body = crate::openapi::ErrorResponse),
        (status = 429, description = "触发每用户每分钟 10 次限流", body = crate::openapi::ErrorResponse),
    )
)]
/// SEO 元数据建议：SSE 流式返回，done 前校验累积文本为合法 JSON（不合格按 invalid_output 处理）。
async fn editor_metadata(
    State(state): State<AppState>,
    current: CurrentUser,
    ApiJson(request): ApiJson<SummaryRequest>,
) -> Result<Response, ApiError> {
    let input_len = request.title.chars().count() + request.content.chars().count();
    let settings = prepare_editor_call(&state, &current, input_len, MAX_CONTENT_LENGTH).await?;
    if !settings.features.editor_assist {
        return Err(AiError::FeatureDisabled.into());
    }
    let messages = ai_prompts::editor_metadata_messages(&request.title, &request.content);
    Ok(ai_sse_response(
        state,
        AiFeature::EditorMetadata,
        settings,
        AiChatRequest {
            messages,
            ..AiChatRequest::default()
        },
        current.user.id,
        input_len,
        // metadata 要求 Provider 输出 JSON，服务端校验后才发 done。
        true,
    ))
}

/// 标签推荐：输出 JSON `{"tags": [...]}`，前端按名称匹配/创建标签。
#[utoipa::path(
    post,
    path = "/api/admin/ai/editor/tags",
    tag = "Admin AI",
    operation_id = "aiEditorTags",
    summary = "根据标题与正文推荐文章标签（SSE 流式）",
    description = "Provider 被要求输出 JSON（形如 `{\"tags\": [\"标签\"]}`），服务端在 `done` 前校验累积文本为合法 JSON，不合格以 `error`（`AI_INVALID_OUTPUT`）终止；前端按名称匹配现有标签或新建后选中。",
    security(("cookieAuth" = [])),
    request_body(content = SummaryRequest, content_type = "application/json"),
    responses(
        (status = 200, description = "SSE 流", content_type = "text/event-stream"),
        (status = 400, description = "输入长度非法（INVALID_AI_INPUT）或 AI 未配置（AI_NOT_CONFIGURED）", body = crate::openapi::ErrorResponse),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无 content:manage 权限、AI 未启用（AI_DISABLED）或该功能未开启（AI_FEATURE_DISABLED）", body = crate::openapi::ErrorResponse),
        (status = 429, description = "触发每用户每分钟 10 次限流", body = crate::openapi::ErrorResponse),
    )
)]
/// 标签推荐：SSE 流式返回，JSON 输出校验同 editor_metadata。
async fn editor_tags(
    State(state): State<AppState>,
    current: CurrentUser,
    ApiJson(request): ApiJson<SummaryRequest>,
) -> Result<Response, ApiError> {
    let input_len = request.title.chars().count() + request.content.chars().count();
    let settings = prepare_editor_call(&state, &current, input_len, MAX_CONTENT_LENGTH).await?;
    if !settings.features.editor_assist {
        return Err(AiError::FeatureDisabled.into());
    }
    let messages = ai_prompts::editor_tags_messages(&request.title, &request.content);
    Ok(ai_sse_response(
        state,
        AiFeature::EditorTags,
        settings,
        AiChatRequest {
            messages,
            ..AiChatRequest::default()
        },
        current.user.id,
        input_len,
        true,
    ))
}

/// AI 导读：输出 150 字以内 TL;DR 纯文本，由前端写入文章 ai_brief 字段随文保存。
#[utoipa::path(
    post,
    path = "/api/admin/ai/editor/brief",
    tag = "Admin AI",
    operation_id = "aiEditorBrief",
    summary = "根据标题与正文生成 AI 导读 TL;DR（SSE 流式）",
    description = "输出 150 字以内 TL;DR 纯文本；事件序列与门禁同 `aiEditorRewrite`；导读由前端写入文章 `ai_brief` 字段随文保存。",
    security(("cookieAuth" = [])),
    request_body(content = SummaryRequest, content_type = "application/json"),
    responses(
        (status = 200, description = "SSE 流", content_type = "text/event-stream"),
        (status = 400, description = "输入长度非法（INVALID_AI_INPUT）或 AI 未配置（AI_NOT_CONFIGURED）", body = crate::openapi::ErrorResponse),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无 content:manage 权限、AI 未启用（AI_DISABLED）或该功能未开启（AI_FEATURE_DISABLED）", body = crate::openapi::ErrorResponse),
        (status = 429, description = "触发每用户每分钟 10 次限流", body = crate::openapi::ErrorResponse),
    )
)]
/// AI 导读生成：SSE 流式返回面向读者的 TL;DR（150 字以内）。
async fn editor_brief(
    State(state): State<AppState>,
    current: CurrentUser,
    ApiJson(request): ApiJson<SummaryRequest>,
) -> Result<Response, ApiError> {
    let input_len = request.title.chars().count() + request.content.chars().count();
    let settings = prepare_editor_call(&state, &current, input_len, MAX_CONTENT_LENGTH).await?;
    if !settings.features.editor_assist {
        return Err(AiError::FeatureDisabled.into());
    }
    let messages = ai_prompts::ai_brief_messages(&request.title, &request.content);
    Ok(ai_sse_response(
        state,
        AiFeature::AiBrief,
        settings,
        AiChatRequest {
            messages,
            ..AiChatRequest::default()
        },
        current.user.id,
        input_len,
        false,
    ))
}

// ============================================================
// 模型列表（管理端「获取模型」）
// ============================================================

/// 「获取模型」限流：每用户每分钟 10 次（内存滑动窗口）。
const LIST_MODELS_RATE_LIMIT: usize = 10;
const LIST_MODELS_RATE_WINDOW: Duration = Duration::from_secs(60);

#[derive(Debug, Serialize, utoipa::ToSchema)]
#[schema(
    title = "AiModelsResponse",
    description = "Provider 返回的模型 ID 列表（去重排序，上限 500）。"
)]
pub(crate) struct AiModelsResponse {
    pub(crate) models: Vec<String>,
}

/// 拉取当前 Provider 账号的可用模型列表。
/// 与编辑器助手不同：不要求总开关已启用、也不要求 model 已配置——
/// 典型场景是配置阶段拉列表选模型；只要求已保存 api_key。
#[utoipa::path(
    get,
    path = "/api/admin/ai/models",
    tag = "Admin AI",
    operation_id = "listAiModels",
    summary = "拉取当前 Provider 账号的可用模型列表",
    description = "只要求已保存 api_key，不要求总开关已启用或 model 已配置；OpenAI 兼容协议还要求已保存 base_url。每用户限流 10 次/分钟。",
    security(("cookieAuth" = [])),
    responses(
        (status = 200, description = "可用模型 ID 列表", body = AiModelsResponse),
        (status = 400, description = "未保存 api_key/base_url", body = crate::openapi::ErrorResponse),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无 settings:manage 权限", body = crate::openapi::ErrorResponse),
        (status = 429, description = "触发每用户每分钟 10 次限流", body = crate::openapi::ErrorResponse),
        (status = 502, description = "Provider 请求失败或超时", body = crate::openapi::ErrorResponse),
    )
)]
/// 拉取 Provider 可用模型列表：只依赖 base_url/api_key，不要求总开关已启用。
pub(crate) async fn list_ai_models(
    State(state): State<AppState>,
    current: CurrentUser,
) -> Result<Json<AiModelsResponse>, ApiError> {
    current.require(Permission::ManageSettings)?;
    let rate_key = format!("ai-models:{}", current.user.id);
    let decision =
        state
            .rate_limiter
            .check(&rate_key, LIST_MODELS_RATE_LIMIT, LIST_MODELS_RATE_WINDOW);
    if !decision.allowed() {
        return Err(ApiError::rate_limited_retry_after(decision.retry_after()));
    }

    let record = state.settings.get_group(SettingGroup::Ai).await?;
    let settings: AiSettings =
        serde_json::from_value(record.payload).map_err(|_| ApiError::internal())?;
    if settings.api_key.as_deref().is_none_or(str::is_empty) {
        return Err(AiError::Unconfigured.into());
    }
    let models = state.ai.list_models(&settings).await?;
    Ok(Json(AiModelsResponse { models }))
}

// ============================================================
// 用量审计查询
// ============================================================

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
struct AiUsageParams {
    /// 页码，从 1 开始。
    #[serde(default = "super::default_page")]
    page: u32,
    /// 每页条数（1–100）。
    #[serde(default = "super::default_page_size")]
    page_size: u32,
    /// 按功能过滤：`editor_rewrite` / `editor_summary` / `editor_metadata` / `comment_moderation` / `editor_tags` / `ai_brief` / `search_ask`。
    feature: Option<String>,
}

/// AI 请求审计记录；不存完整 Prompt。
#[derive(Debug, Serialize, utoipa::ToSchema)]
struct AiUsageItem {
    id: i64,
    /// 功能标识，同查询参数 `feature` 的枚举值。
    feature: String,
    /// 触发用户；null 表示系统触发（评论自动审核）。
    operator_user_id: Option<i64>,
    /// 使用的模型 ID。
    model: String,
    /// `success` / `failed` / `cancelled`。
    status: String,
    /// Prompt Token 用量；失败或无用量报告时为 null。
    prompt_tokens: Option<i32>,
    /// 补全 Token 用量；失败或无用量报告时为 null。
    completion_tokens: Option<i32>,
    /// 端到端耗时（毫秒）。
    latency_ms: i32,
    /// 失败分类（config/provider/timeout/rate_limited/invalid_output/store）。
    error_category: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    created_at: OffsetDateTime,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct AiUsagePageResponse {
    /// 用量审计记录列表。
    items: Vec<AiUsageItem>,
    /// 符合条件的总记录数。
    total: i64,
    /// 当前页码。
    page: u32,
    /// 每页条数。
    page_size: u32,
}

#[utoipa::path(
    get,
    path = "/api/admin/ai/usage",
    tag = "Admin AI",
    operation_id = "listAiUsage",
    summary = "AI 请求用量审计分页查询",
    description = "需要 `settings:manage` 权限；可按 `feature` 过滤，按创建时间倒序。`operator_user_id` 为 null 表示系统触发（评论自动审核）。",
    security(("cookieAuth" = [])),
    params(AiUsageParams),
    responses(
        (status = 200, description = "用量审计分页", body = AiUsagePageResponse),
        (status = 400, description = "feature 参数非法（INVALID_AI_PARAMETER）", body = crate::openapi::ErrorResponse),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无 settings:manage 权限", body = crate::openapi::ErrorResponse),
    )
)]
/// AI 请求审计分页查询（可按 feature 过滤，按创建时间倒序）。
async fn list_ai_usage(
    State(state): State<AppState>,
    current: CurrentUser,
    Query(params): Query<AiUsageParams>,
) -> Result<Json<AiUsagePageResponse>, ApiError> {
    current.require(Permission::ManageSettings)?;
    let feature = params
        .feature
        .as_deref()
        .map(str::parse::<AiFeature>)
        .transpose()?;
    let result = state
        .ai_requests
        .list(AiRequestListQuery {
            page: params.page.max(1),
            page_size: params.page_size.clamp(1, 100),
            feature,
        })
        .await?;
    Ok(Json(AiUsagePageResponse {
        items: result
            .items
            .into_iter()
            .map(|item| AiUsageItem {
                id: item.id,
                feature: item.feature.as_str().to_owned(),
                operator_user_id: item.operator_user_id,
                model: item.model,
                status: item.status.as_str().to_owned(),
                prompt_tokens: item.prompt_tokens,
                completion_tokens: item.completion_tokens,
                latency_ms: item.latency_ms,
                error_category: item.error_category,
                created_at: item.created_at,
            })
            .collect(),
        total: result.total,
        page: result.page,
        page_size: result.page_size,
    }))
}

// ============================================================
// 评论 AI 审核挂钩
// ============================================================

/// 评论审核结论的约定 JSON 输出（见 ai_prompts::comment_moderation_messages）。
#[derive(Debug, Deserialize)]
struct ModerationVerdict {
    risk: String,
    reason: Option<String>,
    confidence: Option<f32>,
}

/// 高置信垃圾阈值：达到阈值允许 AI 标记为 `spam` 或 `rejected`。
const SPAM_CONFIDENCE_THRESHOLD: f32 = 0.8;
/// `block` 模式下直接拦截不入库的更高置信阈值（0.8–0.9 仍标为 `spam` 留痕，降低误伤）。
const SPAM_BLOCK_CONFIDENCE_THRESHOLD: f32 = 0.9;
/// 评论审核用短超时：不拖累访客提交的主流程。
const MODERATION_TIMEOUT: Duration = Duration::from_secs(10);
/// 评论 AI 审核防刷成本上限：单 IP 每分钟 6 次，全站每分钟 60 次。
const MODERATION_IP_RATE_LIMIT: usize = 6;
const MODERATION_GLOBAL_RATE_LIMIT: usize = 60;
const MODERATION_RATE_WINDOW: Duration = Duration::from_secs(60);

/// 预计算的 AI 评论审核结论（`block` 模式下在入库前产出，避免重复调用 Provider）。
pub(crate) struct AiModerationResult {
    pub(crate) risk: aries_core::comments::AiRisk,
    pub(crate) reason: Option<String>,
    pub(crate) confidence: Option<f32>,
    pub(crate) target_status: Option<aries_core::comments::CommentStatus>,
}

/// 剥离模型可能包裹的 Markdown JSON 代码围栏（如 ```` ```json ... ``` ````）。
fn strip_json_code_fence(raw: &str) -> &str {
    let trimmed = raw.trim();
    let Some(without_open) = trimmed.strip_prefix("```") else {
        return trimmed;
    };
    let after_lang = without_open
        .find('\n')
        .map_or(without_open, |idx| &without_open[idx + 1..]);
    after_lang
        .strip_suffix("```")
        .map_or(after_lang, str::trim)
        .trim()
}

/// 调用 AI Provider 评估评论内容（含成本限流与失败审计）；未启用/超限/失败时返回 `None`。
async fn evaluate_comment_with_ai(
    state: &AppState,
    author_name: &str,
    author_url: Option<&str>,
    content_markdown: &str,
    client_ip: &str,
    required_action: Option<aries_core::ai::CommentModerationAction>,
) -> Option<AiModerationResult> {
    let started = Instant::now();
    let record = state.settings.get_group(SettingGroup::Ai).await.ok()?;
    let settings: AiSettings = serde_json::from_value(record.payload).ok()?;
    if !settings.enabled || !settings.features.comment_moderation || !settings.is_configured() {
        return None;
    }
    if let Some(expected) = required_action
        && settings.comment_moderation_action != expected
    {
        return None;
    }

    // 成本保护：单 IP 与全局双限流，超限时静默回退原评论策略，不影响访客提交。
    let ip_key = format!("ai-mod:ip:{client_ip}");
    if !state
        .rate_limiter
        .check(&ip_key, MODERATION_IP_RATE_LIMIT, MODERATION_RATE_WINDOW)
        .allowed()
        || !state
            .rate_limiter
            .check(
                "ai-mod:global",
                MODERATION_GLOBAL_RATE_LIMIT,
                MODERATION_RATE_WINDOW,
            )
            .allowed()
    {
        tracing::warn!(
            client_ip = client_ip,
            "ai comment moderation skipped due to rate limit"
        );
        return None;
    }

    let model = settings.model.clone().unwrap_or_default();
    let messages =
        ai_prompts::comment_moderation_messages(author_name, author_url, content_markdown);
    let outcome = tokio::time::timeout(
        MODERATION_TIMEOUT,
        state.ai.chat(
            &settings,
            AiChatRequest {
                messages,
                temperature: Some(0.0),
                ..AiChatRequest::default()
            },
        ),
    )
    .await;

    let (text, usage) = match outcome {
        Ok(Ok((text, usage))) => (text, usage),
        Ok(Err(error)) => {
            tracing::warn!(error = %error, "ai comment moderation failed");
            record_moderation_request(
                state,
                started,
                &model,
                None,
                AiRequestStatus::Failed,
                Some(error.category()),
            )
            .await;
            return None;
        }
        Err(_) => {
            record_moderation_request(
                state,
                started,
                &model,
                None,
                AiRequestStatus::Failed,
                Some("timeout"),
            )
            .await;
            return None;
        }
    };

    // 先剥离可能存在的 Markdown 代码围栏，再解析约定 JSON。
    let cleaned = strip_json_code_fence(&text);
    let verdict: ModerationVerdict = match serde_json::from_str(cleaned) {
        Ok(verdict) => verdict,
        Err(_) => {
            record_moderation_request(
                state,
                started,
                &model,
                usage,
                AiRequestStatus::Failed,
                Some("invalid_output"),
            )
            .await;
            return None;
        }
    };
    let risk: aries_core::comments::AiRisk = match verdict.risk.parse() {
        Ok(risk) => risk,
        Err(_) => {
            record_moderation_request(
                state,
                started,
                &model,
                usage,
                AiRequestStatus::Failed,
                Some("invalid_output"),
            )
            .await;
            return None;
        }
    };

    record_moderation_request(
        state,
        started,
        &model,
        usage,
        AiRequestStatus::Success,
        None,
    )
    .await;

    let confidence = verdict.confidence;
    let conf = confidence.unwrap_or(0.0);
    let (effective_risk, target_status) = if risk == aries_core::comments::AiRisk::Spam {
        if conf >= SPAM_CONFIDENCE_THRESHOLD {
            let status = match settings.comment_moderation_action {
                aries_core::ai::CommentModerationAction::AutoReject => {
                    aries_core::comments::CommentStatus::Rejected
                }
                aries_core::ai::CommentModerationAction::MarkSpam
                | aries_core::ai::CommentModerationAction::Block => {
                    aries_core::comments::CommentStatus::Spam
                }
            };
            (aries_core::comments::AiRisk::Spam, Some(status))
        } else {
            // 置信不足的 spam 降级为 suspicious，避免误伤。
            (aries_core::comments::AiRisk::Suspicious, None)
        }
    } else {
        (risk, None)
    };

    Some(AiModerationResult {
        risk: effective_risk,
        reason: verdict.reason,
        confidence,
        target_status,
    })
}

/// `block` 模式下的入库前 AI 预检：若极高置信（≥ 0.9）判定为 spam，返回 `(true, Some(result))` 供调用方直接拦截；
/// 否则把已计算的结论一并返回，入库后可直接落库而无需二次调用 AI。
pub(crate) async fn precheck_comment_block_with_ai(
    state: &AppState,
    author_name: &str,
    author_url: Option<&str>,
    content_markdown: &str,
    client_ip: &str,
) -> (bool, Option<AiModerationResult>) {
    let result = evaluate_comment_with_ai(
        state,
        author_name,
        author_url,
        content_markdown,
        client_ip,
        Some(aries_core::ai::CommentModerationAction::Block),
    )
    .await;
    let should_block = result.as_ref().is_some_and(|res| {
        res.risk == aries_core::comments::AiRisk::Spam
            && res.confidence.unwrap_or(0.0) >= SPAM_BLOCK_CONFIDENCE_THRESHOLD
    });
    (should_block, result)
}

/// 把预计算的 AI 审核结论应用到已入库的评论行；失败时静默保留原评论。
pub(crate) async fn apply_precomputed_ai_assessment(
    state: &AppState,
    comment: aries_core::comments::Comment,
    result: AiModerationResult,
) -> aries_core::comments::Comment {
    match state
        .comments
        .apply_ai_assessment(aries_core::comments::AiAssessment {
            comment_id: comment.id,
            risk: result.risk,
            reason: result.reason,
            confidence: result.confidence,
            target_status: result.target_status,
        })
        .await
    {
        Ok(updated) => updated,
        Err(error) => {
            tracing::warn!(error = %error, comment_id = comment.id, "failed to store ai assessment");
            comment
        }
    }
}

/// 评论创建后的 AI 审核（`mark_spam` / `auto_reject` 模式）：任何失败都静默回退原流程，
/// 绝不影响访客提交。高置信 spam 按设置置为 `spam` 或 `rejected`。
pub(crate) async fn moderate_comment_with_ai(
    state: &AppState,
    comment: aries_core::comments::Comment,
    client_ip: &str,
) -> aries_core::comments::Comment {
    let Some(result) = evaluate_comment_with_ai(
        state,
        &comment.author_name,
        comment.author_url.as_deref(),
        &comment.content_markdown,
        client_ip,
        None,
    )
    .await
    else {
        return comment;
    };
    apply_precomputed_ai_assessment(state, comment, result).await
}

/// 记录评论审核的 AI 请求审计（best-effort，失败只记日志）。
async fn record_moderation_request(
    state: &AppState,
    started: Instant,
    model: &str,
    usage: Option<AiUsage>,
    status: AiRequestStatus,
    error_category: Option<&str>,
) {
    // 系统触发：operator 为空。
    let request = build_ai_request(
        AiFeature::CommentModeration,
        model,
        started,
        usage,
        status,
        error_category.map(str::to_owned),
        None,
    );
    if let Err(error) = state.ai_requests.record(request).await {
        tracing::warn!(error = %error, "failed to record comment moderation request");
    }
}

#[cfg(test)]
mod tests {
    use super::strip_json_code_fence;

    #[test]
    fn strip_json_code_fence_handles_plain_and_fenced_json() {
        let plain = r#"{"risk":"safe","reason":"ok","confidence":0.9}"#;
        assert_eq!(strip_json_code_fence(plain), plain);

        let fenced = "```json\n{\"risk\":\"spam\",\"reason\":\"ad\",\"confidence\":0.95}\n```";
        assert_eq!(
            strip_json_code_fence(fenced),
            r#"{"risk":"spam","reason":"ad","confidence":0.95}"#
        );

        let bare_fence = "```\n{\"risk\":\"suspicious\"}\n```";
        assert_eq!(
            strip_json_code_fence(bare_fence),
            r#"{"risk":"suspicious"}"#
        );
    }
}
