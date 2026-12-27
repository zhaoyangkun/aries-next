//! 公开文章端点：列表、详情（密码解锁）、浏览计数、全文搜索与归档聚合。

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use aries_core::content::{ArchiveMonth, Article, ArticleNeighbors, PublicArticleQuery};
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use axum_extra::extract::cookie::CookieJar;
use cookie::{Cookie, SameSite, time::Duration as CookieDuration};
use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;

use crate::http::article_markdown::build_article_markdown;
use crate::http::error::ApiError;
use crate::http::extract::ApiJson;
use crate::security::secrets_equal;
use crate::state::AppState;

use super::{
    CACHE_AGGREGATE, CACHE_ARTICLE, CACHE_NO_STORE, ClientPeer, client_fingerprint_with_peer,
    json_with_cache, rate_limit_ip, reject_out_of_range_page,
};

/// 访问密码解锁 Cookie 有效期：短于 Session，降低凭据外泄后的暴露窗口。
const ACCESS_COOKIE_TTL: Duration = Duration::from_secs(2 * 60 * 60);
/// 解锁尝试限流：同一客户端对同一文章 5 次/分钟，防在线爆破。
const ACCESS_RATE_LIMIT: usize = 5;
const ACCESS_RATE_WINDOW: Duration = Duration::from_secs(60);
/// 浏览量去重窗口：同一客户端 30 分钟内重复访问只计一次（修正旧版每次 +1 的行为）。
const VIEW_DEDUP_WINDOW: Duration = Duration::from_secs(30 * 60);

type HmacSha256 = Hmac<Sha256>;

/// 注册公开文章端点：列表/详情/解锁/浏览计数/搜索/AI 问答/相关文章/归档（挂载在 `/api/public` 下）。
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/articles", get(list_public_articles))
        .route("/articles/{slug}", get(get_public_article))
        .route("/article-redirects/{slug}", get(get_article_redirect))
        .route(
            "/articles/{slug}/markdown",
            get(get_public_article_markdown),
        )
        .route("/preview/{token}", get(get_preview_article))
        .route("/articles/{slug}/access", post(unlock_article))
        .route("/articles/{slug}/views", post(record_article_view))
        .route(
            "/articles/{slug}/reactions",
            get(get_article_reactions).post(toggle_article_reaction),
        )
        .route("/feed/articles", get(list_public_feed_articles))
        .route("/search", get(search_public_articles))
        .route("/search/suggest", get(search_suggest))
        .route("/search/ask", post(search_ask))
        .route("/articles/{slug}/related", get(related_articles))
        .route("/archives", get(list_public_archives))
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
pub struct PublicArticleListParams {
    #[serde(default = "crate::http::default_page")]
    page: u32,
    /// 缺省时取站点设置的 `page_size_index`。
    page_size: Option<u32>,
    keyword: Option<String>,
    category_id: Option<i64>,
    tag_id: Option<i64>,
    /// 按 Slug 过滤（新版统一 Slug；旧版标签按 name 的行为不继承）。
    category: Option<String>,
    tag: Option<String>,
}

/// Public 列表项剥离 `markdown_source`、`author_id`、`version` 等内部字段。
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct PublicArticleListItem {
    id: i64,
    slug: String,
    title: String,
    summary: String,
    cover_url: Option<String>,
    /// 封面图原始宽度（px；无法获取时为 null）。
    #[serde(skip_serializing_if = "Option::is_none")]
    cover_width: Option<i32>,
    /// 封面图原始高度（px；无法获取时为 null）。
    #[serde(skip_serializing_if = "Option::is_none")]
    cover_height: Option<i32>,
    category_id: Option<i64>,
    tag_ids: Vec<i64>,
    is_pinned: bool,
    password_protected: bool,
    /// 浏览量（列表与详情同一数据源，feed 卡片展示用）。
    visit_count: i64,
    /// 评论数（已发布评论的实时计数）。
    comment_count: i64,
    /// 搜索命中正文的纯文本片段（仅搜索接口在摘要未覆盖命中时返回；其他列表接口不出现该字段）。
    #[serde(skip_serializing_if = "Option::is_none")]
    matched_excerpt: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    published_at: Option<time::OffsetDateTime>,
}

