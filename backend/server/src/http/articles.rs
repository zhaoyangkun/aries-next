//! Admin 文章管理端点：CRUD、状态流转、修订历史、排序移动与 Markdown 导出。
use std::{
    collections::HashSet,
    io::{Cursor, Write},
    str::FromStr,
};

use aries_core::{
    auth::{AuditEvent, Permission},
    content::{
        Article, ArticleListQuery, ArticleRevision, ArticleSort, ArticleStatus, ContentError,
        MoveDirection, NewArticle, RevisionRestore, SortOrder, normalize_slug,
    },
    preflight::{ArticlePreflight, PreflightIssue, PreflightSeverity, evaluate_article},
};
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use serde::{Deserialize, Serialize};

use crate::{http::article_markdown, state::AppState};

use super::{
    auth::{CurrentUser, hash_password},
    error::ApiError,
    extract::ApiJson,
};

const MAX_MARKDOWN_LENGTH: usize = 1_000_000;
const MIN_ACCESS_PASSWORD_LENGTH: usize = 6;
const MAX_ARTICLE_EXPORT_BATCH: usize = 100;

/// 注册文章管理路由：CRUD、状态流转、修订、排序移动与 Markdown 导出（挂载在 `/api/admin` 下）。
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/articles", get(list_articles).post(create_article))
        .route("/articles/preview", post(preview_article))
        .route("/articles/preflight", post(preflight_article))
        .route("/articles/export", post(export_articles))
        .route(
            "/articles/{id}",
            get(get_article).put(update_article).delete(delete_article),
        )
        .route("/articles/{id}/export", get(export_article))
        .route("/articles/{id}/status", axum::routing::patch(change_status))
        .route("/articles/{id}/schedule", post(schedule_article))
        .route("/articles/{id}/unschedule", post(unschedule_article))
        .route(
            "/articles/{id}/preview-links",
            get(list_preview_links).post(create_preview_link),
        )
        .route(
            "/articles/{id}/preview-links/{link_id}",
            axum::routing::delete(revoke_preview_link),
        )
        .route("/articles/reorder", put(reorder_articles))
        .route("/articles/{id}/move", put(move_article))
        .route("/articles/{id}/revisions", get(list_revisions))
        .route(
            "/articles/{id}/revisions/{rev}/restore",
            post(restore_revision),
        )
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
struct ArticleListParams {
    /// 页码，从 1 开始。
    #[serde(default = "super::default_page")]
    page: u32,
    /// 每页条数。
    #[serde(default = "super::default_page_size")]
    page_size: u32,
    /// 标题/摘要关键字过滤。
    keyword: Option<String>,
    /// 按状态过滤：`draft` / `published` / `recycled`。
    status: Option<String>,
    /// 按分类 ID 过滤。
    category_id: Option<i64>,
    /// 按标签 ID 过滤。
    tag_id: Option<i64>,
    /// 排序字段白名单；非法值静默回退 `updated_at`。`sort_order` 为手动排序值（「排序」模式的拖拽/箭头调整）。
    sort: Option<String>,
    /// 排序方向；非法值静默回退 `desc`。稳定 Tie-breaker 恒为 `id DESC`。
    order: Option<String>,
}

