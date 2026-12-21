//! Admin 专栏（Series）管理端点：CRUD 与专栏内文章有序编排。
use aries_core::{
    auth::{AuditEvent, Permission},
    content::normalize_slug,
    series::{NewSeries, Series, SeriesArticleItem, SeriesError, SeriesStatus, SeriesUpdate},
};
use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::{get, put},
};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::state::AppState;

use super::{auth::CurrentUser, error::ApiError, extract::ApiJson};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/series", get(list_series).post(create_series))
        .route(
            "/series/{id}",
            get(get_series).put(update_series).delete(delete_series),
        )
        .route("/series/{id}/articles", put(replace_series_articles))
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct SeriesResponse {
    id: i64,
    slug: String,
    title: String,
    description: String,
    cover_url: Option<String>,
    status: String,
    sort_order: i32,
    article_count: i64,
    #[serde(with = "time::serde::rfc3339")]
    created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    updated_at: OffsetDateTime,
}

impl From<Series> for SeriesResponse {
    fn from(s: Series) -> Self {
        Self {
            id: s.id,
            slug: s.slug,
            title: s.title,
            description: s.description,
            cover_url: s.cover_url,
            status: s.status.as_str().to_owned(),
            sort_order: s.sort_order,
            article_count: s.article_count,
            created_at: s.created_at,
            updated_at: s.updated_at,
        }
    }
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct SeriesArticleResponse {
    article_id: i64,
    slug: String,
    title: String,
    status: String,
    position: i32,
    #[serde(with = "time::serde::rfc3339::option")]
    published_at: Option<OffsetDateTime>,
}

impl From<SeriesArticleItem> for SeriesArticleResponse {
    fn from(item: SeriesArticleItem) -> Self {
        Self {
            article_id: item.article_id,
            slug: item.slug,
            title: item.title,
            status: item.status,
            position: item.position,
            published_at: item.published_at,
        }
    }
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct SeriesDetailResponse {
    #[serde(flatten)]
    series: SeriesResponse,
    articles: Vec<SeriesArticleResponse>,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct SeriesPayload {
    title: String,
    slug: Option<String>,
    #[serde(default)]
    description: String,
    cover_url: Option<String>,
    status: Option<String>,
    #[serde(default)]
    sort_order: i32,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct ReplaceSeriesArticlesRequest {
    article_ids: Vec<i64>,
}

fn map_series_error(error: SeriesError) -> ApiError {
    match error {
        SeriesError::InvalidStatus => {
            ApiError::bad_request("INVALID_SERIES_STATUS", "Invalid status")
        }
        SeriesError::InvalidTitle => {
            ApiError::bad_request("INVALID_SERIES_TITLE", "Title must be 1-120 chars")
        }
        SeriesError::InvalidSlug => ApiError::bad_request("INVALID_SERIES_SLUG", "Slug is invalid"),
        SeriesError::NotFound => ApiError::not_found("SERIES_NOT_FOUND", "Series was not found"),
        SeriesError::Conflict => {
            ApiError::conflict("SERIES_SLUG_CONFLICT", "Series slug already exists")
        }
        SeriesError::StoreUnavailable => ApiError::internal(),
    }
}

fn parse_status(raw: Option<&str>) -> Result<SeriesStatus, ApiError> {
    match raw {
        None | Some("published") => Ok(SeriesStatus::Published),
        Some("draft") => Ok(SeriesStatus::Draft),
        Some(_) => Err(ApiError::bad_request(
            "INVALID_SERIES_STATUS",
            "status must be draft or published",
        )),
    }
}

#[utoipa::path(
    get,
    path = "/api/admin/series",
    tag = "Admin Series",
    operation_id = "listAdminSeries",
    summary = "列出全部专栏",
    security(("cookieAuth" = [])),
    responses((status = 200, description = "专栏列表", body = [SeriesResponse]))
)]
async fn list_series(
    State(state): State<AppState>,
    current: CurrentUser,
) -> Result<Json<Vec<SeriesResponse>>, ApiError> {
    current.require(Permission::ManageContent)?;
    let items = state.series.list_all().await.map_err(map_series_error)?;
    Ok(Json(items.into_iter().map(Into::into).collect()))
}

#[utoipa::path(
    get,
    path = "/api/admin/series/{id}",
    tag = "Admin Series",
    operation_id = "getAdminSeries",
    summary = "获取专栏详情及文章顺序",
    security(("cookieAuth" = [])),
    params(("id" = i64, Path, description = "专栏 ID")),
    responses((status = 200, description = "专栏详情", body = SeriesDetailResponse))
)]
async fn get_series(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(id): Path<i64>,
) -> Result<Json<SeriesDetailResponse>, ApiError> {
    current.require(Permission::ManageContent)?;
    let s = state
        .series
        .find(id)
        .await
        .map_err(map_series_error)?
        .ok_or_else(|| ApiError::not_found("SERIES_NOT_FOUND", "Series was not found"))?;
    let articles = state
        .series
        .list_articles(id, false)
        .await
        .map_err(map_series_error)?;
    Ok(Json(SeriesDetailResponse {
        series: s.into(),
        articles: articles.into_iter().map(Into::into).collect(),
    }))
}