impl From<&Article> for PublicArticleListItem {
    /// 领域文章 → 公开列表项（不含未发布字段与访问密码信息）。
    fn from(article: &Article) -> Self {
        Self {
            id: article.id,
            slug: article.slug.clone(),
            title: article.title.clone(),
            summary: article.summary.clone(),
            cover_url: article.cover_url.clone(),
            cover_width: None,
            cover_height: None,
            category_id: article.category_id,
            tag_ids: article.tag_ids.clone(),
            is_pinned: article.is_pinned,
            password_protected: article.password_protected,
            visit_count: article.visit_count,
            comment_count: article.comment_count,
            matched_excerpt: None,
            published_at: article.published_at,
        }
    }
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct PublicArticlePageResponse {
    pub items: Vec<PublicArticleListItem>,
    pub total: i64,
    pub page: u32,
    pub page_size: u32,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct TaxonomyRef {
    id: i64,
    name: String,
    slug: String,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct NeighborRef {
    slug: String,
    title: String,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct ArticleSeriesEntryRef {
    slug: String,
    title: String,
    position: i32,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct ArticleSeriesContextRef {
    slug: String,
    title: String,
    total: i64,
    current_index: i64,
    articles: Vec<ArticleSeriesEntryRef>,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct ArticleReactionsResponse {
    counts: std::collections::BTreeMap<String, i64>,
    selected: Vec<String>,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct ToggleReactionRequest {
    reaction: String,
}

/// 公开作者投影：仅含展示名与头像，供文章详情页 JSON-LD `Person` 与版权卡使用。
#[derive(Debug, Serialize, utoipa::ToSchema)]
struct PublicAuthorRef {
    display_name: String,
    avatar_url: Option<String>,
}

/// 订阅源文章条目：供 RSS / Atom / JSON Feed 使用。
/// `rendered_html` 仅当站点开启 `rss_full_text` 且文章未设访问密码时填充。
#[derive(Debug, Serialize, utoipa::ToSchema)]
struct PublicFeedArticle {
    slug: String,
    title: String,
    summary: String,
    cover_url: Option<String>,
    category_name: Option<String>,
    category_slug: Option<String>,
    tags: Vec<String>,
    author_name: Option<String>,
    password_protected: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    rendered_html: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    published_at: Option<time::OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    updated_at: time::OffsetDateTime,
}

/// 公开详情：受密码保护且未解锁时 `rendered_html` 为 `null`；
/// `markdown_source` 绝不出现在公开响应中。
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct PublicArticleDetail {
    id: i64,
    slug: String,
    title: String,
    /// 摘要由作者显式撰写，视为公开元数据；正文 HTML 才需要解锁。
    summary: String,
    /// AI 导读（TL;DR）：发布时在管理端生成并随文保存；未生成时不出现该字段。
    #[serde(skip_serializing_if = "Option::is_none")]
    ai_brief: Option<String>,
    cover_url: Option<String>,
    /// 封面图原始宽度（px；无法获取时为 null）。
    #[serde(skip_serializing_if = "Option::is_none")]
    cover_width: Option<i32>,
    /// 封面图原始高度（px；无法获取时为 null）。
    #[serde(skip_serializing_if = "Option::is_none")]
    cover_height: Option<i32>,
    /// 公开作者信息（仅展示名与头像，绝不含邮箱/用户名）。
    #[serde(skip_serializing_if = "Option::is_none")]
    author: Option<PublicAuthorRef>,
    category: Option<TaxonomyRef>,
    tags: Vec<TaxonomyRef>,
    is_pinned: bool,
    password_protected: bool,
    allow_comments: bool,
    seo_keywords: Vec<String>,
    seo_title: Option<String>,
    seo_description: Option<String>,
    canonical_url: Option<String>,
    noindex: bool,
    rendered_html: Option<String>,
    visit_count: i64,
    comment_count: i64,
    previous: Option<NeighborRef>,
    next: Option<NeighborRef>,
    /// 所属专栏上下文列表（无专栏时为空数组）。
    series: Vec<ArticleSeriesContextRef>,
    #[serde(with = "time::serde::rfc3339::option")]
    published_at: Option<time::OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    created_at: time::OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    updated_at: time::OffsetDateTime,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct UnlockRequest {
    /// 访问密码。
    password: String,
    /// 可选人机验证 token（启用 `article_unlock` 作用域时必填）。
    #[serde(default)]
    captcha_token: Option<String>,
}

/// 解锁成功响应：`Set-Cookie` 同时携带访问凭据。
#[derive(Debug, Serialize, utoipa::ToSchema)]
struct UnlockResponse {
    /// 恒为 `true`。
    unlocked: bool,
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
struct SearchParams {
    /// 搜索关键词，1–100 字符。
    q: Option<String>,
    #[serde(default = "crate::http::default_page")]
    page: u32,
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
struct SuggestParams {
    /// 搜索关键词，1–100 字符。
    q: Option<String>,
    /// 返回条数上限（1–20，默认 8）。
    limit: Option<u32>,
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
struct ArchiveParams {
    #[serde(default = "crate::http::default_page")]
    page: u32,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct SearchSuggestionResponse {
    slug: String,
    title: String,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct ArchiveArticleResponse {
    slug: String,
    title: String,
    #[serde(with = "time::serde::rfc3339")]
    published_at: time::OffsetDateTime,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct ArchiveMonthResponse {
    year: i32,
    month: i32,
    count: i64,
    articles: Vec<ArchiveArticleResponse>,
}

impl From<ArchiveMonth> for ArchiveMonthResponse {
    /// 归档月份 → 响应 DTO。
    fn from(month: ArchiveMonth) -> Self {
        Self {
            year: month.year,
            month: month.month,
            count: month.count,
            articles: month
                .articles
                .into_iter()
                .map(|article| ArchiveArticleResponse {
                    slug: article.slug,
                    title: article.title,
                    published_at: article.published_at,
                })
                .collect(),
        }
    }
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct ArchivePageResponse {
    items: Vec<ArchiveMonthResponse>,
    total: i64,
    page: u32,
    page_size: u32,
}

/// 公开文章分页列表：固定置顶排序，支持分类/标签/关键词过滤；分页大小缺省取站点设置。
#[utoipa::path(
    get,
    path = "/api/public/articles",
    tag = "Public Articles",
    operation_id = "listPublicArticles",
    summary = "已发布文章分页列表",
    description = "匿名可访问；只返回 `published` 状态文章。固定排序 `is_pinned DESC, sort_order ASC, published_at DESC, id DESC`，不提供排序参数。缺省分页大小取站点设置 `page_size_index`。`page > 1` 且当前页结果为空时返回 404 `PAGE_OUT_OF_RANGE`（page=1 空结果保持 200），阻止爬虫沿 `?page=N` 生成无限重复 URL。",
    params(PublicArticleListParams),
    responses(
        (status = 200, description = "返回已发布文章的分页结果；列表项不含 Markdown 原文与内部字段", body = PublicArticlePageResponse),
        (status = 404, description = "越界分页（`PAGE_OUT_OF_RANGE`）", body = crate::openapi::ErrorResponse),
    )
)]
async fn list_public_articles(
    State(state): State<AppState>,
    Query(params): Query<PublicArticleListParams>,
) -> Result<Response, ApiError> {
    let page_size = match params.page_size {
        Some(value) => value.clamp(1, 100),
        None => {
            let settings = state.site_settings.get().await?;
            u32::try_from(settings.page_size_index.clamp(1, 100)).unwrap_or(10)
        }
    };
    let page = state
        .content
        .list_public_articles(PublicArticleQuery {
            page: params.page,
            page_size,
            keyword: params.keyword,
            category_id: params.category_id,
            tag_id: params.tag_id,
            category_slug: params.category,
            tag_slug: params.tag,
        })
        .await?;
    reject_out_of_range_page(page.page, page.items.len())?;
    let mut items: Vec<PublicArticleListItem> = page.items.iter().map(Into::into).collect();
    attach_cover_dimensions(&state, &mut items).await;
    Ok(json_with_cache(
        &PublicArticlePageResponse {
            items,
            total: page.total,
            page: page.page,
            page_size: page.page_size,
        },
        CACHE_ARTICLE,
    ))
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct ArticleRedirectResponse {
    /// 当前已发布文章 Slug。
    slug: String,
    /// Public Web 的新文章路径。
    target_path: String,
}

/// 解析文章历史 Slug；目标未发布时与不存在一样返回 404。
#[utoipa::path(
    get,
    path = "/api/public/article-redirects/{slug}",
    tag = "Public Articles",
    operation_id = "getPublicArticleRedirect",
    summary = "解析文章历史 Slug",
    params(("slug" = String, Path, description = "历史文章 Slug")),
    responses(
        (status = 200, description = "重定向目标", body = ArticleRedirectResponse),
        (status = 404, description = "历史链接不存在或目标未发布", body = crate::openapi::ErrorResponse),
    )
)]
async fn get_article_redirect(
    State(state): State<AppState>,
    Path(slug): Path<String>,
) -> Result<Response, ApiError> {
    let target = state
        .content
        .find_published_slug_redirect(&slug)
        .await?
        .ok_or_else(|| ApiError::not_found("ARTICLE_NOT_FOUND", "Article was not found"))?;
    Ok(json_with_cache(
        &ArticleRedirectResponse {
            target_path: format!("/articles/{target}"),
            slug: target,
        },
        CACHE_ARTICLE,
    ))
}

/// 公开文章详情：密码保护且未解锁时 `rendered_html` 为 null；Markdown 源与内部字段绝不外泄。
#[utoipa::path(
    get,
    path = "/api/public/articles/{slug}",
    tag = "Public Articles",
    operation_id = "getPublicArticle",
    summary = "已发布文章公开详情",
    description = "匿名可访问；Slug 不区分大小写。草稿、回收站或不存在的 Slug 一律返回 404 `ARTICLE_NOT_FOUND`。受密码保护的文章返回 `password_protected: true` 且 `rendered_html: null`，携带有效解锁 Cookie（见 access 端点）后返回正文。普通文章响应 `Cache-Control: public, max-age=60`，密码文章为 `private, no-store`。",
    params(
        ("slug" = String, Path, description = "文章 Slug（不区分大小写）"),
    ),
    responses(
        (status = 200, description = "返回已发布文章的公开详情；不含 `markdown_source`、`author_id`、`version`", body = PublicArticleDetail),
        (status = 404, description = "文章不存在或未发布（`ARTICLE_NOT_FOUND`）", body = crate::openapi::ErrorResponse),
    )
)]
async fn get_public_article(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    jar: CookieJar,
) -> Result<Response, ApiError> {
    let article = state
        .content
        .find_published_article_by_slug(&slug)
        .await?
        .ok_or_else(|| ApiError::not_found("ARTICLE_NOT_FOUND", "Article was not found"))?;

    // 密码文章只有携带有效解锁 Cookie 时才返回正文；Cookie 是 HMAC 凭据，无需服务端存储。
    let unlocked = if article.password_protected {
        let hash = state.content.article_password_hash(article.id).await?;
        hash.is_some_and(|hash| {
            jar.get(&access_cookie_name(article.id))
                .is_some_and(|cookie| {
                    secrets_equal(
                        cookie.value(),
                        &access_credential(&state.config.bootstrap_secret, article.id, &hash),
                    )
                })
        })
    } else {
        true
    };

    let category = match article.category_id {
        Some(category_id) => state.content.find_category(category_id).await?,
        None => None,
    };
    let tags = state.content.list_tags_of_article(article.id).await?;
    let neighbors = state.content.public_article_neighbors(article.id).await?;
    let series = state
        .series
        .contexts_for_article(article.id)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|ctx| ArticleSeriesContextRef {
            slug: ctx.slug,
            title: ctx.title,
            total: ctx.total,
            current_index: ctx.current_index,
            articles: ctx
                .articles
                .into_iter()
                .map(|a| ArticleSeriesEntryRef {
                    slug: a.slug,
                    title: a.title,
                    position: a.position,
                })
                .collect(),
        })
        .collect();
    let author = match state.content.find_public_author(article.author_id).await {
        Ok(author) => author.map(|author| PublicAuthorRef {
            display_name: author.display_name,
            avatar_url: author.avatar_url,
        }),
        Err(error) => {
            tracing::warn!(error = %error, article_id = article.id, "failed to load article author");
            None
        }
    };
    let (cover_width, cover_height) = match article.cover_url.as_deref() {
        Some(url) if !url.trim().is_empty() => state
            .content
            .find_article_cover_dimensions(&[(article.id, url.to_owned())])
            .await
            .ok()
            .and_then(|dims| dims.get(&article.id).copied())
            .map(|(w, h)| (Some(w), Some(h)))
            .unwrap_or((None, None)),
        _ => (None, None),
    };

    // 密码文章响应可能因 Cookie 不同而不同，必须禁止缓存。
    let cache = if article.password_protected {
        CACHE_NO_STORE_PRIVATE
    } else {
        CACHE_ARTICLE
    };
    let detail = PublicArticleDetail {
        rendered_html: unlocked.then(|| article.rendered_html.clone()),
        cover_width,
        cover_height,
        author,
        category: category.map(|category| TaxonomyRef {
            id: category.id,
            name: category.name,
            slug: category.slug,
        }),
        tags: tags
            .into_iter()
            .map(|tag| TaxonomyRef {
                id: tag.id,
                name: tag.name,
                slug: tag.slug,
            })
            .collect(),
        previous: neighbor_ref(&neighbors, true),
        next: neighbor_ref(&neighbors, false),
        series,
        id: article.id,
        slug: article.slug,
        title: article.title,
        summary: article.summary,
        ai_brief: article.ai_brief,
        cover_url: article.cover_url,
        is_pinned: article.is_pinned,
        password_protected: article.password_protected,
        allow_comments: article.allow_comments,
        seo_keywords: article.seo_keywords,
        seo_title: article.seo_title,
        seo_description: article.seo_description,
        canonical_url: article.canonical_url,
        noindex: article.noindex,
        visit_count: article.visit_count,
        comment_count: article.comment_count,
        published_at: article.published_at,
        created_at: article.created_at,
        updated_at: article.updated_at,
    };
    Ok(json_with_cache(&detail, cache))
}

/// 为公开列表项批量补齐封面图宽高元数据（失败时静默降级为 null，不阻塞列表响应）。
pub(super) async fn attach_cover_dimensions(state: &AppState, items: &mut [PublicArticleListItem]) {
    let candidates: Vec<(i64, String)> = items
        .iter()
        .filter_map(|item| {
            item.cover_url
                .as_deref()
                .filter(|url| !url.trim().is_empty())
                .map(|url| (item.id, url.to_owned()))
        })
        .collect();
    if candidates.is_empty() {
        return;
    }
    match state
        .content
        .find_article_cover_dimensions(&candidates)
        .await
    {
        Ok(dims) => {
            for item in items {
                if let Some(&(width, height)) = dims.get(&item.id) {
                    item.cover_width = Some(width);
                    item.cover_height = Some(height);
                }
            }
        }
        Err(error) => {
            tracing::warn!(error = %error, "failed to load article cover dimensions");
        }
    }
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
struct FeedQueryParams {
    /// 可选分类 Slug 过滤。
    category: Option<String>,
    /// 可选标签 Slug 过滤。
    tag: Option<String>,
    /// 返回条数（1–50，默认 30）。
    limit: Option<u32>,
}

/// 订阅源文章列表：供 RSS / Atom / JSON Feed 与 `llms.txt` 生成使用。
/// 受密码保护的文章绝不输出正文 HTML；`rss_full_text` 关闭时所有条目均不输出 `rendered_html`。
#[utoipa::path(
    get,
    path = "/api/public/feed/articles",
    tag = "Public Articles",
    operation_id = "listPublicFeedArticles",
    summary = "订阅源文章列表",
    description = "返回最新已发布文章（默认 30 篇，上限 50 篇），含分类、标签、作者展示名、封面 URL 及按站点开关决定的正文 HTML。密码保护文章绝不输出正文。",
    params(FeedQueryParams),
    responses(
        (status = 200, description = "订阅源文章列表", body = [PublicFeedArticle]),
    )
)]
async fn list_public_feed_articles(
    State(state): State<AppState>,
    Query(params): Query<FeedQueryParams>,
) -> Result<Response, ApiError> {
    let settings = state.site_settings.get().await?;
    let limit = params.limit.unwrap_or(30).clamp(1, 50);
    let page = state
        .content
        .list_public_articles(PublicArticleQuery {
            page: 1,
            page_size: limit,
            keyword: None,
            category_id: None,
            tag_id: None,
            category_slug: params.category,
            tag_slug: params.tag,
        })
        .await?;
    let categories = state
        .content
        .list_public_categories()
        .await
        .unwrap_or_default();
    let tags = state.content.list_public_tags().await.unwrap_or_default();
    let category_map: std::collections::HashMap<i64, (String, String)> = categories
        .into_iter()
        .map(|cat| (cat.id, (cat.name, cat.slug)))
        .collect();
    let tag_map: std::collections::HashMap<i64, String> =
        tags.into_iter().map(|tag| (tag.id, tag.name)).collect();
    let mut author_cache: std::collections::HashMap<i64, Option<String>> =
        std::collections::HashMap::new();

    let mut feed_items = Vec::with_capacity(page.items.len());
    for article in page.items {
        let author_name = match author_cache.get(&article.author_id) {
            Some(cached) => cached.clone(),
            None => {
                let name = state
                    .content
                    .find_public_author(article.author_id)
                    .await
                    .ok()
                    .flatten()
                    .map(|author| author.display_name);
                author_cache.insert(article.author_id, name.clone());
                name
            }
        };
        let (category_name, category_slug) = article
            .category_id
            .and_then(|id| category_map.get(&id).cloned())
            .map(|(name, slug)| (Some(name), Some(slug)))
            .unwrap_or((None, None));
        let tag_names: Vec<String> = article
            .tag_ids
            .iter()
            .filter_map(|id| tag_map.get(id).cloned())
            .collect();
        let rendered_html = if settings.rss_full_text && !article.password_protected {
            Some(article.rendered_html)
        } else {
            None
        };
        feed_items.push(PublicFeedArticle {
            slug: article.slug,
            title: article.title,
            summary: article.summary,
            cover_url: article.cover_url,
            category_name,
            category_slug,
            tags: tag_names,
            author_name,
            password_protected: article.password_protected,
            rendered_html,
            published_at: article.published_at,
            updated_at: article.updated_at,
        });
    }
    Ok(json_with_cache(&feed_items, CACHE_AGGREGATE))
}

/// 公开文章原始 Markdown（带 YAML Frontmatter）：供 AI 阅读器与 `/articles/{slug}.md` 使用。
/// 密码保护文章拒绝导出（403 `ARTICLE_LOCKED`），草稿与不存在文章返回 404。
#[utoipa::path(
    get,
    path = "/api/public/articles/{slug}/markdown",
    tag = "Public Articles",
    operation_id = "getPublicArticleMarkdown",
    summary = "获取公开文章 Markdown 原文",
    description = "返回已发布且非密码保护文章的 YAML Frontmatter + Markdown 原文（`text/markdown; charset=utf-8`）。密码保护文章返回 403 `ARTICLE_LOCKED`，未发布或不存在返回 404。",
    params(
        ("slug" = String, Path, description = "文章 Slug（不区分大小写）"),
    ),
    responses(
        (status = 200, description = "Markdown 原文", content_type = "text/markdown; charset=utf-8", body = String),
        (status = 403, description = "密码保护文章拒绝公开导出（ARTICLE_LOCKED）", body = crate::openapi::ErrorResponse),
        (status = 404, description = "文章不存在或未发布（ARTICLE_NOT_FOUND）", body = crate::openapi::ErrorResponse),
    )
)]
async fn get_public_article_markdown(
    State(state): State<AppState>,
    Path(slug): Path<String>,
) -> Result<Response, ApiError> {
    let article = state
        .content
        .find_published_article_by_slug(&slug)
        .await?
        .ok_or_else(|| ApiError::not_found("ARTICLE_NOT_FOUND", "Article was not found"))?;
    if article.password_protected {
        return Err(ApiError::forbidden(
            "ARTICLE_LOCKED",
            "Password-protected articles cannot be exported as Markdown",
        ));
    }
    let category = match article.category_id {
        Some(category_id) => state.content.find_category(category_id).await?,
        None => None,
    };
    let tags = state.content.list_tags_of_article(article.id).await?;
    let body = build_article_markdown(&article, category.as_ref(), &tags);
    Ok((
        [
            (header::CONTENT_TYPE, "text/markdown; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE_ARTICLE),
        ],
        body,
    )
        .into_response())
}

/// 草稿临时预览响应（不含 `markdown_source`、`author_id`、访问密码哈希）。
#[derive(Debug, Serialize, utoipa::ToSchema)]
struct PublicPreviewArticleResponse {
    title: String,
    slug: String,
    status: String,
    summary: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    ai_brief: Option<String>,
    cover_url: Option<String>,
    category: Option<TaxonomyRef>,
    tags: Vec<TaxonomyRef>,
    rendered_html: String,
    #[serde(with = "time::serde::rfc3339::option")]
    scheduled_at: Option<time::OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    updated_at: time::OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    expires_at: time::OffsetDateTime,
}

/// 预览链接访问限流：同一客户端每分钟 30 次。
const PREVIEW_RATE_LIMIT: usize = 30;
const PREVIEW_RATE_WINDOW: Duration = Duration::from_secs(60);

/// 匿名通过临时分享 Token 只读预览草稿/定时文章（`no-store` + 限流）。
#[utoipa::path(
    get,
    path = "/api/public/preview/{token}",
    tag = "Public Articles",
    operation_id = "getPublicPreviewArticle",
    summary = "凭临时分享 Token 预览草稿",
    description = "校验 Token 的 SHA-256 哈希，未撤销、未过期且文章未软删除才返回只读预览 DTO；响应始终携带 `Cache-Control: private, no-store`。",
    params(("token" = String, Path, description = "临时预览 Token")),
    responses(
        (status = 200, description = "只读草稿预览内容", body = PublicPreviewArticleResponse),
        (status = 404, description = "链接无效、已过期或已撤销", body = crate::openapi::ErrorResponse),
        (status = 429, description = "请求过于频繁", body = crate::openapi::ErrorResponse),
    )
)]
async fn get_preview_article(
    State(state): State<AppState>,
    Path(token): Path<String>,
    peer: Option<ClientPeer>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    use sha2::{Digest, Sha256};

    let fingerprint = format!("preview|{}", rate_limit_ip(&headers, peer.as_ref()));
    let decision = state
        .rate_limiter
        .check(&fingerprint, PREVIEW_RATE_LIMIT, PREVIEW_RATE_WINDOW);
    if !decision.allowed() {
        return Err(ApiError::rate_limited_retry_after(decision.retry_after()));
    }
    let token = token.trim();
    if token.len() < 16 || token.len() > 256 {
        return Err(ApiError::not_found(
            "PREVIEW_LINK_NOT_FOUND",
            "Preview link is invalid or expired",
        ));
    }
    let token_hash = Sha256::digest(token.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let Some((article, link)) = state
        .content
        .consume_preview_link(&token_hash, time::OffsetDateTime::now_utc())
        .await?
    else {
        return Err(ApiError::not_found(
            "PREVIEW_LINK_NOT_FOUND",
            "Preview link is invalid or expired",
        ));
    };
    let category = match article.category_id {
        Some(category_id) => state.content.find_category(category_id).await?,
        None => None,
    };
    let tags = state.content.list_tags_of_article(article.id).await?;
    let mut response = json_with_cache(
        &PublicPreviewArticleResponse {
            title: article.title,
            slug: article.slug,
            status: article.status.as_str().to_owned(),
            summary: article.summary,
            ai_brief: article.ai_brief,
            cover_url: article.cover_url,
            category: category.map(|cat| TaxonomyRef {
                id: cat.id,
                name: cat.name,
                slug: cat.slug,
            }),
            tags: tags
                .into_iter()
                .map(|tag| TaxonomyRef {
                    id: tag.id,
                    name: tag.name,
                    slug: tag.slug,
                })
                .collect(),
            rendered_html: article.rendered_html,
            scheduled_at: article.scheduled_at,
            updated_at: article.updated_at,
            expires_at: link.expires_at,
        },
        CACHE_NO_STORE_PRIVATE,
    );
    let headers = response.headers_mut();
    headers.insert(
        header::HeaderName::from_static("x-robots-tag"),
        axum::http::HeaderValue::from_static("noindex, nofollow"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        axum::http::HeaderValue::from_static("no-referrer"),
    );
    Ok(response)
}

/// 查询文章 Reactions 计数与当前访客已激活项。
#[utoipa::path(
    get,
    path = "/api/public/articles/{slug}/reactions",
    tag = "Public Articles",
    operation_id = "getPublicArticleReactions",
    summary = "获取文章表情回应计数",
    params(("slug" = String, Path, description = "文章 Slug")),
    responses((status = 200, description = "回应计数", body = ArticleReactionsResponse))
)]
async fn get_article_reactions(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    peer: Option<ClientPeer>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    use sha2::{Digest, Sha256};

    let article = state
        .content
        .find_published_article_by_slug(&slug)
        .await?
        .ok_or_else(|| ApiError::not_found("ARTICLE_NOT_FOUND", "Article was not found"))?;
    let fp = Sha256::digest(client_fingerprint_with_peer(&headers, peer.as_ref()).as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let snapshot = state.content.get_article_reactions(article.id, &fp).await?;
    Ok(json_with_cache(
        &ArticleReactionsResponse {
            counts: snapshot.counts,
            selected: snapshot.selected,
        },
        CACHE_NO_STORE,
    ))
}

/// 切换文章 Reaction 状态（指纹去重 + 限流 30/min）。
#[utoipa::path(
    post,
    path = "/api/public/articles/{slug}/reactions",
    tag = "Public Articles",
    operation_id = "togglePublicArticleReaction",
    summary = "切换文章表情回应",
    params(("slug" = String, Path, description = "文章 Slug")),
    request_body(content = ToggleReactionRequest, content_type = "application/json"),
    responses((status = 200, description = "更新后的回应计数", body = ArticleReactionsResponse))
)]
async fn toggle_article_reaction(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    peer: Option<ClientPeer>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<ToggleReactionRequest>,
) -> Result<Response, ApiError> {
    use sha2::{Digest, Sha256};

    let rate_key = format!("reaction|{}", rate_limit_ip(&headers, peer.as_ref()));
    let decision = state
        .rate_limiter
        .check(&rate_key, 30, Duration::from_secs(60));
    if !decision.allowed() {
        return Err(ApiError::rate_limited_retry_after(decision.retry_after()));
    }
    let reaction = request.reaction.trim();
    if !aries_core::content::ALLOWED_ARTICLE_REACTIONS.contains(&reaction) {
        return Err(ApiError::bad_request(
            "INVALID_REACTION",
            "Unsupported reaction key",
        ));
    }
    let article = state
        .content
        .find_published_article_by_slug(&slug)
        .await?
        .ok_or_else(|| ApiError::not_found("ARTICLE_NOT_FOUND", "Article was not found"))?;
    let fp = Sha256::digest(client_fingerprint_with_peer(&headers, peer.as_ref()).as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let snapshot = state
        .content
        .toggle_article_reaction(article.id, reaction, &fp)
        .await?;
    Ok(json_with_cache(
        &ArticleReactionsResponse {
            counts: snapshot.counts,
            selected: snapshot.selected,
        },
        CACHE_NO_STORE,
    ))
}

/// 密码文章详情专用缓存策略：private, no-store。
const CACHE_NO_STORE_PRIVATE: &str = "private, no-store";

// ============================================================
// AI 检索：相关文章与对话式搜索（features.smart_search 开关，默认关闭）
// ============================================================

/// 对话式搜索限流：同一客户端 5 次/分钟 + 50 次/天；全站总配额 300 次/天，最多 3 路并发。
const ASK_RATE_LIMIT_PER_MINUTE: usize = 5;
const ASK_RATE_WINDOW: Duration = Duration::from_secs(60);
const ASK_RATE_LIMIT_PER_DAY: usize = 50;
const ASK_GLOBAL_LIMIT_PER_DAY: usize = 300;
const ASK_DAY_WINDOW: Duration = Duration::from_secs(24 * 60 * 60);
const ASK_MAX_CONCURRENT_STREAMS: usize = 3;
const ASK_CONCURRENCY_RETRY_AFTER: Duration = Duration::from_secs(2);
const ASK_MAX_QUESTION_CHARS: usize = 300;
const ASK_MAX_OUTPUT_TOKENS: u32 = 700;
const ASK_CHUNK_LIMIT: usize = 8;
const ASK_EMPTY_CONTEXT_REPLY: &str =
    "站内暂时没有找到足够相关的内容来回答这个问题，你可以换个关键词试试，或前往搜索页检索。";

/// 进程级并发信号量：限制同一时刻进行中的 AI 检索与 SSE 问答数量，防止多 IP 并发耗尽供应商配额。
fn ask_concurrency_limiter() -> &'static Arc<tokio::sync::Semaphore> {
    static LIMITER: OnceLock<Arc<tokio::sync::Semaphore>> = OnceLock::new();
    LIMITER.get_or_init(|| Arc::new(tokio::sync::Semaphore::new(ASK_MAX_CONCURRENT_STREAMS)))
}

/// 判定检索结果是否为空，命中时短路直接返回提示而不调用 LLM。
fn should_short_circuit_ask(context: &str, sources: &[AskSource]) -> bool {
    context.trim().is_empty() || sources.is_empty()
}

/// 构造空检索短路时的 SSE 事件序列（保持 start → delta → sources → done 契约）。
fn build_empty_ask_events(model: &str) -> Vec<axum::response::sse::Event> {
    vec![
        AskOut::Start.into_event(model),
        AskOut::Delta(ASK_EMPTY_CONTEXT_REPLY.to_owned()).into_event(model),
        AskOut::Sources(Vec::new()).into_event(model),
        AskOut::Done.into_event(model),
    ]
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
struct RelatedParams {
    /// 返回篇数上限（1–12，默认 6）。
    limit: Option<usize>,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct RelatedArticleResponse {
    slug: String,
    title: String,
    cover_url: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    published_at: Option<time::OffsetDateTime>,
}

impl From<aries_core::retrieval::RelatedArticle> for RelatedArticleResponse {
    /// 相关文章 → 响应 DTO。
    fn from(article: aries_core::retrieval::RelatedArticle) -> Self {
        Self {
            slug: article.slug,
            title: article.title,
            cover_url: article.cover_url,
            published_at: article.published_at,
        }
    }
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct AskRequest {
    /// 用户问题，1–300 字符。
    question: String,
    /// 可选人机验证 token（启用 `search_ask` 作用域时必填）。
    #[serde(default)]
    captcha_token: Option<String>,
}

/// 对话式搜索引用的来源文章。
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
struct AskSource {
    slug: String,
    title: String,
}

/// 加载 AI 设置并做检索门禁：全局未启用或未开 smart_search 一律 404
/// （开关默认关闭，未开启时不暴露 AI 能力的存在）。
async fn smart_search_settings(state: &AppState) -> Result<aries_core::ai::AiSettings, ApiError> {
    let record = state
        .settings
        .get_group(aries_core::settings::SettingGroup::Ai)
        .await?;
    let settings: aries_core::ai::AiSettings =
        serde_json::from_value(record.payload).map_err(|_| ApiError::internal())?;
    if !settings.enabled || !settings.features.smart_search {
        return Err(ApiError::not_found(
            "AI_RETRIEVAL_DISABLED",
            "AI retrieval is not enabled",
        ));
    }
    Ok(settings)
}

/// 相关文章：以文章标题 + 摘要为查询向量，取相近的已发布文章。
/// 文章无已发布状态或 AI 检索未开启时返回 404，空结果返回 200 空数组。
/// 相关文章推荐：按 embedding 余弦最近邻取同站已发布文章；依赖 smart_search 开关与 embedding 配置。
#[utoipa::path(
    get,
    path = "/api/public/articles/{slug}/related",
    tag = "Public Articles",
    operation_id = "relatedArticles",
    summary = "相关文章推荐",
    description = "以文章标题 + 摘要为查询向量，返回内容相近的其他已发布文章（默认 6 篇，最多 12 篇）。`features.smart_search` 未开启、Embedding 未配置或文章不存在时返回 404；无相近文章返回 200 空数组。",
    params(
        ("slug" = String, Path, description = "文章 Slug（不区分大小写）"),
        RelatedParams,
    ),
    responses(
        (status = 200, description = "相关文章列表（可能为空数组）", body = [RelatedArticleResponse]),
        (status = 404, description = "文章不存在或 AI 检索未开启（`ARTICLE_NOT_FOUND` / `AI_RETRIEVAL_DISABLED`）", body = crate::openapi::ErrorResponse),
    )
)]
async fn related_articles(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    Query(params): Query<RelatedParams>,
) -> Result<Response, ApiError> {
    let settings = smart_search_settings(&state).await?;
    if !settings.is_embedding_configured() {
        return Err(ApiError::not_found(
            "AI_RETRIEVAL_DISABLED",
            "AI retrieval is not enabled",
        ));
    }
    let article = state
        .content
        .find_published_article_by_slug(&slug)
        .await?
        .ok_or_else(|| ApiError::not_found("ARTICLE_NOT_FOUND", "Article was not found"))?;
    let limit = params.limit.unwrap_or(6).clamp(1, 12);

    // 以标题 + 摘要组成查询向量；Embedding 调用失败归 502（错误响应不缓存）。
    let query = format!("{}\n{}", article.title, article.summary);
    let vectors = state
        .ai
        .embed(&settings, &[query])
        .await
        .map_err(|_| ApiError::bad_gateway("AI_PROVIDER_FAILED", "AI provider error"))?;
    let Some(vector) = vectors.into_iter().next() else {
        return Err(ApiError::bad_gateway(
            "AI_PROVIDER_FAILED",
            "AI provider error",
        ));
    };
    let related = state
        .chunks
        .nearest_articles(&vector, article.id, limit)
        .await
        .map_err(|_| ApiError::internal())?;
    let body: Vec<RelatedArticleResponse> = related.into_iter().map(Into::into).collect();
    Ok(json_with_cache(&body, CACHE_ARTICLE))
}

// ------------------------------------------------------------
// 对话式搜索（SSE）
// ------------------------------------------------------------

/// ask 流事件：与编辑器助手同一套事件名（start/delta/usage/done/error），
/// 额外新增 `sources` 事件（done 之前发出，携带引用文章列表）。
enum AskOut {
    Start,
    Delta(String),
    Sources(Vec<AskSource>),
    Usage(aries_core::ai::AiUsage),
    Done,
    Error(&'static str),
}

impl AskOut {
    /// 领域事件 → SSE 事件；sources 事件在 done 之前发出，携带引用文章列表。
    fn into_event(self, model: &str) -> axum::response::sse::Event {
        use axum::response::sse::Event;
        match self {
            Self::Start => Event::default().event("start").data(
                serde_json::json!({
                    "feature": aries_core::ai::AiFeature::SearchAsk.as_str(),
                    "model": model,
                    "prompt_version": aries_core::ai_prompts::PROMPT_VERSION,
                })
                .to_string(),
            ),
            Self::Delta(text) => Event::default()
                .event("delta")
                .data(serde_json::json!({ "text": text }).to_string()),
            Self::Sources(items) => Event::default()
                .event("sources")
                .data(serde_json::json!({ "items": items }).to_string()),
            Self::Usage(usage) => Event::default()
                .event("usage")
                .data(serde_json::to_string(&usage).unwrap_or_default()),
            Self::Done => Event::default().event("done").data("{}"),
            Self::Error(code) => Event::default()
                .event("error")
                .data(serde_json::json!({ "code": code }).to_string()),
        }
    }
}

/// 对话式搜索：SSE 流式回答，附来源文章引用；依赖 smart_search 开关与 embedding 配置。
#[utoipa::path(
    post,
    path = "/api/public/search/ask",
    tag = "Public Articles",
    operation_id = "searchAsk",
    summary = "对话式站内搜索（AI 问答）",
    description = "检索已发布文章内容块（配置 Embedding 时取向量近邻，否则降级为关键词搜索摘要），由 LLM 流式生成带引用序号的回答（单次输出上限 700 token；无相关内容时短路返回提示不调用 LLM）。SSE 事件序列：`start` → `delta` × N → `sources`（引用文章列表，`done` 之前）→ `usage` → `done`；失败以 `error` 事件终止。`features.smart_search` 未开启或 AI 未启用时返回 404 `AI_RETRIEVAL_DISABLED`；匿名限流 5 次/分钟 + 50 次/天（单 IP）、全站总配额 300 次/天且最多 3 路并发。",
    request_body(content = AskRequest, description = "用户问题"),
    responses(
        (status = 200, description = "SSE 流（`text/event-stream`）", content_type = "text/event-stream"),
        (status = 400, description = "问题为空或超过 300 字符（`INVALID_AI_INPUT`）", body = crate::openapi::ErrorResponse),
        (status = 404, description = "AI 检索未开启（`AI_RETRIEVAL_DISABLED`）", body = crate::openapi::ErrorResponse),
        (status = 429, description = "超过匿名限流（5 次/分钟 + 50 次/天）", body = crate::openapi::ErrorResponse),
    )
)]
async fn search_ask(
    State(state): State<AppState>,
    peer: Option<ClientPeer>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<AskRequest>,
) -> Result<Response, ApiError> {
    let question = request.question.trim().to_owned();
    if question.is_empty() || question.chars().count() > ASK_MAX_QUESTION_CHARS {
        return Err(ApiError::bad_request(
            "INVALID_AI_INPUT",
            "Question length is invalid",
        ));
    }
    let settings = smart_search_settings(&state).await?;
    if !settings.is_configured() {
        return Err(ApiError::not_found(
            "AI_RETRIEVAL_DISABLED",
            "AI retrieval is not enabled",
        ));
    }
    // 限流先于 Captcha 与 Provider 调用；分钟与天窗口使用独立 key，防止短窗口提前裁剪天窗口计数。
    let ip = rate_limit_ip(&headers, peer.as_ref());
    for (prefix, limit, window) in [
        ("ai-ask:min", ASK_RATE_LIMIT_PER_MINUTE, ASK_RATE_WINDOW),
        ("ai-ask:day", ASK_RATE_LIMIT_PER_DAY, ASK_DAY_WINDOW),
    ] {
        let decision = state
            .rate_limiter
            .check(&format!("{prefix}:{ip}"), limit, window);
        if !decision.allowed() {
            return Err(ApiError::rate_limited_retry_after(decision.retry_after()));
        }
    }
    super::captcha::verify_captcha_if_required(
        &state,
        "search_ask",
        request.captcha_token.as_deref(),
        Some(&ip),
    )
    .await?;

    // 全站日配额放在 Captcha 通过之后，防止未过验证的脚本耗尽正常访客的共享配额。
    let global_decision = state.rate_limiter.check(
        "ai-ask:global:day",
        ASK_GLOBAL_LIMIT_PER_DAY,
        ASK_DAY_WINDOW,
    );
    if !global_decision.allowed() {
        return Err(ApiError::rate_limited_retry_after(
            global_decision.retry_after(),
        ));
    }

    // 并发槽位在检索与 SSE 流结束（含断连）前一直持有，避免多 IP 并发打满后端与供应商配额。
    let permit = ask_concurrency_limiter()
        .clone()
        .try_acquire_owned()
        .map_err(|_| ApiError::rate_limited_retry_after(ASK_CONCURRENCY_RETRY_AFTER))?;

    // 检索：配置 embedding 时取向量近邻内容块；未配置时降级为关键词搜索命中文章摘要。
    let (context, sources) = if settings.is_embedding_configured() {
        let vectors = state
            .ai
            .embed(&settings, std::slice::from_ref(&question))
            .await
            .map_err(|_| ApiError::bad_gateway("AI_PROVIDER_FAILED", "AI provider error"))?;
        let Some(vector) = vectors.into_iter().next() else {
            return Err(ApiError::bad_gateway(
                "AI_PROVIDER_FAILED",
                "AI provider error",
            ));
        };
        let chunks = state
            .chunks
            .nearest_chunks(&vector, ASK_CHUNK_LIMIT)
            .await
            .map_err(|_| ApiError::internal())?;
        let mut context = String::new();
        let mut sources: Vec<AskSource> = Vec::new();
        for (index, chunk) in chunks.iter().enumerate() {
            context.push_str(&format!(
                "[{}] 《{}》{}：{}\n\n",
                index + 1,
                chunk.article_title,
                if chunk.heading.is_empty() {
                    String::new()
                } else {
                    format!("（{}）", chunk.heading)
                },
                chunk.content,
            ));
            if !sources.iter().any(|s| s.slug == chunk.article_slug) {
                sources.push(AskSource {
                    slug: chunk.article_slug.clone(),
                    title: chunk.article_title.clone(),
                });
            }
        }
        (context, sources)
    } else {
        let hits = state
            .content
            .search_public_articles(&question, 1, 4)
            .await?;
        let mut context = String::new();
        let mut sources = Vec::new();
        for (index, hit) in hits.items.iter().enumerate() {
            context.push_str(&format!(
                "[{}] 《{}》摘要：{}\n\n",
                index + 1,
                hit.article.title,
                hit.article.summary,
            ));
            sources.push(AskSource {
                slug: hit.article.slug.clone(),
                title: hit.article.title.clone(),
            });
        }
        (context, sources)
    };

    let model = settings.model.clone().unwrap_or_default();
    // 空检索短路：没有命中相关内容时直接返回提示，不调用 LLM 消耗 Token。
    if should_short_circuit_ask(&context, &sources) {
        drop(permit);
        let events: Vec<Result<axum::response::sse::Event, std::convert::Infallible>> =
            build_empty_ask_events(&model).into_iter().map(Ok).collect();
        return Ok(
            axum::response::sse::Sse::new(futures_util::stream::iter(events)).into_response(),
        );
    }

    let messages = aries_core::ai_prompts::search_ask_messages(&question, &context);
    let (tx, mut rx) = tokio::sync::mpsc::channel::<
        Result<axum::response::sse::Event, std::convert::Infallible>,
    >(64);
    tokio::spawn(run_ask_stream(
        state, settings, messages, sources, model, tx, permit,
    ));
    Ok(
        axum::response::sse::Sse::new(futures_util::stream::poll_fn(move |cx| rx.poll_recv(cx)))
            .into_response(),
    )
}

/// 驱动 ask 流：start → delta 转发 → sources → usage/done → 落审计。
/// 持有并发信号量 permit，任务结束或客户端断连丢弃任务时自动归还槽位。
async fn run_ask_stream(
    state: AppState,
    settings: aries_core::ai::AiSettings,
    messages: Vec<aries_core::ai::AiMessage>,
    sources: Vec<AskSource>,
    model: String,
    sender: tokio::sync::mpsc::Sender<Result<axum::response::sse::Event, std::convert::Infallible>>,
    _permit: tokio::sync::OwnedSemaphorePermit,
) {
    let started = std::time::Instant::now();
    let send = |event: AskOut| {
        let sender = sender.clone();
        let model = model.clone();
        async move { sender.send(Ok(event.into_event(&model))).await.is_ok() }
    };

    if !send(AskOut::Start).await {
        return;
    }

    let (inner_tx, mut inner_rx) = tokio::sync::mpsc::channel::<aries_core::ai::AiStreamEvent>(64);
    let provider = state.ai.clone();
    let provider_handle = tokio::spawn(async move {
        provider
            .chat_stream(
                &settings,
                aries_core::ai::AiChatRequest {
                    messages,
                    max_tokens: Some(ASK_MAX_OUTPUT_TOKENS),
                    ..aries_core::ai::AiChatRequest::default()
                },
                inner_tx,
            )
            .await
    });

    let mut usage: Option<aries_core::ai::AiUsage> = None;
    let mut failure: Option<aries_core::ai::AiError> = None;
    let mut cancelled = false;
    while let Some(event) = inner_rx.recv().await {
        let out = match event {
            aries_core::ai::AiStreamEvent::Delta(delta) => AskOut::Delta(delta),
            aries_core::ai::AiStreamEvent::Usage(value) => {
                usage = Some(value);
                AskOut::Usage(value)
            }
            aries_core::ai::AiStreamEvent::Done => break,
        };
        if !send(out).await {
            cancelled = true;
            provider_handle.abort();
            break;
        }
    }
    if !cancelled && failure.is_none() {
        match provider_handle.await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => failure = Some(error),
            Err(_) => failure = Some(aries_core::ai::AiError::ProviderFailed),
        }
    }

    let (status, terminal) = if cancelled {
        (aries_core::ai::AiRequestStatus::Cancelled, None)
    } else if let Some(error) = &failure {
        let code = match error {
            aries_core::ai::AiError::Timeout => "AI_PROVIDER_TIMEOUT",
            aries_core::ai::AiError::RateLimited => "AI_RATE_LIMITED",
            _ => "AI_PROVIDER_FAILED",
        };
        (
            aries_core::ai::AiRequestStatus::Failed,
            Some(AskOut::Error(code)),
        )
    } else {
        (aries_core::ai::AiRequestStatus::Success, Some(AskOut::Done))
    };
    // 来源列表在成功/失败的收尾前统一发出（done 之前），前端据此渲染引用。
    if !send(AskOut::Sources(sources)).await {
        return;
    }
    if let Some(event) = terminal {
        let _ = send(event).await;
    }

    let usage = usage.unwrap_or_default();
    if let Err(error) = state
        .ai_requests
        .record(aries_core::ai::NewAiRequest {
            feature: aries_core::ai::AiFeature::SearchAsk,
            operator_user_id: None,
            model,
            status,
            prompt_tokens: usage.prompt_tokens,
            completion_tokens: usage.completion_tokens,
            latency_ms: i32::try_from(started.elapsed().as_millis()).unwrap_or(i32::MAX),
            error_category: failure.as_ref().map(|error| error.category().to_owned()),
        })
        .await
    {
        tracing::warn!(error = %error, "failed to record ai request");
    }
}

/// 上一篇/下一篇的引用投影：取指定方向的邻居 slug/title。
fn neighbor_ref(neighbors: &ArticleNeighbors, previous: bool) -> Option<NeighborRef> {
    let neighbor = if previous {
        neighbors.previous.as_ref()
    } else {
        neighbors.next.as_ref()
    };
    neighbor.map(|value| NeighborRef {
        slug: value.slug.clone(),
        title: value.title.clone(),
    })
}

/// 密码文章解锁：校验访问密码，成功签发 HMAC 凭据 Cookie（2 小时，限流防爆破）。
#[utoipa::path(
    post,
    path = "/api/public/articles/{slug}/access",
    tag = "Public Articles",
    operation_id = "unlockArticle",
    summary = "密码文章解锁",
    description = "校验访问密码；成功后下发 HttpOnly Cookie `aries_article_access_{article_id}`（Path `/`、SameSite=Lax、2 小时），值为 HMAC-SHA256 凭据，密码修改后自动失效。同一客户端对同一文章限流 5 次/分钟。响应对所有缓存 `no-store`。",
    params(
        ("slug" = String, Path, description = "文章 Slug（不区分大小写）"),
    ),
    request_body(content = UnlockRequest, description = "访问密码"),
    responses(
        (status = 200, description = "解锁成功，`Set-Cookie` 携带访问凭据", body = UnlockResponse),
        (status = 400, description = "文章未设置访问密码（`ARTICLE_NOT_PROTECTED`）", body = crate::openapi::ErrorResponse),
        (status = 401, description = "密码错误（`INVALID_ARTICLE_PASSWORD`）", body = crate::openapi::ErrorResponse),
        (status = 404, description = "文章不存在或未发布（`ARTICLE_NOT_FOUND`）", body = crate::openapi::ErrorResponse),
        (status = 429, description = "解锁尝试过于频繁（5 次/分钟）", body = crate::openapi::ErrorResponse),
    )
)]
async fn unlock_article(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    peer: Option<ClientPeer>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<UnlockRequest>,
) -> Result<Response, ApiError> {
    let article = state
        .content
        .find_published_article_by_slug(&slug)
        .await?
        .ok_or_else(|| ApiError::not_found("ARTICLE_NOT_FOUND", "Article was not found"))?;

    // 限流在 Captcha 与密码校验之前：使用纯 IP 维度，防换 UA 爆破。
    let ip = rate_limit_ip(&headers, peer.as_ref());
    let rate_key = format!("article-access:{}:{ip}", article.id);
    let decision = state
        .rate_limiter
        .check(&rate_key, ACCESS_RATE_LIMIT, ACCESS_RATE_WINDOW);
    if !decision.allowed() {
        return Err(ApiError::rate_limited_retry_after(decision.retry_after()));
    }
    super::captcha::verify_captcha_if_required(
        &state,
        "article_unlock",
        request.captcha_token.as_deref(),
        Some(&ip),
    )
    .await?;

    let Some(password_hash) = state.content.article_password_hash(article.id).await? else {
        return Err(ApiError::bad_request(
            "ARTICLE_NOT_PROTECTED",
            "Article is not password protected",
        ));
    };
    let verified = state
        .passwords
        .verify(request.password.trim(), &password_hash)
        .map_err(|_| ApiError::internal())?;
    if !verified {
        return Err(ApiError::unauthorized_with(
            "INVALID_ARTICLE_PASSWORD",
            "Article access password is incorrect",
        ));
    }

    let credential = access_credential(&state.config.bootstrap_secret, article.id, &password_hash);
    // Path 必须放宽到站点根：前端整页刷新后由 SSR 透传 Cookie 重新拉取正文，
    // 而浏览器只会把 Cookie 发给 URL Path 以 Cookie Path 为前缀的请求——
    // 页面地址是 /articles/{slug}，缩到 API 子路径会导致 SSR 永远收不到解锁 Cookie。
    // 按文章隔离由 Cookie 名（含 article_id）与 HMAC 凭据本身保证。
    let cookie = Cookie::build((access_cookie_name(article.id), credential))
        .path("/")
        .http_only(true)
        .secure(state.config.cookie_secure)
        .same_site(SameSite::Lax)
        .max_age(CookieDuration::seconds(ACCESS_COOKIE_TTL.as_secs() as i64))
        .build();
    let mut response = Json(serde_json::json!({ "unlocked": true })).into_response();
    if let Ok(value) = cookie.to_string().parse() {
        response.headers_mut().append(header::SET_COOKIE, value);
    }
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static(CACHE_NO_STORE),
    );
    Ok(response)
}

