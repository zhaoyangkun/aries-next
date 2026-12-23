//! Public 评论端点：访客发表/回复、已批准评论树。
//! 隐私边界：Email 只入库不出 API；头像用 Email SHA-256 拼 Cravatar URL；
//! IP/UA 只存 Hash。写端点 no-store，提交限流 + 重复提交防护。

use std::collections::HashMap;
use std::str::FromStr;
use std::time::Duration;

use aries_core::comments::{
    Comment, CommentError, CommentStatus, CommentTargetType, NewComment, validate_author_email,
    validate_author_name, validate_author_url, validate_content_length,
};
use aries_core::media::CommentPolicy;
use axum::{
    Router,
    extract::{Path, Query, State},
    http::HeaderMap,
    response::Response,
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use time::OffsetDateTime;

use crate::http::articles::render_markdown;
use crate::http::error::ApiError;
use crate::http::extract::ApiJson;
use crate::state::AppState;

use super::{
    CACHE_AGGREGATE, CACHE_NO_STORE, ClientPeer, anti_spam, client_fingerprint_with_peer,
    json_with_cache, rate_limit_ip, reject_out_of_range_page,
};

/// 提交限流：同一 IP 60 秒最多 3 条、1 小时最多 20 条评论（含回复）。
const SUBMIT_RATE_LIMIT: usize = 3;
const SUBMIT_RATE_WINDOW: Duration = Duration::from_secs(60);
const SUBMIT_HOURLY_RATE_LIMIT: usize = 20;
const SUBMIT_HOURLY_RATE_WINDOW: Duration = Duration::from_secs(3600);
/// 点赞与 Markdown 预览限流：同一 IP 60 秒最多 30 次。
const INTERACTION_RATE_LIMIT: usize = 30;
const INTERACTION_RATE_WINDOW: Duration = Duration::from_secs(60);

/// 注册公开评论读写路由（挂载在 `/api/public` 下）。
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/articles/{slug}/comments", get(list_article_comments))
        .route("/pages/{slug}/comments", get(list_page_comments))
        .route("/journals/{id}/comments", get(list_journal_comments))
        .route("/comments", post(create_comment))
        .route("/comments/preview", post(preview_comment_markdown))
        .route("/comments/{id}/replies", post(reply_comment))
        .route("/comments/{id}/like", post(toggle_comment_like))
}

// ============================================================
// DTO
// ============================================================

/// 公开评论 DTO：永不包含 email/ip/ua；管理员回复的头像取站点 Logo（无则 null）。
/// `website` 是访客自己提交的公开展示信息（对齐 Twikoo：昵称渲染成外链），
/// 入库前已经过 http/https 校验，可直接回传。
#[derive(Debug, Serialize, utoipa::ToSchema)]
#[schema(no_recursion)]
struct PublicCommentResponse {
    id: i64,
    /// 直接父评论 ID；根评论为 null。回复的回复在展示层仍平铺于同一根下，但保留真实父 ID 以标明被回复者。
    parent_id: Option<i64>,
    /// 被回复者昵称：仅当回复的是另一条子回复（`parent_id != root_id`）时返回，前端渲染为「回复 @昵称」。
    reply_to_nickname: Option<String>,
    nickname: String,
    /// 访客头像为 Email SHA-256 拼 Cravatar URL；管理员回复取站点 Logo（未配置时为 null）。
    avatar_url: Option<String>,
    /// 访客自填的主页链接（仅 http/https）；管理员回复为 null。
    website: Option<String>,
    /// 服务端渲染并 Sanitize 后的 HTML，可安全直出。
    content_html: String,
    is_admin: bool,
    /// 是否为博主置顶评论（仅根评论可置顶）。
    is_pinned: bool,
    /// 点赞总数。
    like_count: i64,
    /// 创建时间（RFC 3339）。
    #[serde(with = "time::serde::rfc3339")]
    created_at: OffsetDateTime,
    /// 回复列表（仅根评论有子级）。
    children: Vec<PublicCommentResponse>,
}

/// 提交成功的响应：附带当前 status，前端据此提示「待审核 / 已发布 / 垃圾 / 已拒绝」。
#[derive(Debug, Serialize, utoipa::ToSchema)]
struct PublicCommentCreatedResponse {
    #[serde(flatten)]
    comment: PublicCommentResponse,
    /// 当前状态：`pending`（需审核）、`approved`（自动通过）、`spam`（AI 标为垃圾）或 `rejected`（AI 自动拒绝）。
    status: String,
}

/// 访客头像：Email 不出 API，用其 SHA-256 拼 Cravatar URL。
pub(crate) fn visitor_avatar(email: &str) -> String {
    format!(
        "https://cravatar.cn/avatar/{}?d=retro",
        hex_digest(email.trim().to_lowercase().as_bytes())
    )
}

