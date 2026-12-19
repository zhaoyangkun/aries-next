//! Admin 分类与标签（Taxonomy）管理：article 分类固定 kind，标签全局共享。
//! slug 缺省时以 name 归一化生成；唯一冲突与引用检查映射为统一错误码。

use aries_core::{
    auth::{AuditEvent, Permission},
    content::{
        Category, CategoryKind, CategoryUpdate, ContentError, NewCategory, NewTag, Tag, TagUpdate,
        TaxonomyListQuery,
    },
};
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    routing::get,
};
use serde::{Deserialize, Serialize};

use crate::state::AppState;

use super::{auth::CurrentUser, error::ApiError, extract::ApiJson};

/// 注册分类与标签管理路由（挂载在 `/api/admin` 下）。
/// 本模块的分类端点固定 `kind = article`；link / gallery 分类由各自模块管理。
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/categories", get(list_categories).post(create_category))
        .route(
            "/categories/{id}",
            axum::routing::put(update_category).delete(delete_category),
        )
        .route("/tags", get(list_tags).post(create_tag))
        .route(
            "/tags/{id}",
            axum::routing::put(update_tag).delete(delete_tag),
        )
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[schema(
    title = "CreateTaxonomyRequest",
    description = "创建/更新分类或标签的请求体。"
)]
struct CreateTaxonomyRequest {
    /// 显示名称；`slug` 缺省时以 name 归一化生成。
    name: String,
    /// 自定义 Slug；缺省时取 name。
    slug: Option<String>,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
#[schema(
    title = "CategoryResponse",
    description = "管理端分类 DTO；`/api/admin/categories` 固定 `kind = article`，link / gallery 分类由各自模块管理。"
)]
pub(crate) struct CategoryResponse {
    id: i64,
    parent_id: Option<i64>,
    /// 分类类型（本模块固定为 `article`）。
    kind: String,
    name: String,
    slug: String,
    description: String,
}

impl From<Category> for CategoryResponse {
    /// 领域分类 → 响应 DTO。
    fn from(category: Category) -> Self {
        Self {
            id: category.id,
            parent_id: category.parent_id,
            kind: category.kind.as_str().to_owned(),
            name: category.name,
            slug: category.slug,
            description: category.description,
        }
    }
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
#[schema(title = "TagResponse", description = "管理端标签 DTO。")]
struct TagResponse {
    id: i64,
    name: String,
    slug: String,
}

impl From<Tag> for TagResponse {
    /// 领域标签 → 响应 DTO。
    fn from(tag: Tag) -> Self {
        Self {
            id: tag.id,
            name: tag.name,
            slug: tag.slug,
        }
    }
}

/// 管理端分类与标签分页查询参数（与其它管理端列表端点对齐）。
#[derive(Debug, Default, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub(crate) struct TaxonomyListParams {
    /// 页码，从 1 开始，默认 1。
    #[serde(default = "super::default_page")]
    page: u32,
    /// 每页条数，1–100，默认 20。
    #[serde(default = "super::default_page_size")]
    page_size: u32,
    /// 关键词（模糊匹配 name 或 slug）。
    keyword: Option<String>,
}