/// 手写 double-option 反序列化：字段缺失走 `#[serde(default)]` 得到 `None`（不改动），
/// 显式 `null` 进入这里得到 `Some(None)`（清除），字符串得到 `Some(Some(_))`（设置）。
fn deserialize_nullable_string<'de, D>(deserializer: D) -> Result<Option<Option<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<String>::deserialize(deserializer).map(Some)
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct CreateArticleRequest {
    /// 文章标题（Trim 后非空，最长 200 字符）。
    title: String,
    /// URL 别名；缺省回退为标题。
    slug: Option<String>,
    /// 摘要，最长 500 字符。
    #[serde(default)]
    summary: String,
    /// AI 导读（TL;DR），由 `/api/admin/ai/editor/brief` 生成；不超过 500 字符。
    ai_brief: Option<String>,
    /// Markdown 原文，最长 1,000,000 字符。
    #[serde(default)]
    markdown_source: String,
    /// 所属分类 ID。
    category_id: Option<i64>,
    /// 封面图 URL。
    cover_url: Option<String>,
    /// SEO 关键字（Trim、排序、去重，最多 20 个，单个最长 50 字符）。
    #[serde(default)]
    seo_keywords: Vec<String>,
    /// 独立 SEO 标题；空串转为 `null`，公开页回退到文章标题。
    #[serde(default)]
    seo_title: Option<String>,
    /// 独立 SEO 描述；空串转为 `null`，公开页回退到摘要。
    #[serde(default)]
    seo_description: Option<String>,
    /// 自定义 Canonical HTTP(S) 绝对 URL；空串转为 `null`。
    #[serde(default)]
    canonical_url: Option<String>,
    /// 是否禁止搜索引擎索引。
    #[serde(default)]
    noindex: bool,
    /// 文章访问密码（明文，服务端以 Argon2id 哈希后存储，任何响应都不回显）。
    /// 新建时字段缺省或显式 `null` 都视为无密码；字符串表示设置新密码，
    /// Trim 后少于 6 个字符返回 400 `INVALID_ACCESS_PASSWORD`。
    #[serde(default, deserialize_with = "deserialize_nullable_string")]
    access_password: Option<Option<String>>,
    /// 是否允许评论，默认 `true`。
    #[serde(default = "default_true")]
    allow_comments: bool,
    /// 是否置顶，默认 `false`。
    #[serde(default)]
    is_pinned: bool,
    /// 关联标签 ID 列表。
    #[serde(default)]
    tag_ids: Vec<i64>,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct UpdateArticleRequest {
    /// 文章标题（Trim 后非空，最长 200 字符）。
    title: String,
    /// URL 别名；缺省时保持现有值。
    slug: Option<String>,
    /// 摘要，最长 500 字符。
    #[serde(default)]
    summary: String,
    /// AI 导读（TL;DR）；三层语义：缺省不改动、显式 null 清除、字符串设置。
    #[serde(default, deserialize_with = "deserialize_nullable_string")]
    ai_brief: Option<Option<String>>,
    /// Markdown 原文，最长 1,000,000 字符。
    #[serde(default)]
    markdown_source: String,
    /// 所属分类 ID。
    category_id: Option<i64>,
    /// 封面图 URL。
    cover_url: Option<String>,
    /// SEO 关键字（Trim、排序、去重，最多 20 个，单个最长 50 字符）。
    #[serde(default)]
    seo_keywords: Vec<String>,
    /// 独立 SEO 标题；空串转为 `null`，公开页回退到文章标题。
    #[serde(default)]
    seo_title: Option<String>,
    /// 独立 SEO 描述；空串转为 `null`，公开页回退到摘要。
    #[serde(default)]
    seo_description: Option<String>,
    /// 自定义 Canonical HTTP(S) 绝对 URL；空串转为 `null`。
    #[serde(default)]
    canonical_url: Option<String>,
    /// 是否禁止搜索引擎索引；缺省保持原值，兼容旧客户端。
    #[serde(default)]
    noindex: Option<bool>,
    /// 文章访问密码（明文，服务端以 Argon2id 哈希后存储，任何响应都不回显）。
    /// 三层语义：缺省不改动、显式 `null` 清除、字符串设置新密码（Trim 后少于 6 个字符返回 400）。
    #[serde(default, deserialize_with = "deserialize_nullable_string")]
    access_password: Option<Option<String>>,
    /// 是否允许评论，默认 `true`。
    #[serde(default = "default_true")]
    allow_comments: bool,
    /// 是否置顶，默认 `false`。
    #[serde(default)]
    is_pinned: bool,
    /// 关联标签 ID 列表。
    #[serde(default)]
    tag_ids: Vec<i64>,
    /// 乐观锁版本号：必须等于当前 `version`，否则返回 409 `ARTICLE_CONFLICT`。
    expected_version: i64,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct PreviewArticleRequest {
    /// Markdown 原文，最长 1,000,000 字符。
    markdown_source: String,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct PreflightArticleRequest {
    /// 既有文章 ID；新建文章为 `null`，用于 Slug 占用排除自身。
    article_id: Option<i64>,
    #[serde(flatten)]
    article: CreateArticleRequest,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct PreflightIssueResponse {
    code: String,
    severity: String,
    field: String,
    message: String,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct ArticlePreflightResponse {
    status: String,
    issues: Vec<PreflightIssueResponse>,
    #[serde(with = "time::serde::rfc3339")]
    checked_at: time::OffsetDateTime,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct ExportArticlesRequest {
    /// 待导出的文章 ID；去重后最多 100 篇，顺序即 ZIP 条目顺序。
    article_ids: Vec<i64>,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct RestoreRevisionRequest {
    /// 乐观锁版本号：必须等于当前 `version`，否则返回 409 `ARTICLE_CONFLICT`。
    expected_version: i64,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
enum ArticleStatusCommand {
    Publish,
    Recycle,
    Recover,
}

impl ArticleStatusCommand {
    const fn target(&self) -> ArticleStatus {
        match self {
            Self::Publish => ArticleStatus::Published,
            Self::Recycle => ArticleStatus::Recycled,
            Self::Recover => ArticleStatus::Draft,
        }
    }

    const fn audit_action(&self) -> &'static str {
        match self {
            Self::Publish => "article.published",
            Self::Recycle => "article.recycled",
            Self::Recover => "article.recovered",
        }
    }
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct ChangeArticleStatusRequest {
    /// 状态流转命令：`publish`（发布，draft → published）、`recycle`（回收）、`recover`（还原为草稿）。
    command: ArticleStatusCommand,
    /// 乐观锁版本号：必须等于当前 `version`，否则返回 409 `ARTICLE_CONFLICT`。
    expected_version: i64,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct ArticlePageResponse {
    /// 当前页文章列表。
    items: Vec<ArticleResponse>,
    /// 命中总数（稳定 Total 语义，与分页无关）。
    total: i64,
    /// 当前页码，从 1 开始。
    page: u32,
    /// 每页条数。
    page_size: u32,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct ArticleResponse {
    /// 文章 ID。
    id: i64,
    /// 作者用户 ID。
    author_id: i64,
    /// 所属分类 ID。
    category_id: Option<i64>,
    /// 文章状态：`draft` / `published` / `recycled`。
    #[schema(value_type = String, example = "published")]
    status: ArticleStatus,
    /// URL 别名。
    slug: String,
    /// 文章标题。
    title: String,
    /// 摘要。
    summary: String,
    /// AI 导读（TL;DR）；更新时字段缺省表示不改动，显式 null 清除。
    ai_brief: Option<String>,
    /// 封面图 URL。
    cover_url: Option<String>,
    /// Markdown 原文。
    markdown_source: String,
    /// 服务端渲染并 Sanitization 后的 HTML。
    rendered_html: String,
    /// SEO 关键字列表。
    seo_keywords: Vec<String>,
    seo_title: Option<String>,
    seo_description: Option<String>,
    canonical_url: Option<String>,
    noindex: bool,
    /// 关联标签 ID 列表。
    tag_ids: Vec<i64>,
    /// 是否设置了访问密码（任何响应都不回显密码或哈希）。
    password_protected: bool,
    /// 是否允许评论。
    allow_comments: bool,
    /// 是否置顶。
    is_pinned: bool,
    /// 乐观锁版本号：每次更新递增。
    version: i64,
    /// 定时发布时间；非 `scheduled` 状态为 `null`。
    #[serde(with = "time::serde::rfc3339::option")]
    scheduled_at: Option<time::OffsetDateTime>,
    /// 发布时间；草稿为 `null`。
    #[serde(with = "time::serde::rfc3339::option")]
    published_at: Option<time::OffsetDateTime>,
    /// 创建时间（RFC 3339）。
    #[serde(with = "time::serde::rfc3339")]
    created_at: time::OffsetDateTime,
    /// 更新时间（RFC 3339）。
    #[serde(with = "time::serde::rfc3339")]
    updated_at: time::OffsetDateTime,
}

impl From<Article> for ArticleResponse {
    /// 领域文章 → Admin 响应 DTO（不暴露访问密码 Hash，只给受保护标记）。
    fn from(article: Article) -> Self {
        Self {
            id: article.id,
            author_id: article.author_id,
            category_id: article.category_id,
            status: article.status,
            slug: article.slug,
            title: article.title,
            summary: article.summary,
            ai_brief: article.ai_brief,
            cover_url: article.cover_url,
            markdown_source: article.markdown_source,
            rendered_html: article.rendered_html,
            seo_keywords: article.seo_keywords,
            seo_title: article.seo_title,
            seo_description: article.seo_description,
            canonical_url: article.canonical_url,
            noindex: article.noindex,
            tag_ids: article.tag_ids,
            password_protected: article.password_protected,
            allow_comments: article.allow_comments,
            is_pinned: article.is_pinned,
            version: article.version,
            scheduled_at: article.scheduled_at,
            published_at: article.published_at,
            created_at: article.created_at,
            updated_at: article.updated_at,
        }
    }
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct PreviewArticleResponse {
    /// 经过 `comrak` 渲染和 `ammonia` Sanitization 的 HTML。
    rendered_html: String,
}

/// Revision 响应不回显 `access_password`，只暴露是否受密码保护。
#[derive(Debug, Serialize, utoipa::ToSchema)]
struct RevisionResponse {
    /// 版本号，从 1 开始递增。
    revision_no: i64,
    /// 当时标题。
    title: String,
    /// 当时 URL 别名。
    slug: String,
    /// 当时摘要。
    summary: String,
    /// 当时 AI 导读（TL;DR）。
    ai_brief: Option<String>,
    /// 当时分类 ID。
    category_id: Option<i64>,
    /// 当时封面图 URL。
    cover_url: Option<String>,
    /// 当时 SEO 关键字列表。
    seo_keywords: Vec<String>,
    seo_title: Option<String>,
    seo_description: Option<String>,
    canonical_url: Option<String>,
    noindex: bool,
    /// 当时关联标签 ID 列表。
    tag_ids: Vec<i64>,
    /// 当时是否设置了访问密码（不回显密码哈希）。
    password_protected: bool,
    /// 当时是否允许评论。
    allow_comments: bool,
    /// 当时是否置顶。
    is_pinned: bool,
    /// 当时 Markdown 原文。
    markdown_source: String,
    /// 操作者用户 ID。
    operator_id: i64,
    /// 版本创建时间（RFC 3339）。
    #[serde(with = "time::serde::rfc3339")]
    created_at: time::OffsetDateTime,
}

impl From<ArticleRevision> for RevisionResponse {
    /// 领域修订 → 响应 DTO。
    fn from(revision: ArticleRevision) -> Self {
        Self {
            revision_no: revision.revision_no,
            title: revision.metadata.title,
            slug: revision.metadata.slug,
            summary: revision.metadata.summary,
            ai_brief: revision.metadata.ai_brief,
            category_id: revision.metadata.category_id,
            cover_url: revision.metadata.cover_url,
            seo_keywords: revision.metadata.seo_keywords,
            seo_title: revision.metadata.seo_title,
            seo_description: revision.metadata.seo_description,
            canonical_url: revision.metadata.canonical_url,
            noindex: revision.metadata.noindex,
            tag_ids: revision.metadata.tag_ids,
            password_protected: revision.metadata.access_password_hash.is_some(),
            allow_comments: revision.metadata.allow_comments,
            is_pinned: revision.metadata.is_pinned,
            markdown_source: revision.markdown_source,
            operator_id: revision.operator_id,
            created_at: revision.created_at,
        }
    }
}

/// 管理端文章分页列表：支持状态/分类/标签/关键词过滤与排序白名单。
#[utoipa::path(
    get,
    path = "/api/admin/articles",
    tag = "Admin Articles",
    operation_id = "listArticles",
    summary = "分页查询文章列表",
    description = "返回具备稳定 Total 语义的 Article Page。非法排序参数静默回退默认值，列表接口不因排序参数报错。",
    security(("cookieAuth" = [])),
    params(ArticleListParams),
    responses(
        (status = 200, description = "返回具备稳定 Total 语义的 Article Page", body = ArticlePageResponse),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无 content:manage 权限", body = crate::openapi::ErrorResponse),
    )
)]
async fn list_articles(
    State(state): State<AppState>,
    current: CurrentUser,
    Query(params): Query<ArticleListParams>,
) -> Result<Json<ArticlePageResponse>, ApiError> {
    current.require(Permission::ManageContent)?;
    let status = params
        .status
        .as_deref()
        .map(ArticleStatus::from_str)
        .transpose()?;
    let (sort, order) = parse_sort(params.sort.as_deref(), params.order.as_deref());
    let page = state
        .content
        .list_articles(ArticleListQuery {
            page: params.page,
            page_size: params.page_size,
            keyword: params.keyword,
            status,
            category_id: params.category_id,
            tag_id: params.tag_id,
            sort,
            order,
        })
        .await?;

    Ok(Json(ArticlePageResponse {
        items: page.items.into_iter().map(Into::into).collect(),
        total: page.total,
        page: page.page,
        page_size: page.page_size,
    }))
}

/// 文章详情（Admin 端）：含访问密码保护标记，永不回传密码 Hash。
#[utoipa::path(
    get,
    path = "/api/admin/articles/{id}",
    tag = "Admin Articles",
    operation_id = "getArticle",
    summary = "获取文章详情",
    description = "返回 Article 的 Markdown 原文和当前版本。",
    security(("cookieAuth" = [])),
    params(("id" = i64, Path, description = "文章 ID")),
    responses(
        (status = 200, description = "返回 Article 的 Markdown 原文和当前版本", body = ArticleResponse),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无 content:manage 权限", body = crate::openapi::ErrorResponse),
        (status = 404, description = "文章不存在（ARTICLE_NOT_FOUND）", body = crate::openapi::ErrorResponse),
    )
)]
async fn get_article(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(article_id): Path<i64>,
) -> Result<Json<ArticleResponse>, ApiError> {
    current.require(Permission::ManageContent)?;
    let article = state
        .content
        .find_article(article_id)
        .await?
        .ok_or(aries_core::content::ContentError::NotFound)?;
    Ok(Json(article.into()))
}

/// 导出单篇文章为带 YAML Frontmatter 的 Markdown 附件，支持所有管理端文章状态。
#[utoipa::path(
    get,
    path = "/api/admin/articles/{id}/export",
    tag = "Admin Articles",
    operation_id = "exportArticle",
    summary = "导出单篇 Markdown 文章",
    description = "返回文章已保存的 YAML Frontmatter + Markdown 原文；支持草稿、定时、已发布、回收站及密码保护文章。",
    security(("cookieAuth" = [])),
    params(("id" = i64, Path, description = "文章 ID")),
    responses(
        (status = 200, description = "Markdown 附件", content_type = "text/markdown; charset=utf-8", body = String),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无 content:manage 权限", body = crate::openapi::ErrorResponse),
        (status = 404, description = "文章不存在（ARTICLE_NOT_FOUND）", body = crate::openapi::ErrorResponse),
    )
)]
async fn export_article(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(article_id): Path<i64>,
) -> Result<Response, ApiError> {
    current.require(Permission::ManageContent)?;
    let (file_name, markdown) = load_article_export(&state, article_id).await?;
    let fallback = format!("article-{article_id}.md");
    attachment_response(
        markdown,
        "text/markdown; charset=utf-8",
        &file_name,
        &fallback,
    )
}

/// 将所选文章打包为 ZIP；任一篇文章缺失时整批失败，避免产生不完整的导出结果。
#[utoipa::path(
    post,
    path = "/api/admin/articles/export",
    tag = "Admin Articles",
    operation_id = "exportArticles",
    summary = "批量导出 Markdown 文章",
    description = "将最多 100 篇文章的 YAML Frontmatter + Markdown 原文打包为 ZIP；重复 ID 自动去重，任一文章不存在则整批返回 404。",
    security(("cookieAuth" = [])),
    request_body(content = ExportArticlesRequest, content_type = "application/json"),
    responses(
        (status = 200, description = "包含 Markdown 文件的 ZIP 附件", content_type = "application/zip", body = String),
        (status = 400, description = "未选择文章或超过 100 篇上限", body = crate::openapi::ErrorResponse),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无 content:manage 权限", body = crate::openapi::ErrorResponse),
        (status = 404, description = "批次中存在缺失文章（ARTICLE_NOT_FOUND）", body = crate::openapi::ErrorResponse),
    )
)]
async fn export_articles(
    State(state): State<AppState>,
    current: CurrentUser,
    ApiJson(request): ApiJson<ExportArticlesRequest>,
) -> Result<Response, ApiError> {
    current.require(Permission::ManageContent)?;
    if request.article_ids.is_empty() {
        return Err(ApiError::bad_request(
            "EMPTY_ARTICLE_EXPORT",
            "At least one article must be selected",
        ));
    }
    let mut seen = HashSet::with_capacity(request.article_ids.len());
    let article_ids: Vec<i64> = request
        .article_ids
        .into_iter()
        .filter(|article_id| seen.insert(*article_id))
        .collect();
    if article_ids.len() > MAX_ARTICLE_EXPORT_BATCH {
        return Err(ApiError::bad_request(
            "ARTICLE_EXPORT_LIMIT_EXCEEDED",
            "At most 100 articles can be exported at once",
        ));
    }

    let mut entries = Vec::with_capacity(article_ids.len());
    for article_id in article_ids {
        entries.push(load_article_export(&state, article_id).await?);
    }
    let archive = tokio::task::spawn_blocking(|| build_markdown_zip(entries))
        .await
        .map_err(ApiError::internal_logged)?
        .map_err(ApiError::internal_logged)?;
    let stamp = time::OffsetDateTime::now_utc().unix_timestamp();
    let file_name = format!("aries-articles-{stamp}.zip");
    attachment_response(archive, "application/zip", &file_name, &file_name)
}

/// 读取文章及其分类、标签，生成统一 Markdown 导出内容与唯一文件名。
async fn load_article_export(
    state: &AppState,
    article_id: i64,
) -> Result<(String, String), ApiError> {
    let article = state
        .content
        .find_article(article_id)
        .await?
        .ok_or(ContentError::NotFound)?;
    let category = match article.category_id {
        Some(category_id) => state.content.find_category(category_id).await?,
        None => None,
    };
    let tags = state.content.list_tags_of_article(article.id).await?;
    let file_name = article_markdown::article_markdown_filename(&article);
    let markdown = article_markdown::build_article_markdown(&article, category.as_ref(), &tags);
    Ok((file_name, markdown))
}

/// 在阻塞线程中压缩 Markdown；文章 ID 已包含在文件名中，可避免同名条目覆盖。
fn build_markdown_zip(entries: Vec<(String, String)>) -> Result<Vec<u8>, zip::result::ZipError> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (file_name, markdown) in entries {
        writer.start_file(file_name, options)?;
        writer.write_all(markdown.as_bytes())?;
    }
    Ok(writer.finish()?.into_inner())
}

/// 构造禁止缓存的附件响应；ASCII fallback 保证下载头始终有效，UTF-8 名称经 RFC 5987 编码。
fn attachment_response(
    body: impl IntoResponse,
    content_type: &'static str,
    file_name: &str,
    fallback: &str,
) -> Result<Response, ApiError> {
    let disposition = format!(
        "attachment; filename=\"{fallback}\"; filename*=UTF-8''{}",
        encode_rfc5987(file_name)
    );
    let disposition = HeaderValue::from_str(&disposition).map_err(ApiError::internal_logged)?;
    let mut response = body.into_response();
    response
        .headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    response
        .headers_mut()
        .insert(header::CONTENT_DISPOSITION, disposition);
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}

/// 按 RFC 5987 attr-char 白名单编码 UTF-8 文件名字节。
fn encode_rfc5987(value: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(byte));
        } else {
            encoded.push('%');
            encoded.push(char::from(HEX[usize::from(byte >> 4)]));
            encoded.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
    }
    encoded
}