/// 字节数组的十六进制摘要。
fn hex_digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// 领域评论转公开 DTO：头像/website 按是否管理员回复取不同来源。
fn to_public_comment(
    comment: &Comment,
    site_logo: &str,
    reply_to_nickname: Option<String>,
    children: Vec<PublicCommentResponse>,
) -> PublicCommentResponse {
    let avatar_url = if comment.is_admin_reply {
        // 管理员回复用站点 Logo；未配置时为 null。
        if site_logo.is_empty() {
            None
        } else {
            Some(site_logo.to_owned())
        }
    } else {
        Some(visitor_avatar(&comment.author_email))
    };
    PublicCommentResponse {
        id: comment.id,
        parent_id: comment.parent_id,
        reply_to_nickname,
        nickname: comment.author_name.clone(),
        avatar_url,
        // 管理员回复没有访客站点链接。
        website: if comment.is_admin_reply {
            None
        } else {
            comment.author_url.clone()
        },
        content_html: comment.content_html.clone(),
        is_admin: comment.is_admin_reply,
        is_pinned: comment.is_pinned,
        like_count: comment.like_count,
        created_at: comment.created_at,
        children,
    }
}

// ============================================================
// 已批准评论树
// ============================================================

#[derive(Debug, Deserialize, utoipa::IntoParams)]
struct CommentListParams {
    #[serde(default = "crate::http::default_page")]
    page: u32,
    /// 缺省时取站点设置 `comments_per_page`。
    #[serde(default)]
    page_size: Option<u32>,
    /// 根评论排序：`oldest`（默认，按时间升序）或 `newest`（按时间降序）；置顶评论始终位于最前。
    #[serde(default)]
    sort: Option<String>,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
#[schema(
    description = "已批准评论树分页；分页只作用于根评论，`total` 为根评论总数，`total_comments` 为全部已批准评论（根评论 + 回复）总数。"
)]
struct PublicCommentPageResponse {
    items: Vec<PublicCommentResponse>,
    /// 根评论总数（用于分页）。
    total: i64,
    /// 全部已批准评论总数（根评论 + 回复，与文章卡片评论数一致）。
    total_comments: i64,
    page: u32,
    page_size: u32,
}

/// 文章已批准评论树（两级结构，分页只作用于根评论）。
#[utoipa::path(
    get,
    path = "/api/public/articles/{slug}/comments",
    tag = "Public Comments",
    operation_id = "listArticleComments",
    summary = "文章已批准评论树",
    description = "匿名可访问；只返回已发布文章的 `approved` 评论，组织为两级树（根评论的 `children` 为回复，回复下的回复平铺在同一根下）。分页只作用于根评论，回复整组跟随所属根；根评论按创建时间升序。文章不存在或未发布返回 404；`page > 1` 且当前页无根评论时返回 404 `PAGE_OUT_OF_RANGE`（page=1 空结果保持 200）。",
    params(
        ("slug" = String, Path, description = "文章 Slug"),
        CommentListParams,
    ),
    responses(
        (status = 200, description = "已批准评论树分页", body = PublicCommentPageResponse),
        (status = 404, description = "文章不存在、未发布或分页越界（PAGE_OUT_OF_RANGE）", body = crate::openapi::ErrorResponse),
    )
)]
async fn list_article_comments(
    state: State<AppState>,
    slug: Path<String>,
    params: Query<CommentListParams>,
) -> Result<Response, ApiError> {
    list_approved_comments(state, slug, params, CommentTargetType::Article).await
}

/// 页面已批准评论树：语义同文章端点，目标为已发布页面。
#[utoipa::path(
    get,
    path = "/api/public/pages/{slug}/comments",
    tag = "Public Comments",
    operation_id = "listPageComments",
    summary = "页面已批准评论树",
    description = "匿名可访问；与 `listArticleComments` 同语义，目标为已发布页面（Page）。页面不存在或未发布返回 404；`page > 1` 且当前页无根评论时返回 404 `PAGE_OUT_OF_RANGE`（page=1 空结果保持 200）。",
    params(
        ("slug" = String, Path, description = "页面 Slug"),
        CommentListParams,
    ),
    responses(
        (status = 200, description = "已批准评论树分页", body = PublicCommentPageResponse),
        (status = 404, description = "页面不存在、未发布或分页越界（PAGE_OUT_OF_RANGE）", body = crate::openapi::ErrorResponse),
    )
)]
async fn list_page_comments(
    state: State<AppState>,
    slug: Path<String>,
    params: Query<CommentListParams>,
) -> Result<Response, ApiError> {
    list_approved_comments(state, slug, params, CommentTargetType::Page).await
}

