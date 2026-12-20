//! Admin 评论管理：列表、详情、审核（状态变更）、管理员回复、删除。
//! 隐私边界：Admin 需要看到访客 Email 辅助审核判断；Public API 永不返回该字段。

use std::str::FromStr;

use aries_core::{
    auth::{AuditEvent, Permission},
    comments::{
        AdminReply, AiRisk, Comment, CommentListQuery, CommentStatus, CommentStatusChange,
        CommentStatusCounts, CommentTargetType,
    },
};
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, patch, post},
};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::state::AppState;

use super::{articles::render_markdown, auth::CurrentUser, error::ApiError, extract::ApiJson};

/// 评论内容长度下限（字符）。
const MIN_COMMENT_LENGTH: usize = 1;
/// 评论内容长度上限（字符），与数据库 CHECK 一致。
const MAX_COMMENT_LENGTH: usize = 2_000;
/// 批量操作单次允许的最大评论 ID 数量。
const MAX_BATCH_IDS: usize = 100;

/// 注册评论管理路由（挂载在 `/api/admin` 下）。
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/comments", get(list_comments))
        .route("/comments/preview", post(preview_admin_comment))
        .route("/comments/batch-status", post(batch_change_comment_status))
        .route("/comments/batch-delete", post(batch_delete_comments))
        .route("/comments/purge", post(purge_comments))
        .route(
            "/comments/{id}",
            axum::routing::get(get_comment).delete(delete_comment),
        )
        .route("/comments/{id}/status", patch(change_comment_status))
        .route("/comments/{id}/pin", patch(pin_comment))
        .route("/comments/{id}/reply", post(reply_to_comment))
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
struct CommentListParams {
    #[serde(default = "super::default_page")]
    page: u32,
    #[serde(default = "super::default_page_size")]
    page_size: u32,
    /// 按状态筛选：`pending` / `approved` / `rejected` / `spam` / `recycled`。
    status: Option<String>,
    /// 按目标类型筛选：`article` / `page` / `link`。
    target_type: Option<String>,
    /// 按目标 ID 筛选。
    target_id: Option<i64>,
    /// 按 AI 审核风险筛选：`safe` / `suspicious` / `spam`。
    ai_risk: Option<String>,
    /// 对内容 Markdown、评论者名称与访客邮箱做模糊匹配。
    keyword: Option<String>,
}

/// 各状态评论总计数（未软删），供管理端状态 Tab 角标展示。
#[derive(Debug, Serialize, utoipa::ToSchema)]
struct CommentStatusCountsResponse {
    all: i64,
    pending: i64,
    approved: i64,
    rejected: i64,
    spam: i64,
    recycled: i64,
}