/// 对编辑器当前快照执行发布预检；需要 `content:manage`，不持久化内容。
#[utoipa::path(
    post,
    path = "/api/admin/articles/preflight",
    tag = "Admin Articles",
    operation_id = "preflightArticle",
    summary = "执行文章发布预检",
    security(("cookieAuth" = [])),
    request_body(content = PreflightArticleRequest, content_type = "application/json"),
    responses(
        (status = 200, description = "预检结果", body = ArticlePreflightResponse),
        (status = 400, description = "请求内容非法", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无 content:manage 权限", body = crate::openapi::ErrorResponse),
    )
)]
async fn preflight_article(
    State(state): State<AppState>,
    current: CurrentUser,
    ApiJson(request): ApiJson<PreflightArticleRequest>,
) -> Result<Json<ArticlePreflightResponse>, ApiError> {
    current.require(Permission::ManageContent)?;
    validate_markdown_length(&request.article.markdown_source)?;
    if let Some(article_id) = request.article_id {
        state
            .content
            .find_article(article_id)
            .await?
            .ok_or(ContentError::NotFound)?;
    }
    let article = request.article;
    let slug = article
        .slug
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| article.title.clone());
    let normalized_slug = normalize_slug(&slug).unwrap_or_else(|_| slug.clone());
    let slug_available = if normalize_slug(&slug).is_ok() {
        state
            .content
            .is_slug_available(&normalized_slug, request.article_id)
            .await?
    } else {
        true
    };
    let snapshot = ArticlePreflight {
        title: article.title,
        slug: normalized_slug,
        summary: article.summary,
        markdown_source: article.markdown_source,
        seo_title: article.seo_title,
        seo_description: article.seo_description,
        canonical_url: article.canonical_url,
        category_id: article.category_id,
        tag_ids: article.tag_ids,
        cover_url: article.cover_url,
        slug_available,
    };
    let mut issues = evaluate_article(&snapshot);
    append_internal_link_issues(
        &state,
        request.article_id,
        &snapshot.markdown_source,
        &mut issues,
    )
    .await?;
    Ok(Json(preflight_response(issues)))
}