/// 文章/页面共用的已批准评论树：按 target_type + slug 解析已发布目标，其余逻辑一致。
async fn list_approved_comments(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    Query(params): Query<CommentListParams>,
    target_type: CommentTargetType,
) -> Result<Response, ApiError> {
    let sort_newest = match params.sort.as_deref() {
        None | Some("oldest") => false,
        Some("newest") => true,
        Some(_) => {
            return Err(ApiError::bad_request(
                "INVALID_COMMENT_SORT",
                "sort must be 'oldest' or 'newest'",
            ));
        }
    };

    let target_id = resolve_target(&state, target_type, &slug, false).await?;

    let settings = state.site_settings.get().await?;
    let page = params.page.max(1);
    // 默认分页大小取自站点设置（comments_per_page）。
    let page_size = params
        .page_size
        .unwrap_or(settings.comments_per_page.max(1) as u32)
        .clamp(1, 100);

    let all = state
        .comments
        .list_approved_by_target(target_type, target_id)
        .await?;
    let total_comments = all.len() as i64;
    let nickname_by_id: HashMap<i64, String> = all
        .iter()
        .map(|comment| (comment.id, comment.author_name.clone()))
        .collect();

    // 分页只作用于根评论；置顶评论始终最前，其余按 sort 升序或降序排列。
    let mut roots: Vec<&Comment> = all.iter().filter(|c| c.root_id == Some(c.id)).collect();
    roots.sort_by(|a, b| {
        b.is_pinned.cmp(&a.is_pinned).then_with(|| {
            if sort_newest {
                b.created_at
                    .cmp(&a.created_at)
                    .then_with(|| b.id.cmp(&a.id))
            } else {
                a.created_at
                    .cmp(&b.created_at)
                    .then_with(|| a.id.cmp(&b.id))
            }
        })
    });
    let total = roots.len() as i64;
    let start = usize::try_from((page - 1) * page_size).unwrap_or(usize::MAX);
    let page_roots: Vec<&Comment> = roots
        .into_iter()
        .skip(start)
        .take(usize::try_from(page_size).unwrap_or(0))
        .collect();

    reject_out_of_range_page(page, page_roots.len())?;

    let items = page_roots
        .into_iter()
        .map(|root| {
            let children = all
                .iter()
                .filter(|c| c.root_id == Some(root.id) && c.id != root.id)
                .map(|c| {
                    // 回复的是子评论（parent_id != root_id）时标出被回复者昵称，保持两级平铺同时保留对话指向。
                    let reply_to_nickname = c
                        .parent_id
                        .filter(|&pid| pid != root.id)
                        .and_then(|pid| nickname_by_id.get(&pid).cloned());
                    to_public_comment(c, &settings.logo_url, reply_to_nickname, Vec::new())
                })
                .collect();
            to_public_comment(root, &settings.logo_url, None, children)
        })
        .collect();

    Ok(json_with_cache(
        &PublicCommentPageResponse {
            items,
            total,
            total_comments,
            page,
            page_size,
        },
        CACHE_AGGREGATE,
    ))
}

// ============================================================
// 访客提交
// ============================================================

