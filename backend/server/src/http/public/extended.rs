//! Public 扩展内容只读端点：Page / Journal / Gallery / Link / Navigation。
//! 只返回 published / public / visible 数据；Private Journal 永不外泄（Phase 06 §5）。

use aries_core::{
    content::ArticleStatus,
    galleries::GalleryError,
    journals::JournalPage,
    navigation::{NavigationItem, NavigationTargetType},
    pages::PageError,
};
use axum::{
    Router,
    extract::{Path, Query, State},
    http::HeaderMap,
    response::Response,
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use time::OffsetDateTime;

use crate::http::error::ApiError;
use crate::http::extract::ApiJson;
use crate::state::AppState;

use super::{
    CACHE_AGGREGATE, CACHE_ARTICLE, CACHE_NO_STORE, ClientPeer, anti_spam,
    client_fingerprint_with_peer, json_with_cache, rate_limit_ip, reject_out_of_range_page,
};

/// 注册扩展内容公开路由：Page / Journal / Gallery / Photos / Link / Navigation（挂载在 `/api/public` 下）。
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/pages/{slug}", get(get_page))
        .route("/journals", get(list_journals))
        .route("/journals/{id}/like", post(toggle_journal_like))
        .route("/galleries", get(list_galleries))
        .route("/galleries/{slug}", get(get_gallery))
        .route("/photos", get(list_photos))
        .route("/links", get(list_links))
        .route("/links/apply", post(apply_link))
        .route("/links/feed", get(list_link_feed))
        .route("/navigation", get(list_navigation))
}

// ============================================================
// Page
// ============================================================

/// 公开页面 DTO：只回渲染后的 HTML 与展示字段，不回 Markdown 源与内部字段。
#[derive(Debug, Serialize, utoipa::ToSchema)]
struct PublicPageResponse {
    /// 页面 Slug。
    slug: String,
    /// 页面标题。
    title: String,
    /// 服务端渲染并 Sanitize 后的页面 HTML。
    content_html: String,
    /// 最近更新时间（RFC 3339）。
    #[serde(with = "time::serde::rfc3339")]
    updated_at: OffsetDateTime,
}

/// 已发布页面的公开详情。
#[utoipa::path(
    get,
    path = "/api/public/pages/{slug}",
    tag = "Public Pages",
    operation_id = "getPublicPage",
    summary = "按 Slug 获取已发布页面详情",
    description = "匿名可访问；只返回 `published` 页面。草稿、已删除或不存在的 Slug 一律返回 404 `PAGE_NOT_FOUND`。响应不含 Markdown 原文。",
    params(
        ("slug" = String, Path, description = "页面 Slug")
    ),
    responses(
        (status = 200, description = "已发布页面的公开详情", body = PublicPageResponse),
        (status = 404, description = "页面不存在或未发布（PAGE_NOT_FOUND）", body = crate::openapi::ErrorResponse),
    )
)]
async fn get_page(
    State(state): State<AppState>,
    Path(slug): Path<String>,
) -> Result<Response, ApiError> {
    let page = state
        .pages
        .find_published_by_slug(&slug)
        .await?
        .ok_or(PageError::NotFound)?;
    Ok(json_with_cache(
        &PublicPageResponse {
            slug: page.slug,
            title: page.title,
            content_html: page.content_html,
            updated_at: page.updated_at,
        },
        CACHE_ARTICLE,
    ))
}

// ============================================================
// Journal
// ============================================================

#[derive(Debug, Deserialize, utoipa::IntoParams)]
struct PublicJournalParams {
    /// 页码，从 1 开始。
    #[serde(default = "crate::http::default_page")]
    page: u32,
    /// 每页条数，1–100。
    #[serde(default = "crate::http::default_page_size")]
    page_size: u32,
}