impl From<CommentStatusCounts> for CommentStatusCountsResponse {
    /// 领域状态计数 → 响应 DTO。
    fn from(counts: CommentStatusCounts) -> Self {
        Self {
            all: counts.all,
            pending: counts.pending,
            approved: counts.approved,
            rejected: counts.rejected,
            spam: counts.spam,
            recycled: counts.recycled,
        }
    }
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct CommentPageResponse {
    items: Vec<CommentResponse>,
    /// 当前筛选条件下的评论总数。
    total: i64,
    page: u32,
    page_size: u32,
    /// 全局各状态评论计数（不受当前 status 筛选限制）。
    counts: CommentStatusCountsResponse,
}

/// 评论 DTO：不返回 `ip_hash`/`user_agent_digest` 等内部字段。
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub(super) struct CommentResponse {
    pub(super) id: i64,
    /// 评论目标类型：`article` / `page` / `link`。
    target_type: String,
    target_id: i64,
    /// 所属文章或页面的标题（未匹配或已删时为 null）。
    target_title: Option<String>,
    /// 所属文章或页面的 Slug（便于拼接前台直达链接）。
    target_slug: Option<String>,
    /// 所属根评论 ID（根评论为自身 ID）。
    root_id: Option<i64>,
    /// 直接父评论 ID；根评论为 null。
    parent_id: Option<i64>,
    /// 被回复父评论的作者昵称（根评论或父评论已删时为 null）。
    parent_author_name: Option<String>,
    /// 被回复父评论的内容摘要（最多 140 字）。
    parent_content_snippet: Option<String>,
    author_name: String,
    /// 仅 Admin API 返回，Public API 永不暴露。
    author_email: String,
    /// 访客 Cravatar 头像 URL（管理员回复为 null）。
    avatar_url: Option<String>,
    author_url: Option<String>,
    content_markdown: String,
    /// 服务端 Comrak 渲染并 Sanitize 后的 HTML，可安全直出。
    content_html: String,
    /// `pending` / `approved` / `rejected` / `spam` / `recycled`。
    status: String,
    is_admin_reply: bool,
    /// 是否由博主置顶（仅根评论可置顶）。
    is_pinned: bool,
    /// 公开端点赞计数。
    like_count: i64,
    /// 审核备注（状态变更时可选填写）。
    moderation_reason: Option<String>,
    /// 审核时间（RFC 3339）。
    #[serde(with = "time::serde::rfc3339::option")]
    moderated_at: Option<OffsetDateTime>,
    /// AI 审核结论（未审核为 null），供管理端辅助判断。
    ai_risk: Option<String>,
    /// AI 给出的简短理由。
    ai_reason: Option<String>,
    /// AI 置信度（0–1）。
    ai_confidence: Option<f32>,
    /// 创建时间（RFC 3339）。
    #[serde(with = "time::serde::rfc3339")]
    created_at: OffsetDateTime,
    /// 更新时间（RFC 3339）。
    #[serde(with = "time::serde::rfc3339")]
    updated_at: OffsetDateTime,
}

impl From<Comment> for CommentResponse {
    /// 领域评论 → Admin 响应 DTO（Admin 视图含访客 Email，Public API 不返回该字段）。
    fn from(comment: Comment) -> Self {
        let avatar_url = if comment.is_admin_reply || comment.author_email.trim().is_empty() {
            None
        } else {
            Some(super::public::comments::visitor_avatar(
                &comment.author_email,
            ))
        };
        Self {
            id: comment.id,
            target_type: comment.target_type.as_str().to_owned(),
            target_id: comment.target_id,
            target_title: comment.target_title,
            target_slug: comment.target_slug,
            root_id: comment.root_id,
            parent_id: comment.parent_id,
            parent_author_name: comment.parent_author_name,
            parent_content_snippet: comment.parent_content_snippet,
            author_name: comment.author_name,
            author_email: comment.author_email,
            avatar_url,
            author_url: comment.author_url,
            content_markdown: comment.content_markdown,
            content_html: comment.content_html,
            status: comment.status.as_str().to_owned(),
            is_admin_reply: comment.is_admin_reply,
            is_pinned: comment.is_pinned,
            like_count: comment.like_count,
            moderation_reason: comment.moderation_reason,
            moderated_at: comment.moderated_at,
            ai_risk: comment.ai_risk.map(|risk| risk.as_str().to_owned()),
            ai_reason: comment.ai_reason,
            ai_confidence: comment.ai_confidence,
            created_at: comment.created_at,
            updated_at: comment.updated_at,
        }
    }
}

/// 评论分页列表（Admin 视角，含访客 Email）；需要 `comments:moderate` 权限。
#[utoipa::path(
    get,
    path = "/api/admin/comments",
    tag = "Admin Comments",
    operation_id = "listComments",
    summary = "Admin 评论列表",
    description = "返回访客 Email 辅助审核判断；Public API 永不暴露该字段。支持按状态、目标类型/ID、关键词筛选。",
    security(("cookieAuth" = [])),
    params(CommentListParams),
    responses(
        (status = 200, description = "具备稳定 Total 语义的评论分页", body = CommentPageResponse),
        (status = 400, description = "status / target_type 参数非法", body = crate::openapi::ErrorResponse),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无评论审核权限", body = crate::openapi::ErrorResponse),
    )
)]
async fn list_comments(
    State(state): State<AppState>,
    current: CurrentUser,
    Query(params): Query<CommentListParams>,
) -> Result<Json<CommentPageResponse>, ApiError> {
    current.require(Permission::ModerateComments)?;
    let status = params
        .status
        .as_deref()
        .map(CommentStatus::from_str)
        .transpose()?;
    let target_type = params
        .target_type
        .as_deref()
        .map(CommentTargetType::from_str)
        .transpose()?;
    let ai_risk = params
        .ai_risk
        .as_deref()
        .map(AiRisk::from_str)
        .transpose()?;
    let page = params.page.max(1);
    let page_size = params.page_size.clamp(1, 100);
    // 空白关键字视为未筛选（与其他列表接口参数语义一致）。
    let result = state
        .comments
        .list(CommentListQuery {
            page,
            page_size,
            target_type,
            target_id: params.target_id,
            status,
            ai_risk,
            keyword: params
                .keyword
                .clone()
                .filter(|value| !value.trim().is_empty()),
        })
        .await?;
    Ok(Json(CommentPageResponse {
        items: result.items.into_iter().map(Into::into).collect(),
        total: result.total,
        page: result.page,
        page_size: result.page_size,
        counts: result.counts.into(),
    }))
}