fn preflight_response(issues: Vec<PreflightIssue>) -> ArticlePreflightResponse {
    let status = if issues
        .iter()
        .any(|issue| issue.severity == PreflightSeverity::Blocker)
    {
        "blocked"
    } else if issues.is_empty() {
        "pass"
    } else {
        "warning"
    };
    ArticlePreflightResponse {
        status: status.to_owned(),
        issues: issues
            .into_iter()
            .map(|issue| PreflightIssueResponse {
                code: issue.code,
                severity: match issue.severity {
                    PreflightSeverity::Blocker => "blocker",
                    PreflightSeverity::Warning => "warning",
                }
                .to_owned(),
                field: issue.field,
                message: issue.message,
            })
            .collect(),
        checked_at: time::OffsetDateTime::now_utc(),
    }
}

/// 内容巡检复用发布预检；Slug 占用由现有存储保证，不在巡检中重复报告。
pub(crate) fn preflight_for_audit(article: &Article) -> ArticlePreflight {
    persisted_preflight(article, true)
}

fn persisted_preflight(article: &Article, slug_available: bool) -> ArticlePreflight {
    ArticlePreflight {
        title: article.title.clone(),
        slug: article.slug.clone(),
        summary: article.summary.clone(),
        markdown_source: article.markdown_source.clone(),
        seo_title: article.seo_title.clone(),
        seo_description: article.seo_description.clone(),
        canonical_url: article.canonical_url.clone(),
        category_id: article.category_id,
        tag_ids: article.tag_ids.clone(),
        cover_url: article.cover_url.clone(),
        slug_available,
    }
}

/// 发布/定时发布统一执行服务端 Blocker 校验，Warning 只随独立预检响应展示。
async fn ensure_publishable(state: &AppState, article: &Article) -> Result<(), ApiError> {
    let slug_available = state
        .content
        .is_slug_available(&article.slug, Some(article.id))
        .await?;
    let issues = evaluate_article(&persisted_preflight(article, slug_available));
    let blockers = issues
        .into_iter()
        .filter(|issue| issue.severity == PreflightSeverity::Blocker)
        .collect::<Vec<_>>();
    if blockers.is_empty() {
        return Ok(());
    }
    Err(ApiError::conflict_with_details(
        "ARTICLE_PREFLIGHT_FAILED",
        "Article has preflight blockers",
        serde_json::json!({ "issues": blockers }),
    ))
}

/// 只检查正文中的相对文章链接；站外链接和绝对本站 URL 不在此规则内。
pub(crate) async fn append_internal_link_issues(
    state: &AppState,
    article_id: Option<i64>,
    markdown: &str,
    issues: &mut Vec<PreflightIssue>,
) -> Result<(), ApiError> {
    let mut slugs = Vec::new();
    let mut rest = markdown;
    while let Some(start) = rest.find("](/articles/") {
        rest = &rest[start + 12..];
        let slug = rest
            .split([')', '?', '#', ' ', '\n'])
            .next()
            .unwrap_or_default()
            .trim_matches('/');
        if !slug.is_empty() && !slugs.iter().any(|value| value == slug) {
            slugs.push(slug.to_owned());
        }
        if slugs.len() >= 20 {
            break;
        }
    }
    for slug in slugs {
        let exists = state
            .content
            .find_article_by_slug(&slug)
            .await?
            .is_some_and(|target| {
                target.status == ArticleStatus::Published || Some(target.id) == article_id
            });
        if !exists {
            issues.push(PreflightIssue {
                code: "INTERNAL_LINK_MISSING".to_owned(),
                severity: PreflightSeverity::Warning,
                field: "content".to_owned(),
                message: format!("站内文章链接指向未发布或不存在的 Slug：{slug}"),
            });
        }
    }
    Ok(())
}

/// 创建文章：服务端渲染 Markdown、归一 slug/关键词、同步标签与媒体引用，写审计。
#[utoipa::path(
    post,
    path = "/api/admin/articles",
    tag = "Admin Articles",
    operation_id = "createArticle",
    summary = "创建文章（草稿）",
    description = "在 HTTP 层完成 Markdown 渲染，Draft 写入 PostgreSQL 并自动同步媒体引用。",
    security(("cookieAuth" = [])),
    request_body(content = CreateArticleRequest, content_type = "application/json"),
    responses(
        (status = 201, description = "Draft 已写入 PostgreSQL", body = ArticleResponse),
        (status = 400, description = "标题为空、内容超长、SEO 关键字非法或访问密码过短", body = crate::openapi::ErrorResponse),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无 content:manage 权限", body = crate::openapi::ErrorResponse),
        (status = 409, description = "Slug 冲突", body = crate::openapi::ErrorResponse),
    )
)]
async fn create_article(
    State(state): State<AppState>,
    current: CurrentUser,
    ApiJson(request): ApiJson<CreateArticleRequest>,
) -> Result<(StatusCode, Json<ArticleResponse>), ApiError> {
    current.require(Permission::ManageContent)?;
    let title = request.title.trim().to_owned();
    if title.is_empty() {
        return Err(ApiError::bad_request(
            "INVALID_ARTICLE_TITLE",
            "Article title is required",
        ));
    }
    validate_markdown_length(&request.markdown_source)?;
    let rendered_html = render_markdown(&state, request.markdown_source.clone()).await?;
    // 新建时字段缺失或显式 null 都视为“无密码”，只有字符串才设置密码。
    let access_password_hash = match request.access_password.flatten() {
        Some(password) => Some(hash_access_password(&state, password).await?),
        None => None,
    };
    let slug = request
        .slug
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| title.clone());
    let seo_title = normalize_optional_text(request.seo_title, 200)?;
    let seo_description = normalize_optional_text(request.seo_description, 500)?;
    let canonical_url = normalize_optional_text(request.canonical_url, 2048)?;
    let article = state
        .content
        .create_article(NewArticle {
            author_id: current.user.id,
            category_id: request.category_id,
            slug,
            title,
            summary: request.summary.trim().to_owned(),
            ai_brief: request.ai_brief,
            cover_url: request.cover_url,
            markdown_source: request.markdown_source,
            rendered_html,
            seo_keywords: normalize_keywords(request.seo_keywords)?,
            seo_title,
            seo_description,
            canonical_url,
            noindex: request.noindex,
            access_password_hash,
            allow_comments: request.allow_comments,
            is_pinned: request.is_pinned,
            tag_ids: request.tag_ids,
        })
        .await?;
    state
        .auth
        .write_audit(AuditEvent {
            actor_user_id: Some(current.user.id),
            action: "article.created".to_owned(),
            target_type: "article".to_owned(),
            target_id: Some(article.id.to_string()),
            metadata: serde_json::json!({ "status": article.status.as_str() }),
        })
        .await?;
    super::media::sync_article_media_usages(
        &state,
        article.id,
        &article.markdown_source,
        article.cover_url.as_deref(),
    )
    .await;

    Ok((StatusCode::CREATED, Json(article.into())))
}