/// 公开日志条目：含渲染后的 HTML 及点赞/评论计数。
#[derive(Debug, Serialize, utoipa::ToSchema)]
struct PublicJournalResponse {
    /// 日志 ID。
    id: i64,
    /// 服务端渲染并 Sanitize 后的日志 HTML。
    content_html: String,
    /// 点赞数。
    like_count: i64,
    /// 已通过审核的评论数。
    comment_count: i64,
    /// 创建时间（RFC 3339）。
    #[serde(with = "time::serde::rfc3339")]
    created_at: OffsetDateTime,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct JournalLikeResponse {
    liked: bool,
    like_count: i64,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct PublicJournalPageResponse {
    /// 当前页条目。
    items: Vec<PublicJournalResponse>,
    /// 总条目数。
    total: i64,
    /// 当前页码。
    page: u32,
    /// 每页条数。
    page_size: u32,
}

/// 公开日志分页列表。
#[utoipa::path(
    get,
    path = "/api/public/journals",
    tag = "Public Journals",
    operation_id = "listPublicJournals",
    summary = "分页获取公开日志列表",
    description = "匿名可访问；只返回 `visibility = public` 的日志，`private` 内容永不进入结果集。稳定排序 `created_at DESC, id DESC`。`page > 1` 且当前页结果为空时返回 404 `PAGE_OUT_OF_RANGE`（page=1 空结果保持 200）。",
    params(PublicJournalParams),
    responses(
        (status = 200, description = "公开日志分页；列表项只含渲染后的 HTML", body = PublicJournalPageResponse),
        (status = 404, description = "越界分页（PAGE_OUT_OF_RANGE）", body = crate::openapi::ErrorResponse),
    )
)]
async fn list_journals(
    State(state): State<AppState>,
    Query(params): Query<PublicJournalParams>,
) -> Result<Response, ApiError> {
    // list_public 在 Repository 固定 visibility = 'public'，Private 不进入结果集。
    let result: JournalPage = state
        .journals
        .list_public(params.page.max(1), params.page_size.clamp(1, 100))
        .await?;
    reject_out_of_range_page(result.page, result.items.len())?;
    Ok(json_with_cache(
        &PublicJournalPageResponse {
            items: result
                .items
                .into_iter()
                .map(|journal| PublicJournalResponse {
                    id: journal.id,
                    content_html: journal.content_html,
                    like_count: journal.like_count,
                    comment_count: journal.comment_count,
                    created_at: journal.created_at,
                })
                .collect(),
            total: result.total,
            page: result.page,
            page_size: result.page_size,
        },
        CACHE_AGGREGATE,
    ))
}