/// 评论详情；需要 `comments:moderate` 权限。
#[utoipa::path(
    get,
    path = "/api/admin/comments/{id}",
    tag = "Admin Comments",
    operation_id = "getComment",
    summary = "评论详情",
    security(("cookieAuth" = [])),
    params(("id" = i64, Path, description = "评论 ID")),
    responses(
        (status = 200, description = "评论详情", body = CommentResponse),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无评论审核权限", body = crate::openapi::ErrorResponse),
        (status = 404, description = "评论不存在", body = crate::openapi::ErrorResponse),
    )
)]
async fn get_comment(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(comment_id): Path<i64>,
) -> Result<Json<CommentResponse>, ApiError> {
    current.require(Permission::ModerateComments)?;
    let comment = state
        .comments
        .find(comment_id)
        .await?
        .ok_or(aries_core::comments::CommentError::NotFound)?;
    Ok(Json(comment.into()))
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct ChangeCommentStatusRequest {
    /// 目标状态：`pending` / `approved` / `rejected` / `spam` / `recycled`。
    status: String,
    /// 审核备注（可选，trim 后非空才持久化）。
    reason: Option<String>,
}

/// 评论审核：按 core 状态机校验转换合法性，写审计（含备注）。
#[utoipa::path(
    patch,
    path = "/api/admin/comments/{id}/status",
    tag = "Admin Comments",
    operation_id = "changeCommentStatus",
    summary = "评论审核（状态变更）",
    description = "状态转换遵循 core 状态机：pending → approved/rejected/spam；approved/rejected/spam 之间可互相纠偏或移入 recycled；recycled → approved（恢复并公开）。非法转换返回 409 `INVALID_COMMENT_TRANSITION`。",
    security(("cookieAuth" = [])),
    params(("id" = i64, Path, description = "评论 ID")),
    request_body(content = ChangeCommentStatusRequest, content_type = "application/json"),
    responses(
        (status = 200, description = "状态变更成功", body = CommentResponse),
        (status = 400, description = "status 参数非法", body = crate::openapi::ErrorResponse),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无评论审核权限", body = crate::openapi::ErrorResponse),
        (status = 404, description = "评论不存在", body = crate::openapi::ErrorResponse),
        (status = 409, description = "非法状态转换（INVALID_COMMENT_TRANSITION）", body = crate::openapi::ErrorResponse),
    )
)]
async fn change_comment_status(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(comment_id): Path<i64>,
    ApiJson(request): ApiJson<ChangeCommentStatusRequest>,
) -> Result<Json<CommentResponse>, ApiError> {
    current.require(Permission::ModerateComments)?;
    let target = CommentStatus::from_str(&request.status)?;
    let existing = state
        .comments
        .find(comment_id)
        .await?
        .ok_or(aries_core::comments::CommentError::NotFound)?;
    // 状态机规则在 core（can_transition_to），HTTP 层负责把违规转换成 409。
    if !existing.status.can_transition_to(target) {
        return Err(aries_core::comments::CommentError::InvalidTransition {
            from: existing.status.as_str().to_owned(),
            to: target.as_str().to_owned(),
        }
        .into());
    }
    let reason = request.reason.filter(|value| !value.trim().is_empty());
    let comment = state
        .comments
        .change_status(CommentStatusChange {
            comment_id,
            new_status: target,
            moderator_id: current.user.id,
            reason,
        })
        .await?;
    state
        .auth
        .write_audit(AuditEvent {
            actor_user_id: Some(current.user.id),
            action: "comment.moderated".to_owned(),
            target_type: "comment".to_owned(),
            target_id: Some(comment.id.to_string()),
            metadata: serde_json::json!({
                "status": comment.status.as_str(),
                "reason": comment.moderation_reason,
            }),
        })
        .await?;
    Ok(Json(comment.into()))
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct AdminReplyCommentRequest {
    /// Markdown 源文本，长度 1–2000 字符。
    content_markdown: String,
    /// 若被回复评论处于 `pending` 状态且设为 `true`，回复时一并将其审核通过。
    #[serde(default)]
    approve_parent: bool,
}

/// 管理员回复：与访客评论共用渲染管线，直接置 `approved` 并通知被回复者。
#[utoipa::path(
    post,
    path = "/api/admin/comments/{id}/reply",
    tag = "Admin Comments",
    operation_id = "replyToComment",
    summary = "管理员回复评论",
    description = "Markdown 渲染并 Sanitize 后返回，状态直接为 `approved` 并公开，署名取操作管理员的展示名。若 `approve_parent = true` 且原评论处于 `pending` 状态，将同时审核通过原评论。",
    security(("cookieAuth" = [])),
    params(("id" = i64, Path, description = "被回复的评论 ID")),
    request_body(content = AdminReplyCommentRequest, content_type = "application/json"),
    responses(
        (status = 201, description = "回复已创建并公开", body = CommentResponse),
        (status = 400, description = "内容长度非法（INVALID_COMMENT_CONTENT）", body = crate::openapi::ErrorResponse),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无评论审核权限", body = crate::openapi::ErrorResponse),
        (status = 404, description = "被回复的评论不存在", body = crate::openapi::ErrorResponse),
    )
)]
async fn reply_to_comment(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(comment_id): Path<i64>,
    ApiJson(request): ApiJson<AdminReplyCommentRequest>,
) -> Result<(StatusCode, Json<CommentResponse>), ApiError> {
    current.require(Permission::ModerateComments)?;
    let content = request.content_markdown.trim().to_owned();
    if !(MIN_COMMENT_LENGTH..=MAX_COMMENT_LENGTH).contains(&content.chars().count()) {
        return Err(aries_core::comments::CommentError::ContentLength.into());
    }
    let target = state
        .comments
        .find(comment_id)
        .await?
        .ok_or(aries_core::comments::CommentError::NotFound)?;
    // 管理员回复待审评论时若勾选「同时通过审核」，先置为 approved 并记录审计，避免访客看到孤立回复。
    if request.approve_parent && target.status == CommentStatus::Pending {
        state
            .comments
            .change_status(CommentStatusChange {
                comment_id: target.id,
                new_status: CommentStatus::Approved,
                moderator_id: current.user.id,
                reason: None,
            })
            .await?;
        state
            .auth
            .write_audit(AuditEvent {
                actor_user_id: Some(current.user.id),
                action: "comment.moderated".to_owned(),
                target_type: "comment".to_owned(),
                target_id: Some(target.id.to_string()),
                metadata: serde_json::json!({
                    "status": "approved",
                    "via": "reply_approve_parent",
                }),
            })
            .await?;
    }
    // 与访客评论共用同一渲染管线：Markdown → Sanitized HTML。
    let rendered_html = render_markdown(&state, content.clone()).await?;
    let comment = state
        .comments
        .create_admin_reply(AdminReply {
            target_type: target.target_type,
            target_id: target.target_id,
            parent_id: Some(target.id),
            author_name: current.user.display_name,
            content_markdown: content,
            content_html: rendered_html,
            moderator_id: current.user.id,
        })
        .await?;
    state
        .auth
        .write_audit(AuditEvent {
            actor_user_id: Some(current.user.id),
            action: "comment.reply_created".to_owned(),
            target_type: "comment".to_owned(),
            target_id: Some(comment.id.to_string()),
            metadata: serde_json::json!({ "parent_id": comment_id }),
        })
        .await?;
    // 管理员回复后邮件通知被回复的访客（被回复者是管理员时无访客 Email，notify 层剔除空值）。
    crate::notify::enqueue_comment_notifications(
        &state,
        &comment,
        aries_core::email::CommentNoticeKind::Reply,
        std::slice::from_ref(&target.author_email),
    )
    .await;
    Ok((StatusCode::CREATED, Json(comment.into())))
}