/// 浏览计数响应。
#[derive(Debug, Serialize, utoipa::ToSchema)]
struct ArticleViewResponse {
    /// 当前浏览量。
    visit_count: i64,
}

/// 浏览计数：30 分钟滑动窗口去重后 `visit_count` +1。
#[utoipa::path(
    post,
    path = "/api/public/articles/{slug}/views",
    tag = "Public Articles",
    operation_id = "recordArticleView",
    summary = "记录文章浏览量",
    description = "浏览量 +1；同一客户端（IP + User-Agent 指纹）30 分钟滑动窗口内重复调用只计一次，窗口内重复调用返回当前计数。客户端不能指定计数值。响应 `no-store`。",
    params(
        ("slug" = String, Path, description = "文章 Slug（不区分大小写）"),
    ),
    responses(
        (status = 200, description = "当前浏览量", body = ArticleViewResponse),
        (status = 404, description = "文章不存在或未发布（`ARTICLE_NOT_FOUND`）", body = crate::openapi::ErrorResponse),
    )
)]
async fn record_article_view(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    peer: Option<ClientPeer>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let article = state
        .content
        .find_published_article_by_slug(&slug)
        .await?
        .ok_or_else(|| ApiError::not_found("ARTICLE_NOT_FOUND", "Article was not found"))?;
    // 窗口内重复访问直接返回当前计数，不落库（纯 IP 维度防换 UA 刷阅读量）。
    let dedup_key = format!(
        "article-view:{}:{}",
        article.id,
        rate_limit_ip(&headers, peer.as_ref())
    );
    let count = if state
        .rate_limiter
        .check(&dedup_key, 1, VIEW_DEDUP_WINDOW)
        .allowed()
    {
        let next_count = state.content.increment_visit_count(article.id).await?;
        // 记录按日聚合与外站来源域名（剥离路径与 query，不存原始 IP）。
        let self_host = state
            .site_settings
            .get()
            .await
            .ok()
            .and_then(|s| reqwest::Url::parse(&s.site_url).ok())
            .and_then(|u| u.host_str().map(str::to_ascii_lowercase));
        let referer_host = headers
            .get(header::REFERER)
            .and_then(|v| v.to_str().ok())
            .and_then(|raw| reqwest::Url::parse(raw).ok())
            .and_then(|u| u.host_str().map(str::to_ascii_lowercase))
            .filter(|host| self_host.as_deref() != Some(host.as_str()));
        if let Err(error) = state
            .analytics
            .record_article_view(article.id, referer_host.as_deref())
            .await
        {
            tracing::warn!(error = %error, article_id = article.id, "failed to record daily view");
        }
        next_count
    } else {
        article.visit_count
    };
    Ok(json_with_cache(
        &serde_json::json!({ "visit_count": count }),
        CACHE_NO_STORE,
    ))
}