/// 切换公开日志点赞状态（指纹去重 + 限流 30/min）。
#[utoipa::path(
    post,
    path = "/api/public/journals/{id}/like",
    tag = "Public Journals",
    operation_id = "togglePublicJournalLike",
    summary = "点赞或取消点赞公开日志",
    params(("id" = i64, Path, description = "日志 ID")),
    responses(
        (status = 200, description = "点赞结果", body = JournalLikeResponse),
        (status = 404, description = "日志不存在或为私密", body = crate::openapi::ErrorResponse),
    )
)]
async fn toggle_journal_like(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    peer: Option<ClientPeer>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let key = format!("journal-like|{}", rate_limit_ip(&headers, peer.as_ref()));
    let decision = state
        .rate_limiter
        .check(&key, 30, std::time::Duration::from_secs(60));
    if !decision.allowed() {
        return Err(ApiError::rate_limited_retry_after(decision.retry_after()));
    }
    let fp = Sha256::digest(client_fingerprint_with_peer(&headers, peer.as_ref()).as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let (liked, like_count) = state.journals.toggle_like(id, &fp).await?;
    Ok(json_with_cache(
        &JournalLikeResponse { liked, like_count },
        CACHE_NO_STORE,
    ))
}

// ============================================================
// Gallery
// ============================================================

#[derive(Debug, Deserialize, utoipa::IntoParams)]
struct PublicGalleryParams {
    /// 页码，从 1 开始。
    #[serde(default = "crate::http::default_page")]
    page: u32,
    /// 每页条数，1–100。
    #[serde(default = "crate::http::default_page_size")]
    page_size: u32,
}

/// 公开图库摘要。
#[derive(Debug, Serialize, utoipa::ToSchema)]
struct PublicGallerySummary {
    /// 图库 Slug。
    slug: String,
    /// 图库标题。
    title: String,
    /// 图库描述。
    description: String,
    /// 封面媒体公开 URL；无封面为 null。
    cover_url: Option<String>,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct PublicGalleryPageResponse {
    /// 当前页图库摘要。
    items: Vec<PublicGallerySummary>,
    /// 总条目数。
    total: i64,
    /// 当前页码。
    page: u32,
    /// 每页条数。
    page_size: u32,
}

/// 公开图库摘要分页列表。
#[utoipa::path(
    get,
    path = "/api/public/galleries",
    tag = "Public Galleries",
    operation_id = "listPublicGalleries",
    summary = "分页获取公开图库摘要列表",
    description = "匿名可访问；只返回 `published` 图库摘要，`cover_url` 取封面媒体的公开 URL。`page > 1` 且当前页结果为空时返回 404 `PAGE_OUT_OF_RANGE`（page=1 空结果保持 200）。",
    params(PublicGalleryParams),
    responses(
        (status = 200, description = "公开图库摘要分页", body = PublicGalleryPageResponse),
        (status = 404, description = "越界分页（PAGE_OUT_OF_RANGE）", body = crate::openapi::ErrorResponse),
    )
)]
async fn list_galleries(
    State(state): State<AppState>,
    Query(params): Query<PublicGalleryParams>,
) -> Result<Response, ApiError> {
    let result = state
        .galleries
        .list_public(params.page.max(1), params.page_size.clamp(1, 100))
        .await?;
    reject_out_of_range_page(result.page, result.items.len())?;
    let mut items = Vec::with_capacity(result.items.len());
    for gallery in result.items {
        let cover_url = match gallery.cover_media_id {
            Some(media_id) => state.media.find(media_id).await?.map(|asset| asset.url),
            None => None,
        };
        items.push(PublicGallerySummary {
            slug: gallery.slug,
            title: gallery.title,
            description: gallery.description,
            cover_url,
        });
    }
    Ok(json_with_cache(
        &PublicGalleryPageResponse {
            items,
            total: result.total,
            page: result.page,
            page_size: result.page_size,
        },
        CACHE_AGGREGATE,
    ))
}

/// 公开图库条目：只回展示字段与媒体 URL/尺寸，不回内部 asset 元数据。
#[derive(Debug, Serialize, utoipa::ToSchema)]
struct PublicGalleryItemResponse {
    /// 媒体公开 URL。
    url: String,
    /// 替代文本；条目未填时回退媒体资产自身的 `alt`。
    alt: String,
    /// 拍摄地点。
    location: String,
    /// 媒体宽度（像素）；未知为 null。
    width: Option<i32>,
    /// 媒体高度（像素）；未知为 null。
    height: Option<i32>,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct PublicGalleryResponse {
    /// 图库 Slug。
    slug: String,
    /// 图库标题。
    title: String,
    /// 图库描述。
    description: String,
    /// 图库条目列表；媒体缺失（软删除）的条目已被跳过。
    items: Vec<PublicGalleryItemResponse>,
}

/// 已发布图库的公开详情（含条目）。
#[utoipa::path(
    get,
    path = "/api/public/galleries/{slug}",
    tag = "Public Galleries",
    operation_id = "getPublicGallery",
    summary = "按 Slug 获取已发布图库详情",
    description = "匿名可访问；只返回 `published` 图库，草稿、已删除或不存在的 Slug 一律返回 404 `GALLERY_NOT_FOUND`。条目携带媒体公开 URL 与尺寸；条目未填 `alt` 时回退媒体资产自身的 `alt`。",
    params(
        ("slug" = String, Path, description = "图库 Slug")
    ),
    responses(
        (status = 200, description = "公开图库详情（含条目）", body = PublicGalleryResponse),
        (status = 404, description = "图库不存在或未发布（GALLERY_NOT_FOUND）", body = crate::openapi::ErrorResponse),
    )
)]
async fn get_gallery(
    State(state): State<AppState>,
    Path(slug): Path<String>,
) -> Result<Response, ApiError> {
    let gallery = state
        .galleries
        .find_published_by_slug(&slug)
        .await?
        .ok_or(GalleryError::NotFound)?;
    // 媒体摘要由 Repository 一次 JOIN 带回（消除逐条 media.find 的 N+1）；
    // 媒体缺失（软删除）时跳过该条目，公开站不出坏图。
    let items = state.galleries.list_items(gallery.id).await?;
    let mut responses = Vec::with_capacity(items.len());
    for detail in items {
        let Some(media) = detail.media else {
            continue;
        };
        let item = detail.item;
        responses.push(PublicGalleryItemResponse {
            url: media.url,
            alt: if item.alt.is_empty() {
                media.alt
            } else {
                item.alt
            },
            location: item.location,
            width: media.width,
            height: media.height,
        });
    }
    Ok(json_with_cache(
        &PublicGalleryResponse {
            slug: gallery.slug,
            title: gallery.title,
            description: gallery.description,
            items: responses,
        },
        CACHE_ARTICLE,
    ))
}