impl From<TaxonomyListParams> for TaxonomyListQuery {
    /// HTTP 查询参数 → 领域查询对象（边界归一化）。
    fn from(params: TaxonomyListParams) -> Self {
        Self {
            page: params.page.max(1),
            page_size: params.page_size.clamp(1, 100),
            keyword: params.keyword,
        }
    }
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
#[schema(title = "CategoryPageResponse", description = "管理端分类分页结果。")]
pub(crate) struct CategoryPageResponse {
    pub(crate) items: Vec<CategoryResponse>,
    pub(crate) total: i64,
    pub(crate) page: u32,
    pub(crate) page_size: u32,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
#[schema(title = "TagPageResponse", description = "管理端标签分页结果。")]
struct TagPageResponse {
    items: Vec<TagResponse>,
    total: i64,
    page: u32,
    page_size: u32,
}

/// 文章分类分页列表；需要 `content:manage` 权限。
#[utoipa::path(
    get,
    path = "/api/admin/categories",
    tag = "Admin Taxonomy",
    operation_id = "listCategories",
    summary = "分页查询文章分类列表",
    description = "管理端分类接口固定 article kind（link / gallery 分类由各自模块管理），支持 keyword 模糊匹配 name / slug。",
    security(("cookieAuth" = [])),
    params(TaxonomyListParams),
    responses(
        (status = 200, description = "分类分页列表", body = CategoryPageResponse),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无 content:manage 权限", body = crate::openapi::ErrorResponse),
    )
)]
async fn list_categories(
    State(state): State<AppState>,
    current: CurrentUser,
    Query(params): Query<TaxonomyListParams>,
) -> Result<Json<CategoryPageResponse>, ApiError> {
    current.require(Permission::ManageContent)?;
    // 管理端分类接口固定 article kind，保持现有行为（link/gallery 分类由各自模块管理）。
    let page = state
        .content
        .list_categories_page(CategoryKind::Article, params.into())
        .await?;
    Ok(Json(CategoryPageResponse {
        items: page.items.into_iter().map(Into::into).collect(),
        total: page.total,
        page: page.page,
        page_size: page.page_size,
    }))
}

/// 新建文章分类；slug 缺省时以 name 归一化，冲突返回 409。
#[utoipa::path(
    post,
    path = "/api/admin/categories",
    tag = "Admin Taxonomy",
    operation_id = "createCategory",
    summary = "新建文章分类",
    description = "创建 article kind 分类；slug 缺省时以 name 归一化生成，唯一冲突返回 409 `TAXONOMY_CONFLICT`。",
    security(("cookieAuth" = [])),
    request_body(content = CreateTaxonomyRequest, description = "分类名称与可选 Slug"),
    responses(
        (status = 201, description = "返回新建的分类", body = CategoryResponse),
        (status = 400, description = "参数校验失败", body = crate::openapi::ErrorResponse),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无 content:manage 权限", body = crate::openapi::ErrorResponse),
        (status = 409, description = "name 或 slug 已存在（`TAXONOMY_CONFLICT`）", body = crate::openapi::ErrorResponse),
    )
)]
async fn create_category(
    State(state): State<AppState>,
    current: CurrentUser,
    ApiJson(request): ApiJson<CreateTaxonomyRequest>,
) -> Result<(StatusCode, Json<CategoryResponse>), ApiError> {
    current.require(Permission::ManageContent)?;
    let slug = request.slug.unwrap_or_else(|| request.name.clone());
    let category = state
        .content
        .create_category(NewCategory {
            parent_id: None,
            kind: CategoryKind::Article,
            name: request.name,
            slug,
            description: String::new(),
        })
        .await
        .map_err(map_taxonomy_error)?;
    write_taxonomy_audit(
        &state,
        &current,
        "category.created",
        "category",
        category.id,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(category.into())))
}

/// 标签分页列表；需要 `content:manage` 权限。
#[utoipa::path(
    get,
    path = "/api/admin/tags",
    tag = "Admin Taxonomy",
    operation_id = "listTags",
    summary = "分页查询标签列表",
    description = "支持 keyword 模糊匹配 name / slug。",
    security(("cookieAuth" = [])),
    params(TaxonomyListParams),
    responses(
        (status = 200, description = "标签分页列表", body = TagPageResponse),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无 content:manage 权限", body = crate::openapi::ErrorResponse),
    )
)]
async fn list_tags(
    State(state): State<AppState>,
    current: CurrentUser,
    Query(params): Query<TaxonomyListParams>,
) -> Result<Json<TagPageResponse>, ApiError> {
    current.require(Permission::ManageContent)?;
    let page = state.content.list_tags_page(params.into()).await?;
    Ok(Json(TagPageResponse {
        items: page.items.into_iter().map(Into::into).collect(),
        total: page.total,
        page: page.page,
        page_size: page.page_size,
    }))
}