/// 公开全文搜索：FTS 与 ILIKE 兜底取并集；摘要未覆盖命中时回正文纯文本片段。
#[utoipa::path(
    get,
    path = "/api/public/search",
    tag = "Public Articles",
    operation_id = "searchPublicArticles",
    summary = "全文搜索已发布文章",
    description = "PostgreSQL FTS `simple` 分词，OR ILIKE 兜底标题与摘要，只命中 Published；结果不含正文全文。按相关度排序（标题命中 > 摘要命中 > 仅正文命中，同档按发布时间倒序）。摘要未覆盖的正文命中在 `matched_excerpt` 返回纯文本片段（Markdown 已剥离、两端可带 `…`），由前端负责关键词高亮；摘要已含关键词时不返回该字段。分页大小取站点设置 `page_size_search`。`page > 1` 且当前页无命中时返回 404 `PAGE_OUT_OF_RANGE`；page=1 无命中保持 200。",
    params(SearchParams),
    responses(
        (status = 200, description = "搜索命中分页", body = PublicArticlePageResponse),
        (status = 400, description = "关键词为空或过长（`INVALID_SEARCH_KEYWORD`）", body = crate::openapi::ErrorResponse),
        (status = 404, description = "越界分页（`PAGE_OUT_OF_RANGE`）", body = crate::openapi::ErrorResponse),
    )
)]
async fn search_public_articles(
    State(state): State<AppState>,
    Query(params): Query<SearchParams>,
) -> Result<Response, ApiError> {
    let keyword = params.q.unwrap_or_default().trim().to_owned();
    if keyword.is_empty() || keyword.chars().count() > 100 {
        return Err(ApiError::bad_request(
            "INVALID_SEARCH_KEYWORD",
            "Search keyword is required",
        ));
    }
    let settings = state.site_settings.get().await?;
    let page_size = u32::try_from(settings.page_size_search.clamp(1, 100)).unwrap_or(10);
    let page = state
        .content
        .search_public_articles(&keyword, params.page, page_size)
        .await?;
    reject_out_of_range_page(page.page, page.items.len())?;
    if page.page == 1 {
        let total_i32 = i32::try_from(page.total.max(0)).unwrap_or(i32::MAX);
        if let Err(error) = state
            .analytics
            .record_search_query(&keyword, total_i32)
            .await
        {
            tracing::warn!(error = %error, "failed to record search query analytics");
        }
    }
    let mut items: Vec<PublicArticleListItem> = page
        .items
        .iter()
        .map(|hit| {
            let mut item = PublicArticleListItem::from(&hit.article);
            item.matched_excerpt = hit.snippet.clone();
            item
        })
        .collect();
    attach_cover_dimensions(&state, &mut items).await;
    Ok(json_with_cache(
        &PublicArticlePageResponse {
            items,
            total: page.total,
            page: page.page,
            page_size: page.page_size,
        },
        CACHE_ARTICLE,
    ))
}