// ============================================================
// Photos（照片墙）
// ============================================================

/// 公开照片墙条目：跨相册平铺，字段已含解析后的媒体 URL/尺寸与分类名。
#[derive(Debug, Serialize, utoipa::ToSchema)]
struct PublicPhotoResponse {
    /// 媒体公开 URL。
    url: String,
    /// 替代文本。
    alt: String,
    /// 拍摄地点。
    location: String,
    /// 媒体宽度（像素）；未知为 null。
    width: Option<i32>,
    /// 媒体高度（像素）；未知为 null。
    height: Option<i32>,
    /// 所属图库 Slug。
    gallery_slug: String,
    /// 所属图库标题。
    gallery_title: String,
    /// 所属图库分类名；无分类为 null。
    category_name: Option<String>,
}

/// 公开照片墙列表。
#[utoipa::path(
    get,
    path = "/api/public/photos",
    tag = "Public Galleries",
    operation_id = "listPhotos",
    summary = "获取公开照片墙列表",
    description = "匿名可访问的照片墙：跨相册平铺所有 `published` 且未删除相册的条目，不分页（对齐旧版 xue 主题的 GetAll 行为）。稳定排序 `galleries.sort_order ASC, galleries.id ASC, gallery_items.sort_order ASC`。",
    responses(
        (status = 200, description = "公开照片墙列表", body = [PublicPhotoResponse]),
    )
)]
async fn list_photos(State(state): State<AppState>) -> Result<Response, ApiError> {
    // 不分页：个人博客照片量级一次拉完，对齐旧版 xue 的 GetAll 行为；
    // published/软删除过滤与排序规则在 Repository 的 JOIN 查询中固定。
    let photos = state.galleries.list_public_photos().await?;
    let body: Vec<PublicPhotoResponse> = photos
        .into_iter()
        .map(|photo| PublicPhotoResponse {
            url: photo.url,
            alt: photo.alt,
            location: photo.location,
            width: photo.width,
            height: photo.height,
            gallery_slug: photo.gallery_slug,
            gallery_title: photo.gallery_title,
            category_name: photo.category_name,
        })
        .collect();
    Ok(json_with_cache(&body, CACHE_AGGREGATE))
}

// ============================================================
// Link
// ============================================================