/// 新建标签；slug 缺省时以 name 归一化，冲突返回 409。
#[utoipa::path(
    post,
    path = "/api/admin/tags",
    tag = "Admin Taxonomy",
    operation_id = "createTag",
    summary = "新建标签",
    description = "slug 缺省时以 name 归一化生成，唯一冲突返回 409 `TAXONOMY_CONFLICT`。",
    security(("cookieAuth" = [])),
    request_body(content = CreateTaxonomyRequest, description = "标签名称与可选 Slug"),
    responses(
        (status = 201, description = "返回新建的标签", body = TagResponse),
        (status = 400, description = "参数校验失败", body = crate::openapi::ErrorResponse),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无 content:manage 权限", body = crate::openapi::ErrorResponse),
        (status = 409, description = "name 或 slug 已存在（`TAXONOMY_CONFLICT`）", body = crate::openapi::ErrorResponse),
    )
)]
async fn create_tag(
    State(state): State<AppState>,
    current: CurrentUser,
    ApiJson(request): ApiJson<CreateTaxonomyRequest>,
) -> Result<(StatusCode, Json<TagResponse>), ApiError> {
    current.require(Permission::ManageContent)?;
    let slug = request.slug.unwrap_or_else(|| request.name.clone());
    let tag = state
        .content
        .create_tag(NewTag {
            name: request.name,
            slug,
        })
        .await
        .map_err(map_taxonomy_error)?;
    write_taxonomy_audit(&state, &current, "tag.created", "tag", tag.id).await?;
    Ok((StatusCode::CREATED, Json(tag.into())))
}

/// 更新文章分类 name/slug；需要 `content:manage` 权限。
#[utoipa::path(
    put,
    path = "/api/admin/categories/{id}",
    tag = "Admin Taxonomy",
    operation_id = "updateCategory",
    summary = "更新文章分类",
    description = "更新分类的 `name` / `slug`；slug 复用统一 Normalize 规则，唯一冲突返回 409 `TAXONOMY_CONFLICT`。",
    security(("cookieAuth" = [])),
    params(("id" = i64, Path, description = "分类 ID")),
    request_body(content = CreateTaxonomyRequest, description = "分类名称与可选 Slug"),
    responses(
        (status = 200, description = "返回更新后的分类", body = CategoryResponse),
        (status = 400, description = "参数校验失败", body = crate::openapi::ErrorResponse),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无 content:manage 权限", body = crate::openapi::ErrorResponse),
        (status = 404, description = "分类不存在（`TAXONOMY_NOT_FOUND`）", body = crate::openapi::ErrorResponse),
        (status = 409, description = "name 或 slug 已存在（`TAXONOMY_CONFLICT`）", body = crate::openapi::ErrorResponse),
    )
)]
async fn update_category(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(category_id): Path<i64>,
    ApiJson(request): ApiJson<CreateTaxonomyRequest>,
) -> Result<Json<CategoryResponse>, ApiError> {
    current.require(Permission::ManageContent)?;
    let slug = request.slug.unwrap_or_else(|| request.name.clone());
    let category = state
        .content
        .update_category(
            category_id,
            CategoryKind::Article,
            CategoryUpdate {
                name: request.name,
                slug,
            },
        )
        .await
        .map_err(map_taxonomy_error)?;
    write_taxonomy_audit(
        &state,
        &current,
        "category.updated",
        "category",
        category.id,
    )
    .await?;
    Ok(Json(category.into()))
}