/// 搜索建议：标题/摘要前缀优先匹配，供输入即搜下拉（不泄露其他字段）。
#[utoipa::path(
    get,
    path = "/api/public/search/suggest",
    tag = "Public Articles",
    operation_id = "searchSuggest",
    summary = "搜索建议（输入即搜下拉）",
    description = "标题/摘要包含匹配，标题前缀命中优先，按发布时间倒序取前 `limit` 条，只命中 Published。响应不可缓存。",
    params(SuggestParams),
    responses(
        (status = 200, description = "建议列表（可能为空数组）", body = [SearchSuggestionResponse]),
        (status = 400, description = "关键词为空或过长（`INVALID_SEARCH_KEYWORD`）", body = crate::openapi::ErrorResponse),
    )
)]
async fn search_suggest(
    State(state): State<AppState>,
    Query(params): Query<SuggestParams>,
) -> Result<Response, ApiError> {
    let keyword = params.q.unwrap_or_default().trim().to_owned();
    if keyword.is_empty() || keyword.chars().count() > 100 {
        return Err(ApiError::bad_request(
            "INVALID_SEARCH_KEYWORD",
            "Search keyword is required",
        ));
    }
    let limit = params.limit.unwrap_or(8).clamp(1, 20);
    // 输入即搜随 keystroke 高频触发，响应不可缓存
    let suggestions = state.content.search_suggest(&keyword, limit).await?;
    let body: Vec<SearchSuggestionResponse> = suggestions
        .into_iter()
        .map(|suggestion| SearchSuggestionResponse {
            slug: suggestion.slug,
            title: suggestion.title,
        })
        .collect();
    Ok(json_with_cache(&body, CACHE_NO_STORE))
}