#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[schema(
    description = "访客发表评论；`target_type` 支持 `article` / `page`，按 `target_slug` 定位已发布目标。`website` 可选且仅允许 http/https。"
)]
struct CreateCommentRequest {
    /// 评论目标类型；公开提交仅接受 `article` / `page`。
    target_type: String,
    /// 已发布文章 / 页面的 Slug。
    target_slug: String,
    /// 昵称，长度 1–60 字符。
    nickname: String,
    /// 邮箱（只入库不出 API），最大 254 字符。
    email: String,
    /// 个人主页，可选且仅允许 http/https。
    website: Option<String>,
    /// Markdown 源文本，长度 1–2000 字符。
    content: String,
    /// 可选人机验证 token（启用 Captcha 时必填）。
    captcha_token: Option<String>,
    /// 隐藏蜜罐字段（正常用户留空；非空触发静默丢弃）。
    #[serde(default)]
    fax: Option<String>,
    /// 表单在客户端挂载时的 Unix 时间戳（秒），用于最短填写耗时校验。
    #[serde(default)]
    form_rendered_at: Option<i64>,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[schema(
    description = "回复评论；规则同 CreateCommentRequest（目标继承被回复评论），只允许回复 `approved` 状态的评论。"
)]
struct ReplyCommentRequest {
    /// 昵称，长度 1–60 字符。
    nickname: String,
    /// 邮箱（只入库不出 API），最大 254 字符。
    email: String,
    /// 个人主页，可选且仅允许 http/https。
    website: Option<String>,
    /// Markdown 源文本，长度 1–2000 字符。
    content: String,
    /// 可选人机验证 token（启用 Captcha 时必填）。
    captcha_token: Option<String>,
    /// 隐藏蜜罐字段（正常用户留空；非空触发静默丢弃）。
    #[serde(default)]
    fax: Option<String>,
    /// 表单在客户端挂载时的 Unix 时间戳（秒），用于最短填写耗时校验。
    #[serde(default)]
    form_rendered_at: Option<i64>,
}

/// 一次访客提交通过全部前置检查后的产物。
struct PreparedSubmission {
    initial_status: CommentStatus,
    author_name: String,
    author_email: String,
    author_url: Option<String>,
    content_markdown: String,
    content_html: String,
    ip: String,
    ip_hash: String,
    user_agent_digest: String,
}

/// 构造蜜罐命中时的静默丢弃响应（不落库、不发通知、不调 AI）。
fn silent_honeypot_response(nickname: &str, reply_to_nickname: Option<String>) -> Response {
    let body = PublicCommentCreatedResponse {
        comment: PublicCommentResponse {
            id: 0,
            parent_id: None,
            reply_to_nickname,
            nickname: nickname.trim().chars().take(60).collect(),
            avatar_url: None,
            website: None,
            content_html: String::new(),
            is_admin: false,
            is_pinned: false,
            like_count: 0,
            created_at: OffsetDateTime::now_utc(),
            children: Vec::new(),
        },
        status: CommentStatus::Pending.as_str().to_owned(),
    };
    json_with_cache(&body, CACHE_NO_STORE)
}

/// 按 comment_policy 决定初始状态；closed 直接拒绝。
fn initial_status(policy: CommentPolicy) -> Result<CommentStatus, CommentError> {
    match policy {
        CommentPolicy::Closed => Err(CommentError::Closed),
        CommentPolicy::Moderated => Ok(CommentStatus::Pending),
        CommentPolicy::AutoApprove => Ok(CommentStatus::Approved),
    }
}

/// 根评论通知站点管理员：收件人为全部 Active 管理员 Email（剔除作者本人由 notify 层负责）。
/// 查询失败只记日志并跳过通知，绝不影响评论创建响应（静默降级）。
async fn notify_root_comment(state: &AppState, comment: &Comment) {
    match state.auth.list_active_admin_emails().await {
        Ok(recipients) => {
            crate::notify::enqueue_comment_notifications(
                state,
                comment,
                aries_core::email::CommentNoticeKind::New,
                &recipients,
            )
            .await;
        }
        Err(error) => {
            tracing::error!(
                error = %error,
                comment_id = comment.id,
                "failed to resolve admin recipients for comment notification"
            );
        }
    }
}

/// 公开日志评论列表（仅 `visibility = public` 的日志）。
#[utoipa::path(
    get,
    path = "/api/public/journals/{id}/comments",
    tag = "Public Comments",
    operation_id = "listPublicJournalComments",
    summary = "分页获取日志评论列表",
    params(
        ("id" = i64, Path, description = "日志 ID"),
        CommentListParams,
    ),
    responses(
        (status = 200, description = "已批准评论树分页", body = PublicCommentPageResponse),
        (status = 404, description = "日志不存在或为私密", body = crate::openapi::ErrorResponse),
    )
)]
async fn list_journal_comments(
    state: State<AppState>,
    Path(id): Path<i64>,
    params: Query<CommentListParams>,
) -> Result<Response, ApiError> {
    list_approved_comments(
        state,
        Path(id.to_string()),
        params,
        CommentTargetType::Journal,
    )
    .await
}

/// 解析评论目标：只允许已发布文章 / 已发布页面（link 暂不对访客开放）。
/// 提交场景（`for_submission = true`）同时校验文章的 `allow_comments` 开关，防止绕过前端向关评文章发表评论。
async fn resolve_target(
    state: &AppState,
    target_type: CommentTargetType,
    slug: &str,
    for_submission: bool,
) -> Result<i64, ApiError> {
    match target_type {
        CommentTargetType::Article => {
            let article = state
                .content
                .find_published_article_by_slug(slug)
                .await?
                .ok_or(CommentError::TargetNotFound)?;
            if for_submission && !article.allow_comments {
                return Err(CommentError::Closed.into());
            }
            Ok(article.id)
        }
        CommentTargetType::Page => state
            .pages
            .find_published_by_slug(slug)
            .await?
            .map(|page| page.id)
            .ok_or_else(|| CommentError::TargetNotFound.into()),
        CommentTargetType::Journal => {
            let id: i64 = slug.parse().map_err(|_| CommentError::TargetNotFound)?;
            let journal = state
                .journals
                .find(id)
                .await?
                .ok_or(CommentError::TargetNotFound)?;
            if journal.visibility != aries_core::journals::JournalVisibility::Public {
                return Err(CommentError::TargetNotFound.into());
            }
            Ok(journal.id)
        }
        CommentTargetType::Link => Err(CommentError::TargetNotFound.into()),
    }
}