/// 更新文章：乐观锁防并发覆盖；访问密码三态语义（不改动/清除/设置）。
#[utoipa::path(
    put,
    path = "/api/admin/articles/{id}",
    tag = "Admin Articles",
    operation_id = "updateArticle",
    summary = "更新文章",
    description = "乐观锁更新：expected_version 必须等于当前 version。`access_password` 与 `ai_brief` 三层语义：缺省不改动、显式 null 清除、字符串设置。",
    security(("cookieAuth" = [])),
    params(("id" = i64, Path, description = "文章 ID")),
    request_body(content = UpdateArticleRequest, content_type = "application/json"),
    responses(
        (status = 200, description = "返回保存后的 Article 和新版本号", body = ArticleResponse),
        (status = 400, description = "标题为空、内容超长、SEO 关键字非法或访问密码过短", body = crate::openapi::ErrorResponse),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无 content:manage 权限", body = crate::openapi::ErrorResponse),
        (status = 404, description = "文章不存在（ARTICLE_NOT_FOUND）", body = crate::openapi::ErrorResponse),
        (status = 409, description = "版本冲突或 Slug 冲突（ARTICLE_CONFLICT）", body = crate::openapi::ErrorResponse),
    )
)]
async fn update_article(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(article_id): Path<i64>,
    ApiJson(request): ApiJson<UpdateArticleRequest>,
) -> Result<Json<ArticleResponse>, ApiError> {
    current.require(Permission::ManageContent)?;
    let title = request.title.trim().to_owned();
    if title.is_empty() {
        return Err(ApiError::bad_request(
            "INVALID_ARTICLE_TITLE",
            "Article title is required",
        ));
    }
    validate_markdown_length(&request.markdown_source)?;
    let existing = state
        .content
        .find_article(article_id)
        .await?
        .ok_or(aries_core::content::ContentError::NotFound)?;
    let rendered_html = render_markdown(&state, request.markdown_source.clone()).await?;
    // 三层语义：缺省不改动、显式 null 清除、字符串设置新密码（哈希后落库）。
    let access_password_hash = match request.access_password {
        Some(Some(password)) => Some(Some(hash_access_password(&state, password).await?)),
        Some(None) => Some(None),
        None => None,
    };
    let update = aries_core::content::ArticleUpdate {
        category_id: request.category_id,
        slug: request.slug.unwrap_or(existing.slug.clone()),
        title,
        summary: request.summary.trim().to_owned(),
        ai_brief: match request.ai_brief {
            Some(value) => value,
            None => existing.ai_brief.clone(),
        },
        cover_url: request.cover_url,
        markdown_source: request.markdown_source,
        rendered_html,
        seo_keywords: normalize_keywords(request.seo_keywords)?,
        seo_title: match request.seo_title {
            Some(value) => normalize_optional_text(Some(value), 200)?,
            None => existing.seo_title.clone(),
        },
        seo_description: match request.seo_description {
            Some(value) => normalize_optional_text(Some(value), 500)?,
            None => existing.seo_description.clone(),
        },
        canonical_url: match request.canonical_url {
            Some(value) => normalize_optional_text(Some(value), 2048)?,
            None => existing.canonical_url.clone(),
        },
        noindex: request.noindex.unwrap_or(existing.noindex),
        access_password_hash,
        allow_comments: request.allow_comments,
        is_pinned: request.is_pinned,
        tag_ids: request.tag_ids,
        expected_version: request.expected_version,
        operator_id: current.user.id,
    };
    if existing.status == ArticleStatus::Published {
        let candidate = Article {
            category_id: update.category_id,
            slug: update.slug.clone(),
            title: update.title.clone(),
            summary: update.summary.clone(),
            ai_brief: update.ai_brief.clone(),
            cover_url: update.cover_url.clone(),
            markdown_source: update.markdown_source.clone(),
            rendered_html: update.rendered_html.clone(),
            seo_keywords: update.seo_keywords.clone(),
            seo_title: update.seo_title.clone(),
            seo_description: update.seo_description.clone(),
            canonical_url: update.canonical_url.clone(),
            noindex: update.noindex,
            tag_ids: update.tag_ids.clone(),
            password_protected: match &update.access_password_hash {
                Some(Some(_)) => true,
                Some(None) => false,
                None => existing.password_protected,
            },
            allow_comments: update.allow_comments,
            is_pinned: update.is_pinned,
            ..existing.clone()
        };
        ensure_publishable(&state, &candidate).await?;
    }
    let article = state.content.update_article(article_id, update).await?;
    state
        .auth
        .write_audit(AuditEvent {
            actor_user_id: Some(current.user.id),
            action: "article.updated".to_owned(),
            target_type: "article".to_owned(),
            target_id: Some(article.id.to_string()),
            metadata: serde_json::json!({ "version": article.version }),
        })
        .await?;
    super::media::sync_article_media_usages(
        &state,
        article.id,
        &article.markdown_source,
        article.cover_url.as_deref(),
    )
    .await;
    enqueue_article_embed(&state, article.id).await;
    Ok(Json(article.into()))
}

/// 文章变更后入队 Embedding 任务：worker 内做开关与配置检查，
/// 未开启 smart_search 时任务静默完成，不入队反而会让开启后缺少存量数据。
async fn enqueue_article_embed(state: &AppState, article_id: i64) {
    if let Err(error) = state
        .jobs
        .enqueue(aries_core::jobs::NewBackgroundJob::new(
            aries_core::jobs::JobKind::ArticleEmbed,
            serde_json::json!({ "article_id": article_id }),
        ))
        .await
    {
        tracing::warn!(error = %error, article_id, "failed to enqueue article embed job");
    }
}