/// 删除文章分类；仍被引用时返回 409（携带引用数）。
#[utoipa::path(
    delete,
    path = "/api/admin/categories/{id}",
    tag = "Admin Taxonomy",
    operation_id = "deleteCategory",
    summary = "删除文章分类",
    description = "仍被 Article 引用时返回 409，并在 `error.details` 携带引用信息。",
    security(("cookieAuth" = [])),
    params(("id" = i64, Path, description = "分类 ID")),
    responses(
        (status = 204, description = "分类已删除"),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无 content:manage 权限", body = crate::openapi::ErrorResponse),
        (status = 404, description = "分类不存在（`TAXONOMY_NOT_FOUND`）", body = crate::openapi::ErrorResponse),
        (status = 409, description = "分类仍被引用", body = crate::openapi::ErrorResponse),
    )
)]
async fn delete_category(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(category_id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    current.require(Permission::ManageContent)?;
    state
        .content
        .delete_category(category_id, CategoryKind::Article)
        .await
        .map_err(map_taxonomy_error)?;
    write_taxonomy_audit(
        &state,
        &current,
        "category.deleted",
        "category",
        category_id,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// 更新标签 name/slug；需要 `content:manage` 权限。
#[utoipa::path(
    put,
    path = "/api/admin/tags/{id}",
    tag = "Admin Taxonomy",
    operation_id = "updateTag",
    summary = "更新标签",
    description = "更新标签的 `name` / `slug`；唯一冲突返回 409 `TAXONOMY_CONFLICT`。",
    security(("cookieAuth" = [])),
    params(("id" = i64, Path, description = "标签 ID")),
    request_body(content = CreateTaxonomyRequest, description = "标签名称与可选 Slug"),
    responses(
        (status = 200, description = "返回更新后的标签", body = TagResponse),
        (status = 400, description = "参数校验失败", body = crate::openapi::ErrorResponse),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无 content:manage 权限", body = crate::openapi::ErrorResponse),
        (status = 404, description = "标签不存在（`TAXONOMY_NOT_FOUND`）", body = crate::openapi::ErrorResponse),
        (status = 409, description = "name 或 slug 已存在（`TAXONOMY_CONFLICT`）", body = crate::openapi::ErrorResponse),
    )
)]
async fn update_tag(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(tag_id): Path<i64>,
    ApiJson(request): ApiJson<CreateTaxonomyRequest>,
) -> Result<Json<TagResponse>, ApiError> {
    current.require(Permission::ManageContent)?;
    let slug = request.slug.unwrap_or_else(|| request.name.clone());
    let tag = state
        .content
        .update_tag(
            tag_id,
            TagUpdate {
                name: request.name,
                slug,
            },
        )
        .await
        .map_err(map_taxonomy_error)?;
    write_taxonomy_audit(&state, &current, "tag.updated", "tag", tag.id).await?;
    Ok(Json(tag.into()))
}

/// 删除标签；仍被引用时返回 409（携带引用数）。
#[utoipa::path(
    delete,
    path = "/api/admin/tags/{id}",
    tag = "Admin Taxonomy",
    operation_id = "deleteTag",
    summary = "删除标签",
    description = "仍被 Article 引用时返回 409，并在 `error.details` 携带引用信息。",
    security(("cookieAuth" = [])),
    params(("id" = i64, Path, description = "标签 ID")),
    responses(
        (status = 204, description = "标签已删除"),
        (status = 401, description = "未认证", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无 content:manage 权限", body = crate::openapi::ErrorResponse),
        (status = 404, description = "标签不存在（`TAXONOMY_NOT_FOUND`）", body = crate::openapi::ErrorResponse),
        (status = 409, description = "标签仍被引用", body = crate::openapi::ErrorResponse),
    )
)]
async fn delete_tag(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(tag_id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    current.require(Permission::ManageContent)?;
    state
        .content
        .delete_tag(tag_id)
        .await
        .map_err(map_taxonomy_error)?;
    write_taxonomy_audit(&state, &current, "tag.deleted", "tag", tag_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Taxonomy 变更的统一审计写入；审计失败会中断请求（不留未记录的管理行为）。
async fn write_taxonomy_audit(
    state: &AppState,
    current: &CurrentUser,
    action: &str,
    target_type: &str,
    target_id: i64,
) -> Result<(), ApiError> {
    state
        .auth
        .write_audit(AuditEvent {
            actor_user_id: Some(current.user.id),
            action: action.to_owned(),
            target_type: target_type.to_owned(),
            target_id: Some(target_id.to_string()),
            metadata: serde_json::json!({}),
        })
        .await?;
    Ok(())
}

/// Taxonomy 领域错误到 API 错误的映射：冲突/不存在换成模块级错误码，其余透传统一转换。
pub(super) fn map_taxonomy_error(error: ContentError) -> ApiError {
    match error {
        ContentError::Conflict => {
            ApiError::conflict("TAXONOMY_CONFLICT", "Taxonomy name or slug already exists")
        }
        ContentError::NotFound => {
            ApiError::not_found("TAXONOMY_NOT_FOUND", "Taxonomy was not found")
        }
        other => other.into(),
    }
}