/// 访客提交的公共流程：纯 IP 双窗口限流 → 策略 → 字段校验 → 反垃圾规则 → Captcha → 渲染 → 隐私 Hash。
/// 顺序刻意把限流、字段校验与规则预筛放在 Captcha 之前，避免非法或超频请求白白消耗一次性挑战 Token。
#[allow(clippy::too_many_arguments)]
async fn prepare_submission(
    state: &AppState,
    headers: &HeaderMap,
    peer: Option<&ClientPeer>,
    integrations: &aries_core::settings::IntegrationSettings,
    nickname: &str,
    email: &str,
    website: Option<&str>,
    content: &str,
    form_rendered_at: Option<i64>,
    captcha_token: Option<&str>,
) -> Result<PreparedSubmission, ApiError> {
    let ip = rate_limit_ip(headers, peer);
    for (prefix, limit, window) in [
        ("comment-submit:min", SUBMIT_RATE_LIMIT, SUBMIT_RATE_WINDOW),
        (
            "comment-submit:hr",
            SUBMIT_HOURLY_RATE_LIMIT,
            SUBMIT_HOURLY_RATE_WINDOW,
        ),
    ] {
        let rate_key = format!("{prefix}:{ip}");
        let decision = state.rate_limiter.check(&rate_key, limit, window);
        if !decision.allowed() {
            return Err(ApiError::rate_limited_retry_after(decision.retry_after()));
        }
    }

    let settings = state.site_settings.get().await?;
    let status = initial_status(settings.comment_policy)?;

    let author_name = validate_author_name(nickname)?;
    let author_email = validate_author_email(email)?;
    let author_url = validate_author_url(website)?;
    validate_content_length(content)?;
    let content_markdown = content.trim().to_owned();

    let now = OffsetDateTime::now_utc().unix_timestamp();
    anti_spam::check_min_submit_seconds(integrations, form_rendered_at, now)?;
    let url_slice = author_url.as_deref().into_iter().collect::<Vec<_>>();
    anti_spam::check_spam_rules(
        integrations,
        &[&author_name, &content_markdown],
        &url_slice,
        &[&author_email],
        Some(&content_markdown),
    )?;

    super::captcha::verify_captcha_with_settings(
        &state.config.bootstrap_secret,
        integrations,
        "comment",
        captcha_token,
        Some(&ip),
    )
    .await?;

    // 与管理员回复共用同一渲染管线：Markdown → Sanitized HTML，不信任客户端 HTML。
    let content_html = render_markdown(state, content_markdown.clone()).await?;

    // 隐私字段只存 Hash：fingerprint 形如 "ip|ua"，拆开分别摘要。
    let fingerprint = client_fingerprint_with_peer(headers, peer);
    let (_, user_agent) = fingerprint
        .split_once('|')
        .unwrap_or((fingerprint.as_str(), ""));
    let ip_hash = hex_digest(ip.as_bytes());
    let user_agent_digest = hex_digest(user_agent.as_bytes());

    Ok(PreparedSubmission {
        initial_status: status,
        author_name,
        author_email,
        author_url,
        content_markdown,
        content_html,
        ip,
        ip_hash,
        user_agent_digest,
    })
}