#[utoipa::path(
    post,
    path = "/api/admin/series",
    tag = "Admin Series",
    operation_id = "createSeries",
    summary = "新建专栏",
    security(("cookieAuth" = [])),
    request_body(content = SeriesPayload, content_type = "application/json"),
    responses((status = 201, description = "创建成功", body = SeriesResponse))
)]
async fn create_series(
    State(state): State<AppState>,
    current: CurrentUser,
    ApiJson(payload): ApiJson<SeriesPayload>,
) -> Result<(StatusCode, Json<SeriesResponse>), ApiError> {
    current.require(Permission::ManageContent)?;
    let title = payload.title.trim().to_owned();
    if title.is_empty() || title.chars().count() > 120 {
        return Err(map_series_error(SeriesError::InvalidTitle));
    }
    let slug = normalize_slug(payload.slug.as_deref().unwrap_or(&title))
        .map_err(|_| map_series_error(SeriesError::InvalidSlug))?;
    let status = parse_status(payload.status.as_deref())?;
    let created = state
        .series
        .create(NewSeries {
            slug,
            title,
            description: payload.description.trim().to_owned(),
            cover_url: payload
                .cover_url
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty()),
            status,
            sort_order: payload.sort_order,
        })
        .await
        .map_err(map_series_error)?;
    state
        .auth
        .write_audit(AuditEvent {
            actor_user_id: Some(current.user.id),
            action: "series.created".to_owned(),
            target_type: "series".to_owned(),
            target_id: Some(created.id.to_string()),
            metadata: serde_json::json!({ "slug": created.slug }),
        })
        .await?;
    Ok((StatusCode::CREATED, Json(created.into())))
}

#[utoipa::path(
    put,
    path = "/api/admin/series/{id}",
    tag = "Admin Series",
    operation_id = "updateSeries",
    summary = "更新专栏",
    security(("cookieAuth" = [])),
    params(("id" = i64, Path, description = "专栏 ID")),
    request_body(content = SeriesPayload, content_type = "application/json"),
    responses((status = 200, description = "更新成功", body = SeriesResponse))
)]
async fn update_series(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(id): Path<i64>,
    ApiJson(payload): ApiJson<SeriesPayload>,
) -> Result<Json<SeriesResponse>, ApiError> {
    current.require(Permission::ManageContent)?;
    let title = payload.title.trim().to_owned();
    if title.is_empty() || title.chars().count() > 120 {
        return Err(map_series_error(SeriesError::InvalidTitle));
    }
    let slug = normalize_slug(payload.slug.as_deref().unwrap_or(&title))
        .map_err(|_| map_series_error(SeriesError::InvalidSlug))?;
    let status = parse_status(payload.status.as_deref())?;
    let updated = state
        .series
        .update(
            id,
            SeriesUpdate {
                slug,
                title,
                description: payload.description.trim().to_owned(),
                cover_url: payload
                    .cover_url
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty()),
                status,
                sort_order: payload.sort_order,
            },
        )
        .await
        .map_err(map_series_error)?;
    Ok(Json(updated.into()))
}

#[utoipa::path(
    delete,
    path = "/api/admin/series/{id}",
    tag = "Admin Series",
    operation_id = "deleteSeries",
    summary = "软删除专栏",
    security(("cookieAuth" = [])),
    params(("id" = i64, Path, description = "专栏 ID")),
    responses((status = 204, description = "已删除"))
)]
async fn delete_series(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    current.require(Permission::ManageContent)?;
    state.series.delete(id).await.map_err(map_series_error)?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    put,
    path = "/api/admin/series/{id}/articles",
    tag = "Admin Series",
    operation_id = "replaceSeriesArticles",
    summary = "全量更新专栏内文章列表与顺序",
    security(("cookieAuth" = [])),
    params(("id" = i64, Path, description = "专栏 ID")),
    request_body(content = ReplaceSeriesArticlesRequest, content_type = "application/json"),
    responses((status = 204, description = "已更新"))
)]
async fn replace_series_articles(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(id): Path<i64>,
    ApiJson(payload): ApiJson<ReplaceSeriesArticlesRequest>,
) -> Result<StatusCode, ApiError> {
    current.require(Permission::ManageContent)?;
    state
        .series
        .replace_articles(id, &payload.article_ids)
        .await
        .map_err(map_series_error)?;
    Ok(StatusCode::NO_CONTENT)
}
