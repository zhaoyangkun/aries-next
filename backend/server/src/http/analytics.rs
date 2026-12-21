//! Admin 阅读与搜索分析端点（无原始 IP/UA，隐私友好）。
use aries_core::auth::Permission;
use axum::{
    Json, Router,
    extract::{Query, State},
    routing::get,
};
use serde::{Deserialize, Serialize};

use crate::state::AppState;

use super::{auth::CurrentUser, error::ApiError};

pub fn router() -> Router<AppState> {
    Router::new().route("/analytics/overview", get(get_analytics_overview))
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
struct AnalyticsParams {
    /// 统计天数：`7` / `30` / `90`（默认 `30`）。
    days: Option<u32>,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct DailyViewResponse {
    day: String,
    views: i64,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct TopArticleResponse {
    article_id: i64,
    slug: String,
    title: String,
    views: i64,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct ReferrerResponse {
    host: String,
    hits: i64,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct SearchTermResponse {
    query: String,
    count: i64,
    avg_results: f64,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct AnalyticsOverviewResponse {
    days: u32,
    total_views: i64,
    daily_views: Vec<DailyViewResponse>,
    top_articles: Vec<TopArticleResponse>,
    top_referrers: Vec<ReferrerResponse>,
    top_searches: Vec<SearchTermResponse>,
    zero_result_searches: Vec<SearchTermResponse>,
}

#[utoipa::path(
    get,
    path = "/api/admin/analytics/overview",
    tag = "Admin Dashboard",
    operation_id = "getAnalyticsOverview",
    summary = "获取阅读趋势、热门文章、来源域名与搜索热词统计",
    security(("cookieAuth" = [])),
    params(AnalyticsParams),
    responses((status = 200, description = "分析概览", body = AnalyticsOverviewResponse))
)]
async fn get_analytics_overview(
    State(state): State<AppState>,
    current: CurrentUser,
    Query(params): Query<AnalyticsParams>,
) -> Result<Json<AnalyticsOverviewResponse>, ApiError> {
    current.require(Permission::ViewDashboard)?;
    let days = params.days.unwrap_or(30);
    let data = state
        .analytics
        .overview(days)
        .await
        .map_err(|_| ApiError::internal())?;
    Ok(Json(AnalyticsOverviewResponse {
        days: data.days,
        total_views: data.total_views,
        daily_views: data
            .daily_views
            .into_iter()
            .map(|p| DailyViewResponse {
                day: p.day,
                views: p.views,
            })
            .collect(),
        top_articles: data
            .top_articles
            .into_iter()
            .map(|a| TopArticleResponse {
                article_id: a.article_id,
                slug: a.slug,
                title: a.title,
                views: a.views,
            })
            .collect(),
        top_referrers: data
            .top_referrers
            .into_iter()
            .map(|r| ReferrerResponse {
                host: r.host,
                hits: r.hits,
            })
            .collect(),
        top_searches: data
            .top_searches
            .into_iter()
            .map(|s| SearchTermResponse {
                query: s.query,
                count: s.count,
                avg_results: s.avg_results,
            })
            .collect(),
        zero_result_searches: data
            .zero_result_searches
            .into_iter()
            .map(|s| SearchTermResponse {
                query: s.query,
                count: s.count,
                avg_results: s.avg_results,
            })
            .collect(),
    }))
}
