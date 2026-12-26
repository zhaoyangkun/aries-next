//! Admin 全局内容搜索端点。
use aries_core::{admin_search::AdminSearchResult, auth::Permission};
use axum::{
    Json, Router,
    extract::{Query, State},
    routing::get,
};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use super::{auth::CurrentUser, error::ApiError};
use crate::state::AppState;

/// 注册后台全局搜索路由。
pub fn router() -> Router<AppState> {
    Router::new().route("/search", get(search_admin))
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
struct AdminSearchParams {
    /// 搜索关键词，Trim 后 1–100 字符。
    q: String,
    /// 最大结果数，默认 20、最大 50。
    #[serde(default = "default_limit")]
    limit: u32,
}

const fn default_limit() -> u32 {
    20
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct AdminSearchItemResponse {
    resource_type: String,
    id: i64,
    title: String,
    excerpt: String,
    status: String,
    url: String,
    #[serde(with = "time::serde::rfc3339")]
    updated_at: OffsetDateTime,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct AdminSearchResponse {
    items: Vec<AdminSearchItemResponse>,
}

impl From<AdminSearchResult> for AdminSearchItemResponse {
    fn from(result: AdminSearchResult) -> Self {
        let url = match result.resource_type {
            aries_core::admin_search::AdminResourceType::Article => {
                format!("/articles/{}", result.id)
            }
            aries_core::admin_search::AdminResourceType::Page => "/pages".to_owned(),
            aries_core::admin_search::AdminResourceType::Journal => "/journals".to_owned(),
            aries_core::admin_search::AdminResourceType::Gallery => "/galleries".to_owned(),
            aries_core::admin_search::AdminResourceType::Link => "/links".to_owned(),
            aries_core::admin_search::AdminResourceType::Media => "/media".to_owned(),
        };
        Self {
            resource_type: result.resource_type.as_str().to_owned(),
            id: result.id,
            title: result.title,
            excerpt: result.excerpt,
            status: result.status,
            url,
            updated_at: result.updated_at,
        }
    }
}

/// 搜索后台内容；需要 `content:manage`，只返回管理路由与安全摘要。
#[utoipa::path(
    get,
    path = "/api/admin/search",
    tag = "Admin Search",
    operation_id = "searchAdminContent",
    summary = "全局搜索后台内容",
    security(("cookieAuth" = [])),
    params(AdminSearchParams),
    responses(
        (status = 200, description = "搜索结果", body = AdminSearchResponse),
        (status = 400, description = "关键词为空或超长", body = crate::openapi::ErrorResponse),
        (status = 403, description = "无 content:manage 权限", body = crate::openapi::ErrorResponse),
    )
)]
async fn search_admin(
    State(state): State<AppState>,
    current: CurrentUser,
    Query(params): Query<AdminSearchParams>,
) -> Result<Json<AdminSearchResponse>, ApiError> {
    current.require(Permission::ManageContent)?;
    let keyword = params.q.trim();
    if keyword.is_empty() || keyword.chars().count() > 100 {
        return Err(ApiError::bad_request(
            "INVALID_SEARCH_KEYWORD",
            "Search keyword must contain 1 to 100 characters",
        ));
    }
    let items = state
        .admin_search
        .search(keyword, params.limit.clamp(1, 50))
        .await
        .map_err(ApiError::internal_logged)?
        .into_iter()
        .map(Into::into)
        .collect();
    Ok(Json(AdminSearchResponse { items }))
}
