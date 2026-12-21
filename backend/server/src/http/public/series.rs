//! Public 专栏（Series）只读端点。
use axum::{
    Router,
    extract::{Path, State},
    response::Response,
    routing::get,
};
use serde::Serialize;
use time::OffsetDateTime;

use crate::http::error::ApiError;
use crate::state::AppState;

use super::{CACHE_AGGREGATE, json_with_cache};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/series", get(list_public_series))
        .route("/series/{slug}", get(get_public_series))
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct PublicSeriesSummary {
    pub slug: String,
    pub title: String,
    pub description: String,
    pub cover_url: Option<String>,
    pub article_count: i64,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct PublicSeriesArticleItem {
    pub slug: String,
    pub title: String,
    pub summary: String,
    pub position: i32,
    #[serde(with = "time::serde::rfc3339::option")]
    pub published_at: Option<OffsetDateTime>,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct PublicSeriesDetail {
    pub slug: String,
    pub title: String,
    pub description: String,
    pub cover_url: Option<String>,
    pub articles: Vec<PublicSeriesArticleItem>,
}

#[utoipa::path(
    get,
    path = "/api/public/series",
    tag = "Public Series",
    operation_id = "listPublicSeries",
    summary = "获取公开专栏列表",
    responses((status = 200, description = "专栏列表", body = [PublicSeriesSummary]))
)]
async fn list_public_series(State(state): State<AppState>) -> Result<Response, ApiError> {
    let items = state
        .series
        .list_public()
        .await
        .map_err(|_| ApiError::internal())?;
    let body: Vec<PublicSeriesSummary> = items
        .into_iter()
        .map(|s| PublicSeriesSummary {
            slug: s.slug,
            title: s.title,
            description: s.description,
            cover_url: s.cover_url,
            article_count: s.article_count,
        })
        .collect();
    Ok(json_with_cache(&body, CACHE_AGGREGATE))
}

#[utoipa::path(
    get,
    path = "/api/public/series/{slug}",
    tag = "Public Series",
    operation_id = "getPublicSeries",
    summary = "获取公开专栏详情及已发布文章列表",
    params(("slug" = String, Path, description = "专栏 Slug")),
    responses(
        (status = 200, description = "专栏详情", body = PublicSeriesDetail),
        (status = 404, description = "专栏不存在", body = crate::openapi::ErrorResponse),
    )
)]
async fn get_public_series(
    State(state): State<AppState>,
    Path(slug): Path<String>,
) -> Result<Response, ApiError> {
    let s = state
        .series
        .find_public_by_slug(&slug)
        .await
        .map_err(|_| ApiError::internal())?
        .ok_or_else(|| ApiError::not_found("SERIES_NOT_FOUND", "Series was not found"))?;
    let articles = state
        .series
        .list_articles(s.id, true)
        .await
        .map_err(|_| ApiError::internal())?;
    Ok(json_with_cache(
        &PublicSeriesDetail {
            slug: s.slug,
            title: s.title,
            description: s.description,
            cover_url: s.cover_url,
            articles: articles
                .into_iter()
                .map(|a| PublicSeriesArticleItem {
                    slug: a.slug,
                    title: a.title,
                    summary: a.summary,
                    position: a.position,
                    published_at: a.published_at,
                })
                .collect(),
        },
        CACHE_AGGREGATE,
    ))
}