/// 公开友链 DTO：不回 status/sort_order 等管理字段；
/// `category_name` 供前端按分类分组展示（对齐旧版 xue 主题的分组标题）。
#[derive(Debug, Serialize, utoipa::ToSchema)]
struct PublicLinkResponse {
    /// 友链标题。
    title: String,
    /// 友链 URL。
    url: String,
    /// 图标 URL；无图标为 null。
    icon_url: Option<String>,
    /// 友链描述。
    description: String,
    /// 所属分类 ID；无分类为 null。
    category_id: Option<i64>,
    /// 所属分类名（供前端分组展示）；无分类或解析失败为 null。
    category_name: Option<String>,
    /// 友链 RSS 订阅地址（公开展示用，可选）。
    feed_url: Option<String>,
    /// 探活健康状态：`unknown` / `healthy` / `unreachable`。
    health_status: String,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct ApplyLinkRequest {
    title: String,
    url: String,
    icon_url: Option<String>,
    feed_url: Option<String>,
    /// 仅入库供站长审核联系，永不出任何 Public API。
    owner_email: Option<String>,
    #[serde(default)]
    description: String,
    /// 可选人机验证 token（启用 Captcha 时必填）。
    captcha_token: Option<String>,
    /// 隐藏蜜罐字段（正常用户留空；非空触发静默丢弃）。
    #[serde(default)]
    fax: Option<String>,
    /// 表单在客户端挂载时的 Unix 时间戳（秒），用于最短填写耗时校验。
    #[serde(default)]
    form_rendered_at: Option<i64>,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct ApplyLinkResponse {
    id: i64,
    status: String,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct PublicLinkFeedItemResponse {
    id: i64,
    link_title: String,
    link_url: String,
    link_icon_url: Option<String>,
    title: String,
    url: String,
    summary: String,
    #[serde(with = "time::serde::rfc3339")]
    published_at: OffsetDateTime,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct PublicLinkFeedPageResponse {
    items: Vec<PublicLinkFeedItemResponse>,
    total: i64,
    page: u32,
    page_size: u32,
}

/// 公开友情链接列表。
#[utoipa::path(
    get,
    path = "/api/public/links",
    tag = "Public Links",
    operation_id = "listPublicLinks",
    summary = "获取公开友情链接列表",
    description = "匿名可访问；只返回 `status = active` 的友情链接，不含管理字段。稳定排序 `sort_order ASC, id ASC`。",
    responses(
        (status = 200, description = "公开友情链接列表", body = [PublicLinkResponse]),
    )
)]
async fn list_links(State(state): State<AppState>) -> Result<Response, ApiError> {
    // list_public 在 Repository 固定 status = 'active'。
    let links = state.links.list_public().await?;
    let mut body = Vec::with_capacity(links.len());
    for link in links {
        // 分类名解析失败降级为 None，不让单个坏分类拖垮整个友链列表。
        let category_name = match link.category_id {
            Some(category_id) => state
                .content
                .find_category(category_id)
                .await
                .ok()
                .flatten()
                .map(|category| category.name),
            None => None,
        };
        body.push(PublicLinkResponse {
            title: link.title,
            url: link.url,
            icon_url: link.icon_url,
            description: link.description,
            category_id: link.category_id,
            category_name,
            feed_url: link.feed_url,
            health_status: link.health_status,
        });
    }
    Ok(json_with_cache(&body, CACHE_AGGREGATE))
}

/// 匿名提交友链申请：强制进入 `pending` 状态等待站长审核，含蜜罐、双窗口限流、反垃圾预筛、去重与可选 Captcha。
#[utoipa::path(
    post,
    path = "/api/public/links/apply",
    tag = "Public Links",
    operation_id = "applyPublicLink",
    summary = "自助申请友情链接",
    request_body(content = ApplyLinkRequest, content_type = "application/json"),
    responses(
        (status = 200, description = "申请已提交待审核", body = ApplyLinkResponse),
        (status = 400, description = "参数非法、人机验证或反垃圾规则未通过", body = crate::openapi::ErrorResponse),
        (status = 409, description = "相同站点 URL 已在审核或展示中（LINK_DUPLICATE）", body = crate::openapi::ErrorResponse),
        (status = 429, description = "提交过于频繁", body = crate::openapi::ErrorResponse),
    )
)]
async fn apply_link(
    State(state): State<AppState>,
    peer: Option<ClientPeer>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<ApplyLinkRequest>,
) -> Result<Response, ApiError> {
    let integrations = anti_spam::load_integration_settings(&state).await?;
    if anti_spam::is_honeypot_triggered(&integrations, request.fax.as_deref()) {
        return Ok(json_with_cache(
            &ApplyLinkResponse {
                id: 0,
                status: aries_core::links::LinkStatus::Pending.as_str().to_owned(),
            },
            CACHE_NO_STORE,
        ));
    }

    let ip = rate_limit_ip(&headers, peer.as_ref());
    for (prefix, limit, window) in [
        ("link-apply:5m", 3usize, std::time::Duration::from_secs(300)),
        (
            "link-apply:hr",
            10usize,
            std::time::Duration::from_secs(3600),
        ),
    ] {
        let rate_key = format!("{prefix}|{ip}");
        let decision = state.rate_limiter.check(&rate_key, limit, window);
        if !decision.allowed() {
            return Err(ApiError::rate_limited_retry_after(decision.retry_after()));
        }
    }

    let title = request.title.trim().to_owned();
    let url = request.url.trim().to_owned();
    aries_core::links::validate_title(&title)?;
    aries_core::links::validate_url(&url)?;
    let feed_url = request
        .feed_url
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    if let Some(ref value) = feed_url {
        aries_core::links::validate_url(value)?;
    }
    let icon_url = request
        .icon_url
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    if let Some(ref value) = icon_url {
        aries_core::links::validate_url(value)?;
    }
    let owner_email = request
        .owner_email
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    if let Some(ref email) = owner_email
        && (email.len() > 254 || !email.contains('@'))
    {
        return Err(ApiError::bad_request("INVALID_EMAIL", "Email is invalid"));
    }
    let description: String = request.description.trim().chars().take(300).collect();

    let now = OffsetDateTime::now_utc().unix_timestamp();
    anti_spam::check_min_submit_seconds(&integrations, request.form_rendered_at, now)?;
    let mut urls: Vec<&str> = vec![url.as_str()];
    if let Some(ref v) = icon_url {
        urls.push(v.as_str());
    }
    if let Some(ref v) = feed_url {
        urls.push(v.as_str());
    }
    let emails: Vec<&str> = owner_email.as_deref().into_iter().collect();
    anti_spam::check_spam_rules(&integrations, &[&title, &description], &urls, &emails, None)?;

    if state.links.exists_active_or_pending_by_url(&url).await? {
        return Err(ApiError::conflict(
            "LINK_DUPLICATE",
            "A link application for this URL already exists",
        ));
    }

    super::captcha::verify_captcha_with_settings(
        &state.config.bootstrap_secret,
        &integrations,
        "link_apply",
        request.captcha_token.as_deref(),
        Some(&ip),
    )
    .await?;

    let created = state
        .links
        .create(aries_core::links::NewLink {
            category_id: None,
            title,
            url,
            icon_url,
            feed_url,
            owner_email,
            description,
            status: aries_core::links::LinkStatus::Pending,
            sort_order: 0,
        })
        .await?;
    crate::http::webhooks::enqueue_event(
        &state,
        "link.applied",
        serde_json::json!({
            "title": "收到新的友链申请",
            "summary": format!("{} ({})", created.title, created.url),
            "link_id": created.id,
        }),
    )
    .await;
    Ok(json_with_cache(
        &ApplyLinkResponse {
            id: created.id,
            status: created.status.as_str().to_owned(),
        },
        CACHE_NO_STORE,
    ))
}