/// 访客发表评论：反垃圾预筛 → Captcha → 策略定初始状态 → AI 审核挂钩 → 非 spam/rejected 时通知管理员。
#[utoipa::path(
    post,
    path = "/api/public/comments",
    tag = "Public Comments",
    operation_id = "createComment",
    summary = "访客发表评论",
    description = "目标只允许已发布文章（`article`）、已发布页面（`page`）或公开日志（`journal`），按 `target_slug` 定位。初始状态由站点评论策略决定：`moderated` → `pending`、`auto_approve` → `approved`、`closed` → 403 `COMMENTS_CLOSED`。依次执行蜜罐、纯 IP 双窗口限流（3 条/分钟、20 条/小时）、字段校验、最短填写耗时与关键词/域名/链接数规则预筛、Captcha、Markdown 渲染及可选 AI 审核。AI 判为高置信垃圾时按策略标为 `spam`/`rejected`（跳过通知与 Webhook），或在 `block` 模式且置信 ≥ 0.9 时直接返回 403 `COMMENT_REJECTED_AS_SPAM`。相同 Email + 目标 + 内容 5 分钟内重复提交返回 409 `COMMENT_DUPLICATE`。",
    request_body(content = CreateCommentRequest, content_type = "application/json"),
    responses(
        (status = 200, description = "创建成功；`status` 供前端区分待审核/已发布/垃圾/已拒绝。响应禁止缓存（no-store）。", body = PublicCommentCreatedResponse),
        (status = 400, description = "参数校验、人机验证或反垃圾规则未通过", body = crate::openapi::ErrorResponse),
        (status = 403, description = "站点评论已关闭（COMMENTS_CLOSED）或被 AI 高置信拦截（COMMENT_REJECTED_AS_SPAM）", body = crate::openapi::ErrorResponse),
        (status = 404, description = "评论目标不存在或未发布（COMMENT_TARGET_NOT_FOUND）", body = crate::openapi::ErrorResponse),
        (status = 409, description = "重复提交（COMMENT_DUPLICATE）", body = crate::openapi::ErrorResponse),
        (status = 429, description = "提交过于频繁（RATE_LIMITED）", body = crate::openapi::ErrorResponse),
    )
)]
async fn create_comment(
    State(state): State<AppState>,
    peer: Option<ClientPeer>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<CreateCommentRequest>,
) -> Result<Response, ApiError> {
    let target_type = CommentTargetType::from_str(&request.target_type)?;
    let target_id = resolve_target(&state, target_type, &request.target_slug, true).await?;
    let integrations = anti_spam::load_integration_settings(&state).await?;
    if anti_spam::is_honeypot_triggered(&integrations, request.fax.as_deref()) {
        return Ok(silent_honeypot_response(&request.nickname, None));
    }

    let prepared = prepare_submission(
        &state,
        &headers,
        peer.as_ref(),
        &integrations,
        &request.nickname,
        &request.email,
        request.website.as_deref(),
        &request.content,
        request.form_rendered_at,
        request.captcha_token.as_deref(),
    )
    .await?;

    // `block` 模式在入库前先跑 AI 预检；极高置信直接 403 拒绝不落库，否则复用结论避免二次调用。
    let (blocked, precomputed_ai) = crate::http::ai::precheck_comment_block_with_ai(
        &state,
        &prepared.author_name,
        prepared.author_url.as_deref(),
        &prepared.content_markdown,
        &prepared.ip,
    )
    .await;
    if blocked {
        return Err(ApiError::forbidden(
            "COMMENT_REJECTED_AS_SPAM",
            "Comment was rejected as spam",
        ));
    }

    let submit_ip = prepared.ip;
    let comment = state
        .comments
        .create(NewComment {
            target_type,
            target_id,
            parent_id: None,
            author_name: prepared.author_name,
            author_email: prepared.author_email,
            author_url: prepared.author_url,
            content_markdown: prepared.content_markdown,
            content_html: prepared.content_html,
            initial_status: prepared.initial_status,
            ip_hash: prepared.ip_hash,
            user_agent_digest: prepared.user_agent_digest,
        })
        .await?;

    let comment = match precomputed_ai {
        Some(result) => {
            crate::http::ai::apply_precomputed_ai_assessment(&state, comment, result).await
        }
        None => crate::http::ai::moderate_comment_with_ai(&state, comment, &submit_ip).await,
    };

    // 被 AI 判为 spam / rejected 的评论跳过邮件通知与 Webhook，防止垃圾轰炸。
    if matches!(
        comment.status,
        CommentStatus::Pending | CommentStatus::Approved
    ) {
        notify_root_comment(&state, &comment).await;
        crate::http::webhooks::enqueue_event(
            &state,
            "comment.created",
            serde_json::json!({
                "title": format!("{} 发表了新评论", comment.author_name),
                "summary": comment.content_markdown.chars().take(120).collect::<String>(),
                "comment_id": comment.id,
                "status": comment.status.as_str(),
            }),
        )
        .await;
    }

    let logo = state.site_settings.get().await?.logo_url;
    let status = comment.status.as_str().to_owned();
    let body = PublicCommentCreatedResponse {
        comment: to_public_comment(&comment, &logo, None, Vec::new()),
        status,
    };
    Ok(json_with_cache(&body, CACHE_NO_STORE))
}