/// 物理删除评论：仅 `recycled` 状态允许，删除不可恢复，写审计。
#[utoipa::path(
    delete,
    path = "/api/admin/comments/{id}",
    tag = "Admin Comments",
    operation_id = "deleteComment",
    summary = "物理删除评论",
    description = "仅 `recycled` 状态允许物理删除，其余状态返回 409 `COMMENT_NOT_RECYCLED`。删除不可恢复。",
    security(("cookieAuth" = [])),
    params(("id" = i64, Path, description = "评论 ID")),
    responses(
        (status = 204, description = "评论已物理删除"),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无评论审核权限", body = crate::openapi::ErrorResponse),
        (status = 404, description = "评论不存在", body = crate::openapi::ErrorResponse),
        (status = 409, description = "评论未进入 recycled 状态（COMMENT_NOT_RECYCLED）", body = crate::openapi::ErrorResponse),
    )
)]
async fn delete_comment(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(comment_id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    current.require(Permission::ModerateComments)?;
    let existing = state
        .comments
        .find(comment_id)
        .await?
        .ok_or(aries_core::comments::CommentError::NotFound)?;
    // 与文章删除一致：只有 recycled 状态允许物理删除，Repository 事务内二次校验。
    if existing.status != CommentStatus::Recycled {
        return Err(ApiError::conflict(
            "COMMENT_NOT_RECYCLED",
            "Comment must be recycled before deletion",
        ));
    }
    state.comments.delete(comment_id).await?;
    state
        .auth
        .write_audit(AuditEvent {
            actor_user_id: Some(current.user.id),
            action: "comment.deleted".to_owned(),
            target_type: "comment".to_owned(),
            target_id: Some(comment_id.to_string()),
            metadata: serde_json::json!({}),
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

// ============================================================
// 置顶、批量治理、清空与 Markdown 预览
// ============================================================

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct PinCommentRequest {
    /// true 置顶，false 取消置顶。
    is_pinned: bool,
}

/// 置顶/取消置顶根评论：仅根评论允许置顶，写审计。
#[utoipa::path(
    patch,
    path = "/api/admin/comments/{id}/pin",
    tag = "Admin Comments",
    operation_id = "pinComment",
    summary = "置顶或取消置顶评论",
    description = "仅允许置顶根评论（非回复），子评论返回 400。置顶评论将在展示端排在最前。",
    security(("cookieAuth" = [])),
    params(("id" = i64, Path, description = "评论 ID")),
    request_body(content = PinCommentRequest, content_type = "application/json"),
    responses(
        (status = 200, description = "置顶状态已更新", body = CommentResponse),
        (status = 400, description = "子评论不可置顶", body = crate::openapi::ErrorResponse),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无评论审核权限", body = crate::openapi::ErrorResponse),
        (status = 404, description = "评论不存在", body = crate::openapi::ErrorResponse),
    )
)]
async fn pin_comment(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(comment_id): Path<i64>,
    ApiJson(request): ApiJson<PinCommentRequest>,
) -> Result<Json<CommentResponse>, ApiError> {
    current.require(Permission::ModerateComments)?;
    let updated = state
        .comments
        .set_pinned(comment_id, request.is_pinned)
        .await?;
    state
        .auth
        .write_audit(AuditEvent {
            actor_user_id: Some(current.user.id),
            action: if request.is_pinned {
                "comment.pinned".to_owned()
            } else {
                "comment.unpinned".to_owned()
            },
            target_type: "comment".to_owned(),
            target_id: Some(comment_id.to_string()),
            metadata: serde_json::json!({ "is_pinned": request.is_pinned }),
        })
        .await?;
    Ok(Json(updated.into()))
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct BatchCommentStatusRequest {
    /// 目标评论 ID 列表（1–100 条）。
    ids: Vec<i64>,
    /// 目标状态：`approved` / `rejected` / `spam` / `recycled`。
    status: String,
    /// 可选审核备注。
    reason: Option<String>,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct BatchCommentDeleteRequest {
    /// 目标评论 ID 列表（1–100 条，仅 `recycled` 评论生效）。
    ids: Vec<i64>,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct BatchCommentActionResponse {
    /// 实际生效的条数。
    affected: i64,
    /// 因状态不允许或不存在而跳过的条数。
    skipped: i64,
}

/// 批量评论审核：按状态机过滤合法条目并一次性提交。
#[utoipa::path(
    post,
    path = "/api/admin/comments/batch-status",
    tag = "Admin Comments",
    operation_id = "batchChangeCommentStatus",
    summary = "批量修改评论状态",
    description = "单次最多 100 条；遵循 core 状态机，不允许迁移的条目自动计入 `skipped` 而非整批失败。",
    security(("cookieAuth" = [])),
    request_body(content = BatchCommentStatusRequest, content_type = "application/json"),
    responses(
        (status = 200, description = "批量操作完成", body = BatchCommentActionResponse),
        (status = 400, description = "ID 列表为空/超限或状态非法", body = crate::openapi::ErrorResponse),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无评论审核权限", body = crate::openapi::ErrorResponse),
    )
)]
async fn batch_change_comment_status(
    State(state): State<AppState>,
    current: CurrentUser,
    ApiJson(request): ApiJson<BatchCommentStatusRequest>,
) -> Result<Json<BatchCommentActionResponse>, ApiError> {
    current.require(Permission::ModerateComments)?;
    if request.ids.is_empty() || request.ids.len() > MAX_BATCH_IDS {
        return Err(ApiError::bad_request(
            "INVALID_BATCH_IDS",
            "ids must contain between 1 and 100 comment ids",
        ));
    }
    let target = CommentStatus::from_str(&request.status)?;
    let reason = request.reason.filter(|value| !value.trim().is_empty());
    let result = state
        .comments
        .batch_change_status(&request.ids, target, current.user.id, reason.clone())
        .await?;
    state
        .auth
        .write_audit(AuditEvent {
            actor_user_id: Some(current.user.id),
            action: "comment.batch_moderated".to_owned(),
            target_type: "comment".to_owned(),
            target_id: None,
            metadata: serde_json::json!({
                "status": target.as_str(),
                "reason": reason,
                "requested": request.ids.len(),
                "affected": result.affected,
                "skipped": result.skipped,
            }),
        })
        .await?;
    Ok(Json(BatchCommentActionResponse {
        affected: result.affected,
        skipped: result.skipped,
    }))
}

/// 批量永久删除回收站评论（仅 `recycled` 生效，其余计入 `skipped`）。
#[utoipa::path(
    post,
    path = "/api/admin/comments/batch-delete",
    tag = "Admin Comments",
    operation_id = "batchDeleteComments",
    summary = "批量永久删除评论",
    description = "单次最多 100 条；仅对处于 `recycled` 状态的评论生效，其余计入 `skipped`。",
    security(("cookieAuth" = [])),
    request_body(content = BatchCommentDeleteRequest, content_type = "application/json"),
    responses(
        (status = 200, description = "批量删除完成", body = BatchCommentActionResponse),
        (status = 400, description = "ID 列表为空或超限", body = crate::openapi::ErrorResponse),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无评论审核权限", body = crate::openapi::ErrorResponse),
    )
)]
async fn batch_delete_comments(
    State(state): State<AppState>,
    current: CurrentUser,
    ApiJson(request): ApiJson<BatchCommentDeleteRequest>,
) -> Result<Json<BatchCommentActionResponse>, ApiError> {
    current.require(Permission::ModerateComments)?;
    if request.ids.is_empty() || request.ids.len() > MAX_BATCH_IDS {
        return Err(ApiError::bad_request(
            "INVALID_BATCH_IDS",
            "ids must contain between 1 and 100 comment ids",
        ));
    }
    let result = state.comments.batch_delete(&request.ids).await?;
    state
        .auth
        .write_audit(AuditEvent {
            actor_user_id: Some(current.user.id),
            action: "comment.batch_deleted".to_owned(),
            target_type: "comment".to_owned(),
            target_id: None,
            metadata: serde_json::json!({
                "requested": request.ids.len(),
                "affected": result.affected,
                "skipped": result.skipped,
            }),
        })
        .await?;
    Ok(Json(BatchCommentActionResponse {
        affected: result.affected,
        skipped: result.skipped,
    }))
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct PurgeCommentsRequest {
    /// 仅支持 `spam` 或 `recycled`。
    status: String,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct PurgeCommentsResponse {
    /// 已清空的评论数。
    deleted: i64,
}

/// 一键清空垃圾评论或回收站，写审计。
#[utoipa::path(
    post,
    path = "/api/admin/comments/purge",
    tag = "Admin Comments",
    operation_id = "purgeComments",
    summary = "清空垃圾评论或回收站",
    description = "永久清除全部 `spam` 或 `recycled` 评论，其余状态返回 400。",
    security(("cookieAuth" = [])),
    request_body(content = PurgeCommentsRequest, content_type = "application/json"),
    responses(
        (status = 200, description = "清空完成", body = PurgeCommentsResponse),
        (status = 400, description = "status 非法（仅允许 spam/recycled）", body = crate::openapi::ErrorResponse),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无评论审核权限", body = crate::openapi::ErrorResponse),
    )
)]
async fn purge_comments(
    State(state): State<AppState>,
    current: CurrentUser,
    ApiJson(request): ApiJson<PurgeCommentsRequest>,
) -> Result<Json<PurgeCommentsResponse>, ApiError> {
    current.require(Permission::ModerateComments)?;
    let status = CommentStatus::from_str(&request.status)?;
    if !matches!(status, CommentStatus::Spam | CommentStatus::Recycled) {
        return Err(ApiError::bad_request(
            "INVALID_PURGE_STATUS",
            "only 'spam' and 'recycled' comments can be purged",
        ));
    }
    let deleted = state.comments.purge_by_status(status).await?;
    state
        .auth
        .write_audit(AuditEvent {
            actor_user_id: Some(current.user.id),
            action: "comment.purged".to_owned(),
            target_type: "comment".to_owned(),
            target_id: None,
            metadata: serde_json::json!({
                "status": status.as_str(),
                "deleted": deleted,
            }),
        })
        .await?;
    Ok(Json(PurgeCommentsResponse { deleted }))
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct AdminCommentPreviewRequest {
    /// 待预览的回复 Markdown（最多 2000 字符）。
    content: String,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct AdminCommentPreviewResponse {
    /// 服务端渲染并 Sanitize 后的 HTML。
    html: String,
}

/// 管理端回复 Markdown 预览：与访客评论共用同一渲染消毒管线。
#[utoipa::path(
    post,
    path = "/api/admin/comments/preview",
    tag = "Admin Comments",
    operation_id = "previewAdminComment",
    summary = "管理员回复 Markdown 预览",
    security(("cookieAuth" = [])),
    request_body(content = AdminCommentPreviewRequest, content_type = "application/json"),
    responses(
        (status = 200, description = "预览 HTML", body = AdminCommentPreviewResponse),
        (status = 400, description = "内容超长（INVALID_COMMENT_CONTENT）", body = crate::openapi::ErrorResponse),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无评论审核权限", body = crate::openapi::ErrorResponse),
    )
)]
async fn preview_admin_comment(
    State(state): State<AppState>,
    current: CurrentUser,
    ApiJson(request): ApiJson<AdminCommentPreviewRequest>,
) -> Result<Json<AdminCommentPreviewResponse>, ApiError> {
    current.require(Permission::ModerateComments)?;
    let trimmed = request.content.trim();
    if trimmed.is_empty() {
        return Ok(Json(AdminCommentPreviewResponse {
            html: String::new(),
        }));
    }
    if trimmed.chars().count() > MAX_COMMENT_LENGTH {
        return Err(aries_core::comments::CommentError::ContentLength.into());
    }
    let html = render_markdown(&state, trimmed.to_owned()).await?;
    Ok(Json(AdminCommentPreviewResponse { html }))
}