#[utoipa::path(
    patch,
    path = "/api/admin/articles/{id}/status",
    tag = "Admin Articles",
    operation_id = "changeStatus",
    summary = "流转文章状态",
    description = "通过 `publish` / `recycle` / `recover` 命令做状态机流转；乐观锁校验 expected_version。",
    security(("cookieAuth" = [])),
    params(("id" = i64, Path, description = "文章 ID")),
    request_body(content = ChangeArticleStatusRequest, content_type = "application/json"),
    responses(
        (status = 200, description = "返回状态流转后的 Article 和新版本号", body = ArticleResponse),
        (status = 400, description = "非法状态迁移", body = crate::openapi::ErrorResponse),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无 content:manage 权限", body = crate::openapi::ErrorResponse),
        (status = 404, description = "文章不存在（ARTICLE_NOT_FOUND）", body = crate::openapi::ErrorResponse),
        (status = 409, description = "版本冲突或非法状态迁移（ARTICLE_CONFLICT）", body = crate::openapi::ErrorResponse),
    )
)]
/// 状态流转命令：core 状态机校验转换合法性 + 乐观锁；发布前做完整性校验。
async fn change_status(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(article_id): Path<i64>,
    ApiJson(request): ApiJson<ChangeArticleStatusRequest>,
) -> Result<Json<ArticleResponse>, ApiError> {
    current.require(Permission::ManageContent)?;
    let target = request.command.target();
    if target == ArticleStatus::Published {
        let existing = state
            .content
            .find_article(article_id)
            .await?
            .ok_or(ContentError::NotFound)?;
        if existing.version != request.expected_version {
            return Err(ContentError::Conflict.into());
        }
        ensure_publishable(&state, &existing).await?;
    }
    let article = state
        .content
        .transition_article(
            article_id,
            request.expected_version,
            target,
            current.user.id,
        )
        .await?;
    state
        .auth
        .write_audit(AuditEvent {
            actor_user_id: Some(current.user.id),
            action: request.command.audit_action().to_owned(),
            target_type: "article".to_owned(),
            target_id: Some(article.id.to_string()),
            metadata: serde_json::json!({
                "status": article.status.as_str(),
                "version": article.version,
            }),
        })
        .await?;
    enqueue_article_embed(&state, article.id).await;
    if target == ArticleStatus::Published {
        crate::subscription_service::enqueue_dispatch(&state, article.id).await;
        crate::http::webhooks::enqueue_event(
            &state,
            "article.published",
            serde_json::json!({
                "title": "文章已发布",
                "summary": article.title,
                "slug": article.slug,
                "article_id": article.id,
            }),
        )
        .await;
    }
    Ok(Json(article.into()))
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct ScheduleArticleRequest {
    /// 计划发布时间（RFC 3339 UTC/带时区），必须晚于当前时间至少 30 秒。
    #[serde(with = "time::serde::rfc3339")]
    scheduled_at: time::OffsetDateTime,
    /// 乐观锁版本号。
    expected_version: i64,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct UnscheduleArticleRequest {
    /// 乐观锁版本号。
    expected_version: i64,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct CreatePreviewLinkRequest {
    /// 可选备注标签（最长 80 字）。
    #[serde(default)]
    label: String,
    /// 有效小时数（1–720，默认 168 即 7 天）。
    expires_in_hours: Option<i64>,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct PreviewLinkResponse {
    id: i64,
    article_id: i64,
    label: String,
    #[serde(with = "time::serde::rfc3339")]
    expires_at: time::OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    revoked_at: Option<time::OffsetDateTime>,
    access_count: i64,
    #[serde(with = "time::serde::rfc3339::option")]
    last_accessed_at: Option<time::OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    created_at: time::OffsetDateTime,
}

impl From<aries_core::content::ArticlePreviewLink> for PreviewLinkResponse {
    fn from(link: aries_core::content::ArticlePreviewLink) -> Self {
        Self {
            id: link.id,
            article_id: link.article_id,
            label: link.label,
            expires_at: link.expires_at,
            revoked_at: link.revoked_at,
            access_count: link.access_count,
            last_accessed_at: link.last_accessed_at,
            created_at: link.created_at,
        }
    }
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct CreatedPreviewLinkResponse {
    #[serde(flatten)]
    link: PreviewLinkResponse,
    /// 明文分享 Token（仅创建时返回一次，数据库只存 SHA-256 哈希）。
    token: String,
    /// 公开端相对预览路径。
    preview_path: String,
}

/// 设定或调整文章定时发布时间；需要 `content:manage` 权限。
#[utoipa::path(
    post,
    path = "/api/admin/articles/{id}/schedule",
    tag = "Admin Articles",
    operation_id = "scheduleArticle",
    summary = "定时发布文章",
    description = "将 `draft` 或 `scheduled` 文章设置为定时发布，到点由后台 Worker 自动晋升为 `published`。`scheduled_at` 必须晚于当前时间至少 30 秒。",
    security(("cookieAuth" = [])),
    params(("id" = i64, Path, description = "文章 ID")),
    request_body(content = ScheduleArticleRequest, content_type = "application/json"),
    responses(
        (status = 200, description = "定时设置成功", body = ArticleResponse),
        (status = 400, description = "时间非法或内容不完整", body = crate::openapi::ErrorResponse),
        (status = 409, description = "版本冲突或状态不允许定时", body = crate::openapi::ErrorResponse),
    )
)]
async fn schedule_article(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(article_id): Path<i64>,
    ApiJson(request): ApiJson<ScheduleArticleRequest>,
) -> Result<Json<ArticleResponse>, ApiError> {
    current.require(Permission::ManageContent)?;
    let min_time = time::OffsetDateTime::now_utc() + time::Duration::seconds(30);
    if request.scheduled_at < min_time {
        return Err(ApiError::bad_request(
            "INVALID_SCHEDULE_TIME",
            "scheduled_at must be at least 30 seconds in the future",
        ));
    }
    let existing = state
        .content
        .find_article(article_id)
        .await?
        .ok_or(ContentError::NotFound)?;
    if existing.version != request.expected_version {
        return Err(ContentError::Conflict.into());
    }
    ensure_publishable(&state, &existing).await?;
    let article = state
        .content
        .schedule_article(
            article_id,
            request.expected_version,
            request.scheduled_at,
            current.user.id,
        )
        .await?;
    state
        .auth
        .write_audit(AuditEvent {
            actor_user_id: Some(current.user.id),
            action: "article.scheduled".to_owned(),
            target_type: "article".to_owned(),
            target_id: Some(article.id.to_string()),
            metadata: serde_json::json!({
                "scheduled_at": request.scheduled_at.to_string(),
                "version": article.version,
            }),
        })
        .await?;
    Ok(Json(article.into()))
}

/// 取消定时发布并退回草稿；需要 `content:manage` 权限。
#[utoipa::path(
    post,
    path = "/api/admin/articles/{id}/unschedule",
    tag = "Admin Articles",
    operation_id = "unscheduleArticle",
    summary = "取消定时发布",
    description = "将 `scheduled` 文章退回 `draft` 并清除 `scheduled_at`。",
    security(("cookieAuth" = [])),
    params(("id" = i64, Path, description = "文章 ID")),
    request_body(content = UnscheduleArticleRequest, content_type = "application/json"),
    responses(
        (status = 200, description = "已取消定时", body = ArticleResponse),
        (status = 409, description = "版本冲突或状态不是 scheduled", body = crate::openapi::ErrorResponse),
    )
)]
async fn unschedule_article(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(article_id): Path<i64>,
    ApiJson(request): ApiJson<UnscheduleArticleRequest>,
) -> Result<Json<ArticleResponse>, ApiError> {
    current.require(Permission::ManageContent)?;
    let article = state
        .content
        .unschedule_article(article_id, request.expected_version, current.user.id)
        .await?;
    state
        .auth
        .write_audit(AuditEvent {
            actor_user_id: Some(current.user.id),
            action: "article.unscheduled".to_owned(),
            target_type: "article".to_owned(),
            target_id: Some(article.id.to_string()),
            metadata: serde_json::json!({ "version": article.version }),
        })
        .await?;
    Ok(Json(article.into()))
}

/// 列出指定文章的预览分享链接（不含 `token_hash`）。
#[utoipa::path(
    get,
    path = "/api/admin/articles/{id}/preview-links",
    tag = "Admin Articles",
    operation_id = "listArticlePreviewLinks",
    summary = "列出文章临时预览链接",
    security(("cookieAuth" = [])),
    params(("id" = i64, Path, description = "文章 ID")),
    responses(
        (status = 200, description = "预览链接列表", body = [PreviewLinkResponse]),
    )
)]
async fn list_preview_links(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(article_id): Path<i64>,
) -> Result<Json<Vec<PreviewLinkResponse>>, ApiError> {
    current.require(Permission::ManageContent)?;
    let links = state.content.list_preview_links(article_id).await?;
    Ok(Json(links.into_iter().map(Into::into).collect()))
}

