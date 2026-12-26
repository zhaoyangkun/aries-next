//! 公开首页策划区块：只返回已发布文章的安全列表投影。
use axum::{Router, extract::State, routing::get};
use serde::Serialize;

use super::{
    CACHE_AGGREGATE,
    articles::{PublicArticleListItem, attach_cover_dimensions},
    json_with_cache,
};
use crate::{http::error::ApiError, state::AppState};

/// 注册公开首页路由。
pub fn router() -> Router<AppState> {
    Router::new().route("/homepage", get(get_public_homepage))
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct PublicHomepageSectionResponse {
    id: i64,
    kind: String,
    title: String,
    subtitle: String,
    articles: Vec<PublicArticleListItem>,
}

/// 获取已解析的启用首页区块，匿名可访问。
#[utoipa::path(get, path = "/api/public/homepage", tag = "Public Homepage",
    operation_id = "getPublicHomepage", summary = "获取首页策划区块",
    responses((status = 200, body = [PublicHomepageSectionResponse])))]
async fn get_public_homepage(
    State(state): State<AppState>,
) -> Result<axum::response::Response, ApiError> {
    let sections = state.homepage.list_public().await?;
    let mut response = Vec::with_capacity(sections.len());
    for item in sections {
        let mut articles = item
            .articles
            .iter()
            .map(PublicArticleListItem::from)
            .collect::<Vec<_>>();
        attach_cover_dimensions(&state, &mut articles).await;
        response.push(PublicHomepageSectionResponse {
            id: item.section.id,
            kind: item.section.kind.as_str().to_owned(),
            title: item.section.title,
            subtitle: item.section.subtitle,
            articles,
        });
    }
    Ok(json_with_cache(&response, CACHE_AGGREGATE))
}