/// 访客回复评论：只允许回复 approved 评论（其余按不存在处理），保留真实 `parent_id` 以支持展示「回复 @昵称」。
#[utoipa::path(
    post,
    path = "/api/public/comments/{id}/replies",
    tag = "Public Comments",
    operation_id = "replyComment",
    summary = "访客回复评论",
    description = "只允许回复 `approved` 状态的评论，其余一律 404 `COMMENT_NOT_FOUND`（不泄露未审核评论的存在）。回复子评论时保留真实 `parent_id` 并在列表展示层平铺到同一根下、返回 `reply_to_nickname`。若目标文章关闭了评论返回 403 `COMMENTS_CLOSED`。校验、限流、反垃圾与 AI 审核规则同 `POST /api/public/comments`。",
    params(("id" = i64, Path, description = "被回复的评论 ID")),
    request_body(content = ReplyCommentRequest, content_type = "application/json"),
    responses(
        (status = 200, description = "创建成功；`status` 供前端区分待审核/已发布/垃圾/已拒绝。响应禁止缓存（no-store）。", body = PublicCommentCreatedResponse),
        (status = 400, description = "参数校验、人机验证或反垃圾规则未通过", body = crate::openapi::ErrorResponse),
        (status = 403, description = "站点/文章评论已关闭（COMMENTS_CLOSED）或被 AI 高置信拦截（COMMENT_REJECTED_AS_SPAM）", body = crate::openapi::ErrorResponse),
        (status = 404, description = "被回复的评论不存在（COMMENT_NOT_FOUND）", body = crate::openapi::ErrorResponse),
        (status = 409, description = "重复提交（COMMENT_DUPLICATE）", body = crate::openapi::ErrorResponse),
        (status = 429, description = "提交过于频繁（RATE_LIMITED）", body = crate::openapi::ErrorResponse),
    )
)]
async fn reply_comment(
    State(state): State<AppState>,
    Path(comment_id): Path<i64>,
    peer: Option<ClientPeer>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<ReplyCommentRequest>,
) -> Result<Response, ApiError> {
    let parent = state
        .comments
        .find(comment_id)
        .await?
        .ok_or(CommentError::NotFound)?;
    // 只允许回复已批准的评论；回复未审核中的评论等同于不存在，不泄露其状态。
    if parent.status != CommentStatus::Approved {
        return Err(CommentError::NotFound.into());
    }
    // 若所属文章已关闭评论，拒绝新增回复（与 create_comment 保持一致）。
    if parent.target_type == CommentTargetType::Article {
        let article = state
            .content
            .find_article(parent.target_id)
            .await?
            .ok_or(CommentError::TargetNotFound)?;
        if !article.allow_comments {
            return Err(CommentError::Closed.into());
        }
    }

    let integrations = anti_spam::load_integration_settings(&state).await?;
    let reply_to_nickname = if parent.parent_id.is_some() {
        Some(parent.author_name.clone())
    } else {
        None
    };
    if anti_spam::is_honeypot_triggered(&integrations, request.fax.as_deref()) {
        return Ok(silent_honeypot_response(
            &request.nickname,
            reply_to_nickname,
        ));
    }

    let prepared = prepare_submission(
        &state,
        &headers,
        peer.as_ref(),
        &integrations,
        &request.nickname,
        &request.email,
        request.website.as_deref(),
        &request.content,
        request.form_rendered_at,
        request.captcha_token.as_deref(),
    )
    .await?;

    let (blocked, precomputed_ai) = crate::http::ai::precheck_comment_block_with_ai(
        &state,
        &prepared.author_name,
        prepared.author_url.as_deref(),
        &prepared.content_markdown,
        &prepared.ip,
    )
    .await;
    if blocked {
        return Err(ApiError::forbidden(
            "COMMENT_REJECTED_AS_SPAM",
            "Comment was rejected as spam",
        ));
    }

    let submit_ip = prepared.ip;
    // 保留直接父评论 ID（Repository 会自动把 root_id 指向顶层根评论），以便展示「回复 @昵称」。
    let comment = state
        .comments
        .create(NewComment {
            target_type: parent.target_type,
            target_id: parent.target_id,
            parent_id: Some(parent.id),
            author_name: prepared.author_name,
            author_email: prepared.author_email,
            author_url: prepared.author_url,
            content_markdown: prepared.content_markdown,
            content_html: prepared.content_html,
            initial_status: prepared.initial_status,
            ip_hash: prepared.ip_hash,
            user_agent_digest: prepared.user_agent_digest,
        })
        .await?;

    let comment = match precomputed_ai {
        Some(result) => {
            crate::http::ai::apply_precomputed_ai_assessment(&state, comment, result).await
        }
        None => crate::http::ai::moderate_comment_with_ai(&state, comment, &submit_ip).await,
    };

    // 被 AI 判为 spam / rejected 的回复不向被回复者发送邮件通知。
    if matches!(
        comment.status,
        CommentStatus::Pending | CommentStatus::Approved
    ) {
        crate::notify::enqueue_comment_notifications(
            &state,
            &comment,
            aries_core::email::CommentNoticeKind::Reply,
            std::slice::from_ref(&parent.author_email),
        )
        .await;
    }

    let logo = state.site_settings.get().await?.logo_url;
    let status = comment.status.as_str().to_owned();
    let body = PublicCommentCreatedResponse {
        comment: to_public_comment(&comment, &logo, reply_to_nickname, Vec::new()),
        status,
    };
    Ok(json_with_cache(&body, CACHE_NO_STORE))
}