/// 为指定文章生成临时只读预览链接（原文 Token 仅返回一次）。
#[utoipa::path(
    post,
    path = "/api/admin/articles/{id}/preview-links",
    tag = "Admin Articles",
    operation_id = "createArticlePreviewLink",
    summary = "创建草稿临时预览链接",
    security(("cookieAuth" = [])),
    params(("id" = i64, Path, description = "文章 ID")),
    request_body(content = CreatePreviewLinkRequest, content_type = "application/json"),
    responses(
        (status = 201, description = "预览链接创建成功（token 仅此次返回）", body = CreatedPreviewLinkResponse),
        (status = 400, description = "标签超长或有效期越界", body = crate::openapi::ErrorResponse),
        (status = 404, description = "文章不存在", body = crate::openapi::ErrorResponse),
    )
)]
async fn create_preview_link(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(article_id): Path<i64>,
    ApiJson(request): ApiJson<CreatePreviewLinkRequest>,
) -> Result<(StatusCode, Json<CreatedPreviewLinkResponse>), ApiError> {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    use sha2::{Digest, Sha256};

    current.require(Permission::ManageContent)?;
    let label = request.label.trim().to_owned();
    if label.chars().count() > 80 {
        return Err(ApiError::bad_request(
            "INVALID_PREVIEW_LABEL",
            "Preview label must be at most 80 characters",
        ));
    }
    let hours = request.expires_in_hours.unwrap_or(168);
    if !(1..=720).contains(&hours) {
        return Err(ApiError::bad_request(
            "INVALID_PREVIEW_TTL",
            "expires_in_hours must be between 1 and 720",
        ));
    }
    let mut raw = [0u8; 32];
    getrandom::fill(&mut raw).map_err(|_| ApiError::internal())?;
    let token = URL_SAFE_NO_PAD.encode(raw);
    let token_hash = Sha256::digest(token.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let expires_at = time::OffsetDateTime::now_utc() + time::Duration::hours(hours);
    let link = state
        .content
        .create_preview_link(article_id, &token_hash, &label, current.user.id, expires_at)
        .await?;
    state
        .auth
        .write_audit(AuditEvent {
            actor_user_id: Some(current.user.id),
            action: "article.preview_link_created".to_owned(),
            target_type: "article".to_owned(),
            target_id: Some(article_id.to_string()),
            metadata: serde_json::json!({ "link_id": link.id, "expires_in_hours": hours }),
        })
        .await?;
    let preview_path = format!("/preview/{token}");
    Ok((
        StatusCode::CREATED,
        Json(CreatedPreviewLinkResponse {
            link: link.into(),
            token,
            preview_path,
        }),
    ))
}

/// 撤销指定文章的临时预览链接。
#[utoipa::path(
    delete,
    path = "/api/admin/articles/{id}/preview-links/{link_id}",
    tag = "Admin Articles",
    operation_id = "revokeArticlePreviewLink",
    summary = "撤销草稿临时预览链接",
    security(("cookieAuth" = [])),
    params(
        ("id" = i64, Path, description = "文章 ID"),
        ("link_id" = i64, Path, description = "预览链接 ID"),
    ),
    responses(
        (status = 204, description = "已撤销"),
        (status = 404, description = "预览链接不存在", body = crate::openapi::ErrorResponse),
    )
)]
async fn revoke_preview_link(
    State(state): State<AppState>,
    current: CurrentUser,
    Path((article_id, link_id)): Path<(i64, i64)>,
) -> Result<StatusCode, ApiError> {
    current.require(Permission::ManageContent)?;
    let revoked = state
        .content
        .revoke_preview_link(article_id, link_id)
        .await?;
    if !revoked {
        return Err(ApiError::not_found(
            "PREVIEW_LINK_NOT_FOUND",
            "Preview link was not found",
        ));
    }
    state
        .auth
        .write_audit(AuditEvent {
            actor_user_id: Some(current.user.id),
            action: "article.preview_link_revoked".to_owned(),
            target_type: "article".to_owned(),
            target_id: Some(article_id.to_string()),
            metadata: serde_json::json!({ "link_id": link_id }),
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/api/admin/articles/preview",
    tag = "Admin Articles",
    operation_id = "previewArticle",
    summary = "预览 Markdown 渲染结果",
    description = "返回经过 `comrak` 渲染和 `ammonia` Sanitization 的 HTML，不落库。",
    security(("cookieAuth" = [])),
    request_body(content = PreviewArticleRequest, content_type = "application/json"),
    responses(
        (status = 200, description = "返回渲染并 Sanitization 后的 HTML", body = PreviewArticleResponse),
        (status = 400, description = "内容超长（ARTICLE_CONTENT_TOO_LONG）", body = crate::openapi::ErrorResponse),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无 content:manage 权限", body = crate::openapi::ErrorResponse),
    )
)]
/// 渲染预览：Markdown 实时渲染为 Sanitized HTML（不落库）。
async fn preview_article(
    State(state): State<AppState>,
    current: CurrentUser,
    ApiJson(request): ApiJson<PreviewArticleRequest>,
) -> Result<Json<PreviewArticleResponse>, ApiError> {
    current.require(Permission::ManageContent)?;
    validate_markdown_length(&request.markdown_source)?;
    let rendered_html = render_markdown(&state, request.markdown_source).await?;
    Ok(Json(PreviewArticleResponse { rendered_html }))
}

#[utoipa::path(
    delete,
    path = "/api/admin/articles/{id}",
    tag = "Admin Articles",
    operation_id = "deleteArticle",
    summary = "物理删除文章",
    description = "物理删除文章及其 Revision 与 Tag 关联；仅 `recycled` 状态允许删除，否则返回 409 `ARTICLE_NOT_RECYCLED`。",
    security(("cookieAuth" = [])),
    params(("id" = i64, Path, description = "文章 ID")),
    responses(
        (status = 204, description = "Article 已物理删除（无响应体）"),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无 content:manage 权限", body = crate::openapi::ErrorResponse),
        (status = 404, description = "文章不存在（ARTICLE_NOT_FOUND）", body = crate::openapi::ErrorResponse),
        (status = 409, description = "文章非 recycled 状态（ARTICLE_NOT_RECYCLED）", body = crate::openapi::ErrorResponse),
    )
)]
/// 物理删除文章：仅 recycled 状态允许，删除不可恢复，写审计。
async fn delete_article(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(article_id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    current.require(Permission::ManageContent)?;
    // 是否允许删除（仅 recycled 状态）由 Repository 在事务内判定。
    state.content.delete_article(article_id).await?;
    state
        .auth
        .write_audit(AuditEvent {
            actor_user_id: Some(current.user.id),
            action: "article.deleted".to_owned(),
            target_type: "article".to_owned(),
            target_id: Some(article_id.to_string()),
            metadata: serde_json::json!({}),
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/api/admin/articles/{id}/revisions",
    tag = "Admin Articles",
    operation_id = "listRevisions",
    summary = "查询文章 Revision 列表",
    description = "按 `revision_no` 倒序返回 Revision 列表（保留上限由 `site_settings.article_revision_limit` 控制，默认 50，`0` 表示不限制）；响应不含密码哈希，只暴露 `password_protected`。",
    security(("cookieAuth" = [])),
    params(("id" = i64, Path, description = "文章 ID")),
    responses(
        (status = 200, description = "返回 Article 的 Revision 列表", body = Vec<RevisionResponse>),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无 content:manage 权限", body = crate::openapi::ErrorResponse),
        (status = 404, description = "文章不存在（ARTICLE_NOT_FOUND）", body = crate::openapi::ErrorResponse),
    )
)]
/// 修订历史列表（按版本号倒序，不含正文之外的多余字段）。
async fn list_revisions(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(article_id): Path<i64>,
) -> Result<Json<Vec<RevisionResponse>>, ApiError> {
    current.require(Permission::ManageContent)?;
    state
        .content
        .find_article(article_id)
        .await?
        .ok_or(ContentError::NotFound)?;
    let revisions = state.content.list_revisions(article_id).await?;
    Ok(Json(revisions.into_iter().map(Into::into).collect()))
}

#[utoipa::path(
    post,
    path = "/api/admin/articles/{id}/revisions/{rev}/restore",
    tag = "Admin Articles",
    operation_id = "restoreRevision",
    summary = "恢复指定 Revision",
    description = "将指定 Revision 的 Markdown 与元数据写回文章（`status`/`published_at` 不回滚）；恢复前会自动为当前版本留档新 Revision。版本冲突返回 409 `ARTICLE_CONFLICT`。",
    security(("cookieAuth" = [])),
    params(
        ("id" = i64, Path, description = "文章 ID"),
        ("rev" = i64, Path, description = "Revision 版本号，从 1 开始"),
    ),
    request_body(content = RestoreRevisionRequest, content_type = "application/json"),
    responses(
        (status = 200, description = "返回恢复后的 Article 和新版本号", body = ArticleResponse),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无 content:manage 权限", body = crate::openapi::ErrorResponse),
        (status = 404, description = "Article 或 Revision 不存在（ARTICLE_NOT_FOUND / REVISION_NOT_FOUND）", body = crate::openapi::ErrorResponse),
        (status = 409, description = "版本冲突（ARTICLE_CONFLICT）", body = crate::openapi::ErrorResponse),
    )
)]
/// 恢复指定修订：回写正文与元数据并重新渲染，不回滚生命周期状态。
async fn restore_revision(
    State(state): State<AppState>,
    current: CurrentUser,
    Path((article_id, revision_no)): Path<(i64, i64)>,
    ApiJson(request): ApiJson<RestoreRevisionRequest>,
) -> Result<Json<ArticleResponse>, ApiError> {
    current.require(Permission::ManageContent)?;
    current.require(Permission::ManageContent)?;
    state
        .content
        .find_article(article_id)
        .await?
        .ok_or(ContentError::NotFound)?;
    let revision = state
        .content
        .find_revision(article_id, revision_no)
        .await?
        .ok_or(ContentError::RevisionNotFound)?;
    // 与 update 流程一致：Markdown 渲染在 HTTP 层完成，Repository 只负责事务化写回。
    let rendered_html = render_markdown(&state, revision.markdown_source.clone()).await?;
    let article = state
        .content
        .restore_revision(
            article_id,
            RevisionRestore {
                revision_no,
                rendered_html,
                expected_version: request.expected_version,
                operator_id: current.user.id,
            },
        )
        .await?;
    state
        .auth
        .write_audit(AuditEvent {
            actor_user_id: Some(current.user.id),
            action: "article.revision_restored".to_owned(),
            target_type: "article".to_owned(),
            target_id: Some(article.id.to_string()),
            metadata: serde_json::json!({
                "revision_no": revision_no,
                "version": article.version,
            }),
        })
        .await?;
    Ok(Json(article.into()))
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct ReorderArticlesRequest {
    /// 期望的新顺序（当前可视列表按展示顺序全量提交）。
    article_ids: Vec<i64>,
}

/// 批量重排文章手动排序值（下锚语义）：这批文章整体落到原 sort_order 槽位区间正前方的
/// 连续新区块，块内顺序即入参顺序；未入参文章（其他页/被过滤）的相对位置不受影响。
/// 典型 payload 是「排序」模式下当前页的完整有序 id 列表；上下箭头等价于提交两两交换后的列表。
#[utoipa::path(
    put,
    path = "/api/admin/articles/reorder",
    tag = "Admin Articles",
    operation_id = "reorderArticles",
    summary = "批量重排文章手动排序值",
    description = "批量重排文章手动排序值（`sort_order`，下锚语义）：这批文章整体落到原 `sort_order` 槽位区间正前方的连续新区块，块内顺序即入参顺序；未入参文章的相对位置不受影响。典型 payload 是「排序」模式下当前页的完整有序 id 列表（1–500 个，不得重复）；幂等，重复提交同一列表结果一致。",
    security(("cookieAuth" = [])),
    request_body(content = ReorderArticlesRequest, content_type = "application/json"),
    responses(
        (status = 204, description = "排序已更新（无响应体）"),
        (status = 400, description = "入参为空、含重复 id 或超过 500 个（INVALID_REORDER_INPUT）", body = crate::openapi::ErrorResponse),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无 content:manage 权限", body = crate::openapi::ErrorResponse),
        (status = 404, description = "文章不存在（ARTICLE_NOT_FOUND）", body = crate::openapi::ErrorResponse),
    )
)]
/// 原子批量重排：事务内按入参顺序重写 sort_order，写审计。
async fn reorder_articles(
    State(state): State<AppState>,
    current: CurrentUser,
    ApiJson(request): ApiJson<ReorderArticlesRequest>,
) -> Result<StatusCode, ApiError> {
    current.require(Permission::ManageContent)?;
    let ids = request.article_ids;
    if ids.is_empty() || ids.len() > 500 {
        return Err(ApiError::bad_request(
            "INVALID_REORDER_INPUT",
            "Reorder list must contain 1 to 500 article ids",
        ));
    }
    // 整单校验前置：空、超上限或含重复 id 直接整体拒绝，避免部分写入。
    let mut unique = ids.clone();
    unique.sort_unstable();
    unique.dedup();
    if unique.len() != ids.len() {
        return Err(ApiError::bad_request(
            "INVALID_REORDER_INPUT",
            "Reorder list contains duplicate article ids",
        ));
    }
    state.content.reorder_articles(ids.clone()).await?;
    state
        .auth
        .write_audit(AuditEvent {
            actor_user_id: Some(current.user.id),
            action: "article.reordered".to_owned(),
            target_type: "article".to_owned(),
            target_id: None,
            metadata: serde_json::json!({
                "count": ids.len(),
                "article_ids": ids,
            }),
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
enum MoveDirectionPayload {
    Up,
    Down,
    Top,
    Bottom,
}

impl MoveDirectionPayload {
    const fn to_domain(&self) -> MoveDirection {
        match self {
            Self::Up => MoveDirection::Up,
            Self::Down => MoveDirection::Down,
            Self::Top => MoveDirection::Top,
            Self::Bottom => MoveDirection::Bottom,
        }
    }

    const fn as_str(&self) -> &'static str {
        match self {
            Self::Up => "up",
            Self::Down => "down",
            Self::Top => "top",
            Self::Bottom => "bottom",
        }
    }
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct MoveArticleRequest {
    /// 移动方向：`up`/`down` 逐位移动，`top`/`bottom` 移至所在置顶分组的最前/最后。
    direction: MoveDirectionPayload,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct MoveArticleResponse {
    /// 是否实际发生了位置变化；`false` 表示文章已在置顶分组边界，位置未变。
    moved: bool,
}

/// 调整文章排序位置：在同一置顶分组内逐位交换（up/down）或直接移至分组
/// 最前/最后（top/bottom），适合「排序」模式的箭头跨页调整（reorder 只覆盖当前可视页）。
/// 已在分组边界时不做改动，响应体 `moved` 为 `false`，前端据此给出提示。
#[utoipa::path(
    put,
    path = "/api/admin/articles/{id}/move",
    tag = "Admin Articles",
    operation_id = "moveArticle",
    summary = "调整文章排序位置",
    description = "在同一置顶分组（置顶组/非置顶组）内调整排序位置：`up`/`down` 与相邻文章逐位交换，`top`/`bottom` 直接移至分组最前/最后（置顶组内 top 即全站最前，非置顶组 top 紧接置顶组之后）；已在分组边界时不做改动，响应体 `moved` 为 `false`。",
    security(("cookieAuth" = [])),
    params(("id" = i64, Path, description = "文章 ID")),
    request_body(content = MoveArticleRequest, content_type = "application/json"),
    responses(
        (status = 200, description = "返回是否实际发生位置变化（分组边界 no-op 时 `moved` 为 false）", body = MoveArticleResponse),
        (status = 400, description = "请求体缺失或格式非法（direction 仅接受 up / down / top / bottom，INVALID_REQUEST_BODY）", body = crate::openapi::ErrorResponse),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无 content:manage 权限", body = crate::openapi::ErrorResponse),
        (status = 404, description = "文章不存在（ARTICLE_NOT_FOUND）", body = crate::openapi::ErrorResponse),
    )
)]
/// 分组内排序移动（Up/Down/Top/Bottom），写审计。
async fn move_article(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(article_id): Path<i64>,
    ApiJson(request): ApiJson<MoveArticleRequest>,
) -> Result<Json<MoveArticleResponse>, ApiError> {
    current.require(Permission::ManageContent)?;
    let moved = state
        .content
        .move_article(article_id, request.direction.to_domain())
        .await?;
    state
        .auth
        .write_audit(AuditEvent {
            actor_user_id: Some(current.user.id),
            action: "article.moved".to_owned(),
            target_type: "article".to_owned(),
            target_id: Some(article_id.to_string()),
            metadata: serde_json::json!({
                "direction": request.direction.as_str(),
                "moved": moved,
            }),
        })
        .await?;
    Ok(Json(MoveArticleResponse { moved }))
}

/// 非法排序参数静默回退默认值，列表接口不因排序参数报错。
fn parse_sort(sort: Option<&str>, order: Option<&str>) -> (ArticleSort, SortOrder) {
    let sort = match sort {
        Some("created_at") => ArticleSort::CreatedAt,
        Some("published_at") => ArticleSort::PublishedAt,
        Some("title") => ArticleSort::Title,
        Some("sort_order") => ArticleSort::SortOrder,
        _ => ArticleSort::UpdatedAt,
    };
    let order = match order {
        Some("asc") => SortOrder::Asc,
        _ => SortOrder::Desc,
    };
    (sort, order)
}

/// 访问密码 Hash 计算（CPU 密集，blocking 线程池执行）。
async fn hash_access_password(state: &AppState, password: String) -> Result<String, ApiError> {
    let password = password.trim().to_owned();
    // 空或过短密码直接报错，比静默当作“清除”更不容易误操作。
    if password.chars().count() < MIN_ACCESS_PASSWORD_LENGTH {
        return Err(ApiError::bad_request(
            "INVALID_ACCESS_PASSWORD",
            "Access password must contain at least 6 characters",
        ));
    }
    hash_password(state, password).await
}

/// Markdown 渲染走 blocking 线程池（comrak CPU 密集，避免阻塞 async runtime）。
pub(super) async fn render_markdown(state: &AppState, source: String) -> Result<String, ApiError> {
    let renderer = state.markdown.clone();
    tokio::task::spawn_blocking(move || renderer.render(&source))
        .await
        .map_err(|_| ApiError::internal())?
        .map_err(Into::into)
}

/// Markdown 正文长度校验（上限与数据库约束一致）。
fn validate_markdown_length(source: &str) -> Result<(), ApiError> {
    if source.chars().count() > MAX_MARKDOWN_LENGTH {
        return Err(ApiError::bad_request(
            "ARTICLE_CONTENT_TOO_LONG",
            "Article content is too long",
        ));
    }
    Ok(())
}

/// 可选 SEO 文本统一 Trim；空串表示清除，超限在写入前拒绝。
fn normalize_optional_text(
    value: Option<String>,
    max_chars: usize,
) -> Result<Option<String>, ApiError> {
    let value = value
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    if value
        .as_ref()
        .is_some_and(|value| value.chars().count() > max_chars)
    {
        return Err(ApiError::bad_request(
            "INVALID_SEO_FIELDS",
            "SEO title, description or canonical URL is too long",
        ));
    }
    Ok(value)
}

/// SEO 关键词归一：Trim、去空、去重、逐条限长与总数上限校验。
fn normalize_keywords(keywords: Vec<String>) -> Result<Vec<String>, ApiError> {
    let mut keywords = keywords
        .into_iter()
        .map(|keyword| keyword.trim().to_owned())
        .filter(|keyword| !keyword.is_empty())
        .collect::<Vec<_>>();
    keywords.sort();
    keywords.dedup();
    if keywords.len() > 20 || keywords.iter().any(|keyword| keyword.chars().count() > 50) {
        return Err(ApiError::bad_request(
            "INVALID_SEO_KEYWORDS",
            "SEO keywords are invalid",
        ));
    }
    Ok(keywords)
}

const fn default_true() -> bool {
    true
}