/// 友链朋友圈 RSS 聚合动态分页列表。
#[utoipa::path(
    get,
    path = "/api/public/links/feed",
    tag = "Public Links",
    operation_id = "listPublicLinkFeed",
    summary = "获取友链朋友圈动态分页",
    params(PublicJournalParams),
    responses((status = 200, description = "朋友圈聚合列表", body = PublicLinkFeedPageResponse))
)]
async fn list_link_feed(
    State(state): State<AppState>,
    Query(params): Query<PublicJournalParams>,
) -> Result<Response, ApiError> {
    let page = params.page.max(1);
    let page_size = params.page_size.clamp(1, 50);
    let (items, total) = state.links.list_feed_items(page, page_size).await?;
    reject_out_of_range_page(page, items.len())?;
    Ok(json_with_cache(
        &PublicLinkFeedPageResponse {
            items: items
                .into_iter()
                .map(|item| PublicLinkFeedItemResponse {
                    id: item.id,
                    link_title: item.link_title,
                    link_url: item.link_url,
                    link_icon_url: item.link_icon_url,
                    title: item.title,
                    url: item.url,
                    summary: item.summary,
                    published_at: item.published_at,
                })
                .collect(),
            total,
            page,
            page_size,
        },
        CACHE_AGGREGATE,
    ))
}

// ============================================================
// Navigation
// ============================================================