// ============================================================
// 公开互动：评论点赞与 Markdown 预览
// ============================================================

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct PublicCommentLikeResponse {
    /// 当前客户端指纹是否处于已点赞状态。
    liked: bool,
    /// 最新点赞总数。
    like_count: i64,
}

/// 访客点赞/取消点赞评论：按客户端指纹 SHA-256 去重，仅允许对已批准评论操作。
#[utoipa::path(
    post,
    path = "/api/public/comments/{id}/like",
    tag = "Public Comments",
    operation_id = "toggleCommentLike",
    summary = "评论点赞/取消点赞",
    description = "按客户端指纹 SHA-256 去重切换点赞状态（已赞则取消，未赞则加一）。仅允许操作 `approved` 状态的评论，其余返回 404。同一客户端 60 秒最多 30 次。",
    params(("id" = i64, Path, description = "评论 ID")),
    responses(
        (status = 200, description = "点赞状态已更新（no-store）", body = PublicCommentLikeResponse),
        (status = 404, description = "评论不存在或未公开（COMMENT_NOT_FOUND）", body = crate::openapi::ErrorResponse),
        (status = 429, description = "操作过于频繁（RATE_LIMITED）", body = crate::openapi::ErrorResponse),
    )
)]
async fn toggle_comment_like(
    State(state): State<AppState>,
    Path(comment_id): Path<i64>,
    peer: Option<ClientPeer>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let ip = rate_limit_ip(&headers, peer.as_ref());
    let rate_key = format!("comment-like:{ip}");
    let decision =
        state
            .rate_limiter
            .check(&rate_key, INTERACTION_RATE_LIMIT, INTERACTION_RATE_WINDOW);
    if !decision.allowed() {
        return Err(ApiError::rate_limited_retry_after(decision.retry_after()));
    }
    let fingerprint_hash =
        hex_digest(client_fingerprint_with_peer(&headers, peer.as_ref()).as_bytes());
    let result = state
        .comments
        .toggle_like(comment_id, &fingerprint_hash)
        .await?;
    Ok(json_with_cache(
        &PublicCommentLikeResponse {
            liked: result.liked,
            like_count: result.like_count,
        },
        CACHE_NO_STORE,
    ))
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct PublicCommentPreviewRequest {
    /// 待预览的 Markdown 原文（最多 2000 字符）。
    content: String,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct PublicCommentPreviewResponse {
    /// 服务端 Comrak 渲染并 Sanitize 后的 HTML，与真实发布效果完全一致。
    html: String,
}

/// 访客评论 Markdown 预览：复用与真实发布完全一致的渲染与消毒管线。
#[utoipa::path(
    post,
    path = "/api/public/comments/preview",
    tag = "Public Comments",
    operation_id = "previewPublicComment",
    summary = "评论 Markdown 实时预览",
    description = "使用与真实发表完全一致的服务端 Comrak + Ammonia 管线渲染评论预览 HTML，空白输入返回空字符串，超长返回 400 `INVALID_COMMENT_CONTENT`。",
    request_body(content = PublicCommentPreviewRequest, content_type = "application/json"),
    responses(
        (status = 200, description = "渲染结果（no-store）", body = PublicCommentPreviewResponse),
        (status = 400, description = "内容超长（INVALID_COMMENT_CONTENT）", body = crate::openapi::ErrorResponse),
        (status = 429, description = "请求过于频繁（RATE_LIMITED）", body = crate::openapi::ErrorResponse),
    )
)]
async fn preview_comment_markdown(
    State(state): State<AppState>,
    peer: Option<ClientPeer>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<PublicCommentPreviewRequest>,
) -> Result<Response, ApiError> {
    let ip = rate_limit_ip(&headers, peer.as_ref());
    let rate_key = format!("comment-preview:{ip}");
    let decision =
        state
            .rate_limiter
            .check(&rate_key, INTERACTION_RATE_LIMIT, INTERACTION_RATE_WINDOW);
    if !decision.allowed() {
        return Err(ApiError::rate_limited_retry_after(decision.retry_after()));
    }
    let trimmed = request.content.trim();
    if trimmed.is_empty() {
        return Ok(json_with_cache(
            &PublicCommentPreviewResponse {
                html: String::new(),
            },
            CACHE_NO_STORE,
        ));
    }
    validate_content_length(trimmed)?;
    let html = render_markdown(&state, trimmed.to_owned()).await?;
    Ok(json_with_cache(
        &PublicCommentPreviewResponse { html },
        CACHE_NO_STORE,
    ))
}