/// 分页归档：按站点设置截取已发布文章，当前页按年/月分组，组内按发布时间倒序。
#[utoipa::path(
    get,
    path = "/api/public/archives",
    tag = "Public Articles",
    operation_id = "listPublicArchives",
    summary = "文章归档分页",
    description = "Published 文章按 year/month 倒序分页，页内按年月分组、组内按发布时间倒序；分页大小取站点设置 `page_size_archive`，月份 count 为完整月份文章数。`page > 1` 且当前页无文章时返回 404 `PAGE_OUT_OF_RANGE`。",
    params(ArchiveParams),
    responses(
        (status = 200, description = "当前页归档分组与全站文章总数", body = ArchivePageResponse),
        (status = 404, description = "分页越界（PAGE_OUT_OF_RANGE）", body = crate::openapi::ErrorResponse),
    )
)]
async fn list_public_archives(
    State(state): State<AppState>,
    Query(params): Query<ArchiveParams>,
) -> Result<Response, ApiError> {
    let settings = state.site_settings.get().await?;
    let page_size = u32::try_from(settings.page_size_archive.clamp(1, 100)).unwrap_or(20);
    let archives = state
        .content
        .list_public_archives(params.page, page_size)
        .await?;
    let item_count = archives
        .months
        .iter()
        .map(|month| month.articles.len())
        .sum();
    reject_out_of_range_page(archives.page, item_count)?;
    let body = ArchivePageResponse {
        items: archives.months.into_iter().map(Into::into).collect(),
        total: archives.total,
        page: archives.page,
        page_size: archives.page_size,
    };
    Ok(json_with_cache(&body, CACHE_AGGREGATE))
}

