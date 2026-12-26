//! Admin 首页内容策划端点。
use std::str::FromStr;

use aries_core::{
    auth::{AuditEvent, Permission},
    homepage::{HomepageSection, HomepageSectionInput, HomepageSectionKind},
};
use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::{get, put},
};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use super::{auth::CurrentUser, error::ApiError, extract::ApiJson};
use crate::state::AppState;

/// 注册首页策划路由。
pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/homepage-sections",
            get(list_sections).post(create_section),
        )
        .route("/homepage-sections/order", put(reorder_sections))
        .route(
            "/homepage-sections/{id}",
            put(update_section).delete(delete_section),
        )
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct HomepageSectionRequest {
    kind: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    subtitle: String,
    #[serde(default)]
    article_ids: Vec<i64>,
    category_id: Option<i64>,
    #[serde(default = "default_count")]
    item_count: i32,
    #[serde(default = "default_enabled")]
    enabled: bool,
}

const fn default_count() -> i32 {
    6
}
const fn default_enabled() -> bool {
    true
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct HomepageOrderRequest {
    section_ids: Vec<i64>,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct HomepageSectionResponse {
    id: i64,
    kind: String,
    title: String,
    subtitle: String,
    article_ids: Vec<i64>,
    category_id: Option<i64>,
    item_count: i32,
    position: i32,
    enabled: bool,
    #[serde(with = "time::serde::rfc3339")]
    created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    updated_at: OffsetDateTime,
}

impl From<HomepageSection> for HomepageSectionResponse {
    fn from(section: HomepageSection) -> Self {
        Self {
            id: section.id,
            kind: section.kind.as_str().to_owned(),
            title: section.title,
            subtitle: section.subtitle,
            article_ids: section.article_ids,
            category_id: section.category_id,
            item_count: section.item_count,
            position: section.position,
            enabled: section.enabled,
            created_at: section.created_at,
            updated_at: section.updated_at,
        }
    }
}

fn into_input(request: HomepageSectionRequest) -> Result<HomepageSectionInput, ApiError> {
    let input = HomepageSectionInput {
        kind: HomepageSectionKind::from_str(&request.kind).map_err(|_| {
            ApiError::bad_request(
                "INVALID_HOMEPAGE_SECTION",
                "Homepage section kind is invalid",
            )
        })?,
        title: request.title,
        subtitle: request.subtitle,
        article_ids: request.article_ids,
        category_id: request.category_id,
        item_count: request.item_count,
        enabled: request.enabled,
    };
    input.validate().map_err(|_| {
        ApiError::bad_request(
            "INVALID_HOMEPAGE_SECTION",
            "Homepage section fields are invalid",
        )
    })?;
    Ok(input)
}

/// 列出全部首页区块；需要 `content:manage`。
#[utoipa::path(get, path = "/api/admin/homepage-sections", tag = "Admin Homepage",
    operation_id = "listHomepageSections", summary = "列出首页区块", security(("cookieAuth" = [])),
    responses((status = 200, body = [HomepageSectionResponse])))]
async fn list_sections(
    State(state): State<AppState>,
    current: CurrentUser,
) -> Result<Json<Vec<HomepageSectionResponse>>, ApiError> {
    current.require(Permission::ManageContent)?;
    Ok(Json(
        state
            .homepage
            .list()
            .await?
            .into_iter()
            .map(Into::into)
            .collect(),
    ))
}

/// 创建首页区块；需要 `content:manage`。
#[utoipa::path(post, path = "/api/admin/homepage-sections", tag = "Admin Homepage",
    operation_id = "createHomepageSection", summary = "创建首页区块", security(("cookieAuth" = [])),
    request_body(content = HomepageSectionRequest),
    responses((status = 201, body = HomepageSectionResponse), (status = 400, body = crate::openapi::ErrorResponse)))]
async fn create_section(
    State(state): State<AppState>,
    current: CurrentUser,
    ApiJson(request): ApiJson<HomepageSectionRequest>,
) -> Result<(StatusCode, Json<HomepageSectionResponse>), ApiError> {
    current.require(Permission::ManageContent)?;
    let section = state.homepage.create(into_input(request)?).await?;
    write_audit(&state, &current, "homepage_section.created", section.id).await?;
    Ok((StatusCode::CREATED, Json(section.into())))
}

/// 更新首页区块；需要 `content:manage`。
#[utoipa::path(put, path = "/api/admin/homepage-sections/{id}", tag = "Admin Homepage",
    operation_id = "updateHomepageSection", summary = "更新首页区块", security(("cookieAuth" = [])),
    params(("id" = i64, Path)), request_body(content = HomepageSectionRequest),
    responses((status = 200, body = HomepageSectionResponse), (status = 404, body = crate::openapi::ErrorResponse)))]
async fn update_section(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(id): Path<i64>,
    ApiJson(request): ApiJson<HomepageSectionRequest>,
) -> Result<Json<HomepageSectionResponse>, ApiError> {
    current.require(Permission::ManageContent)?;
    let section = state.homepage.update(id, into_input(request)?).await?;
    write_audit(&state, &current, "homepage_section.updated", id).await?;
    Ok(Json(section.into()))
}

/// 删除首页区块；需要 `content:manage`。
#[utoipa::path(delete, path = "/api/admin/homepage-sections/{id}", tag = "Admin Homepage",
    operation_id = "deleteHomepageSection", summary = "删除首页区块", security(("cookieAuth" = [])),
    params(("id" = i64, Path)), responses((status = 204)))]
async fn delete_section(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    current.require(Permission::ManageContent)?;
    state.homepage.delete(id).await?;
    write_audit(&state, &current, "homepage_section.deleted", id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// 原子重排全部首页区块；需要 `content:manage`。
#[utoipa::path(put, path = "/api/admin/homepage-sections/order", tag = "Admin Homepage",
    operation_id = "reorderHomepageSections", summary = "重排首页区块", security(("cookieAuth" = [])),
    request_body(content = HomepageOrderRequest), responses((status = 204), (status = 400, body = crate::openapi::ErrorResponse)))]
async fn reorder_sections(
    State(state): State<AppState>,
    current: CurrentUser,
    ApiJson(request): ApiJson<HomepageOrderRequest>,
) -> Result<StatusCode, ApiError> {
    current.require(Permission::ManageContent)?;
    state.homepage.reorder(request.section_ids).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn write_audit(
    state: &AppState,
    current: &CurrentUser,
    action: &str,
    id: i64,
) -> Result<(), ApiError> {
    state
        .auth
        .write_audit(AuditEvent {
            actor_user_id: Some(current.user.id),
            action: action.to_owned(),
            target_type: "homepage_section".to_owned(),
            target_id: Some(id.to_string()),
            metadata: serde_json::json!({}),
        })
        .await?;
    Ok(())
}