/// 公开导航节点：两级树，children 为一级节点的子菜单。
/// `href` 为服务端解析后的路由地址，前端直接用于 NuxtLink，无需关心 target 拼路由规则。
#[derive(Debug, Serialize, utoipa::ToSchema)]
#[schema(no_recursion)]
struct PublicNavigationNode {
    /// 菜单显示名。
    label: String,
    /// 目标类型：`article` / `page` / `category` / `url`。
    target_type: String,
    /// 内部目标 ID（article/page/category 时存在）。
    target_id: Option<i64>,
    /// 外链地址；非 url 类型为 null。
    url: Option<String>,
    /// 服务端解析后的可访问路由地址。
    href: Option<String>,
    /// 是否新标签页打开。
    open_in_new_tab: bool,
    /// 子菜单（仅一级节点可能有子节点）。
    children: Vec<PublicNavigationNode>,
}

/// 解析节点的可访问 href：url 原样保留；内部目标按 slug 拼路由，
/// 目标不存在或未发布时返回 None（调用方将剔除该节点，死链接不进公开导航）。
async fn resolve_href(state: &AppState, item: &NavigationItem) -> Result<Option<String>, ApiError> {
    match item.target_type {
        NavigationTargetType::Url => Ok(item.url.clone()),
        NavigationTargetType::Article => match item.target_id {
            Some(article_id) => {
                let article = state.content.find_article(article_id).await?;
                Ok(match article {
                    Some(article) if article.status == ArticleStatus::Published => {
                        Some(format!("/articles/{}", article.slug))
                    }
                    _ => None,
                })
            }
            None => Ok(None),
        },
        NavigationTargetType::Page => match item.target_id {
            Some(page_id) => {
                let page = state.pages.find(page_id).await?;
                // 对齐旧版 xue 主题的 /custom/:url 路由。
                Ok(match page {
                    Some(page) if page.status == aries_core::pages::PageStatus::Published => {
                        Some(format!("/custom/{}", page.slug))
                    }
                    _ => None,
                })
            }
            None => Ok(None),
        },
        NavigationTargetType::Category => match item.target_id {
            Some(category_id) => {
                let category = state.content.find_category(category_id).await?;
                Ok(category.map(|category| format!("/categories/{}", category.slug)))
            }
            None => Ok(None),
        },
    }
}

/// 构建公开节点：href 解析失败的非 url 节点返回 None（调用方连同子树剔除）。
/// 菜单最多两级，子节点不再有 children，无需递归。
async fn to_public_node(
    state: &AppState,
    item: &NavigationItem,
    children: Vec<PublicNavigationNode>,
) -> Result<Option<PublicNavigationNode>, ApiError> {
    let Some(href) = resolve_href(state, item).await? else {
        return Ok(None);
    };
    Ok(Some(PublicNavigationNode {
        label: item.label.clone(),
        target_type: item.target_type.as_str().to_owned(),
        target_id: item.target_id,
        url: item.url.clone(),
        href: Some(href),
        open_in_new_tab: item.open_in_new_tab,
        children,
    }))
}

/// 公开导航两级树。
#[utoipa::path(
    get,
    path = "/api/public/navigation",
    tag = "Public Navigation",
    operation_id = "listPublicNavigation",
    summary = "获取公开导航两级树",
    description = "匿名可访问；只返回 `visible = true` 的节点，组织为两级树（一级节点的 `children` 为其子菜单）。隐藏节点不出现在响应中。",
    responses(
        (status = 200, description = "公开导航两级树", body = [PublicNavigationNode]),
    )
)]
async fn list_navigation(State(state): State<AppState>) -> Result<Response, ApiError> {
    // list_visible 仅返回 visible = true 的项，隐藏菜单不出现在公开响应中。
    let items = state.navigation.list_visible().await?;
    let mut roots: Vec<PublicNavigationNode> = Vec::new();
    for item in items.iter().filter(|item| item.parent_id.is_none()) {
        let mut children = Vec::new();
        for child in items
            .iter()
            .filter(|child| child.parent_id == Some(item.id))
        {
            if let Some(node) = to_public_node(&state, child, Vec::new()).await? {
                children.push(node);
            }
        }
        // 死链接节点连同已解析的子树一并剔除。
        if let Some(node) = to_public_node(&state, item, children).await? {
            roots.push(node);
        }
    }
    Ok(json_with_cache(&roots, CACHE_AGGREGATE))
}