/// 每篇文章独立的解锁 Cookie 名（含文章 ID，避免文章间互相解锁）。
fn access_cookie_name(article_id: i64) -> String {
    format!("aries_article_access_{article_id}")
}

/// 解锁凭据 = HMAC-SHA256(bootstrap_secret, article_id + "." + password_hash)。
/// 密码修改后 Hash 变化，旧凭据自动失效，无需服务端存储或撤销列表。
fn access_credential(secret: &str, article_id: i64, password_hash: &str) -> String {
    let mut mac =
        HmacSha256::new_from_slice(secret.as_bytes()).expect("HMAC accepts keys of any length");
    mac.update(article_id.to_string().as_bytes());
    mac.update(b".");
    mac.update(password_hash.as_bytes());
    mac.finalize()
        .into_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn access_credential_is_stable_and_binds_article_and_password() {
        let first = access_credential("secret-0123456789", 1, "hash-a");
        assert_eq!(first.len(), 64);
        assert_eq!(first, access_credential("secret-0123456789", 1, "hash-a"));
        assert_ne!(first, access_credential("secret-0123456789", 2, "hash-a"));
        assert_ne!(first, access_credential("secret-0123456789", 1, "hash-b"));
        assert_ne!(first, access_credential("other-secret", 1, "hash-a"));
    }

    #[test]
    fn should_short_circuit_ask_on_empty_context_or_sources() {
        let sample = vec![AskSource {
            slug: "rust-notes".to_owned(),
            title: "Rust Notes".to_owned(),
        }];
        assert!(should_short_circuit_ask("", &sample));
        assert!(should_short_circuit_ask("   \n\t ", &sample));
        assert!(should_short_circuit_ask("[1] some context", &[]));
        assert!(!should_short_circuit_ask("[1] some context", &sample));
    }

    #[test]
    fn ask_empty_events_follow_stream_contract() {
        let events = build_empty_ask_events("gpt-4o-mini");
        assert_eq!(events.len(), 4);
        // 确认单次输出上限为有限正值，避免无上限烧 Token。
        const { assert!(ASK_MAX_OUTPUT_TOKENS > 0 && ASK_MAX_OUTPUT_TOKENS <= 1024) };
    }

    #[test]
    fn ask_concurrency_limiter_caps_and_releases_permits() {
        let limiter = ask_concurrency_limiter().clone();
        let mut permits = Vec::new();
        for _ in 0..ASK_MAX_CONCURRENT_STREAMS {
            permits.push(
                limiter
                    .clone()
                    .try_acquire_owned()
                    .expect("permit available"),
            );
        }
        assert!(limiter.clone().try_acquire_owned().is_err());
        drop(permits);
        assert!(limiter.try_acquire_owned().is_ok());
    }
}
