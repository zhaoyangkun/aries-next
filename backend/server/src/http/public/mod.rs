//! Public 匿名只读端点：文章、分类、标签、归档、搜索与站点信息。
//! 不挂 `enforce_origin`，不要求 Session；缓存策略见各处理器上的 Cache-Control 约定。

pub mod anti_spam;
pub mod articles;
pub mod captcha;
pub mod captcha_slider;
pub mod comments;
pub mod extended;
pub mod homepage;
pub mod series;
pub mod site;
pub mod subscriptions;
pub mod taxonomy;

use std::net::{IpAddr, SocketAddr};

use axum::{
    Json, Router,
    extract::{ConnectInfo, OptionalFromRequestParts},
    http::{HeaderMap, header, request::Parts},
    response::{IntoResponse, Response},
};
use serde::Serialize;

use crate::http::error::ApiError;
use crate::state::AppState;

/// 越界分页守卫：page > 1 且当前页结果为空时返回 404，阻止爬虫沿 `?page=N` 生成无限重复 URL。
/// page=1 的空结果（如无搜索结果、目标下暂无评论）保持 200。
pub fn reject_out_of_range_page(page: u32, item_count: usize) -> Result<(), ApiError> {
    if page > 1 && item_count == 0 {
        return Err(ApiError::not_found(
            "PAGE_OUT_OF_RANGE",
            "Page is out of range",
        ));
    }
    Ok(())
}

/// 聚合类端点（site/categories/tags/archives）：短缓存 + 后台回源。
pub const CACHE_AGGREGATE: &str = "public, max-age=60, stale-while-revalidate=300";
/// 普通文章详情：可公共缓存。
pub const CACHE_ARTICLE: &str = "public, max-age=60";
/// 密码文章与写端点（access/views）：禁止任何缓存。
pub const CACHE_NO_STORE: &str = "no-store";

/// 装配全部公开匿名路由（挂载在 `/api/public` 下；不经 `enforce_origin` 中间件）。
pub fn router() -> Router<AppState> {
    Router::new()
        .merge(articles::router())
        .merge(site::router())
        .merge(taxonomy::router())
        .merge(extended::router())
        .merge(comments::router())
        .merge(series::router())
        .merge(homepage::router())
        .merge(captcha::router())
        .merge(captcha_slider::router())
        .merge(subscriptions::router())
}

/// 带 Cache-Control 的 JSON 响应；公开端点必须显式声明缓存策略。
pub fn json_with_cache<T: Serialize>(body: &T, cache_control: &'static str) -> Response {
    ([(header::CACHE_CONTROL, cache_control)], Json(body)).into_response()
}

/// 连接对端地址：由 `into_make_service_with_connect_info` 注入请求扩展；
/// oneshot 集成测试无该扩展时退化为 `None`。
pub(crate) struct ClientPeer(pub Option<SocketAddr>);

impl<S: Send + Sync> OptionalFromRequestParts<S> for ClientPeer {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(
        parts: &mut Parts,
        _state: &S,
    ) -> Result<Option<Self>, Self::Rejection> {
        Ok(Some(Self(
            parts
                .extensions
                .get::<ConnectInfo<SocketAddr>>()
                .map(|info| info.0),
        )))
    }
}

/// 判断连接对端是否为可信内网/本机反向代理（Docker Caddy / Vite / Nitro 代理）。
/// 公网直连来源不信任其自带的 `X-Forwarded-For` / `X-Real-IP`，防止客户端伪造 IP 绕过限流。
fn is_trusted_proxy_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6.is_unique_local()
                || v6.is_unicast_link_local()
                || v6
                    .to_ipv4_mapped()
                    .is_some_and(|v4| v4.is_loopback() || v4.is_private() || v4.is_link_local())
        }
    }
}

/// 客户端 IP：仅当连接来自可信本机/内网代理（或测试中无 `ConnectInfo`）时信任
/// `X-Forwarded-For` / `X-Real-IP`；公网直连直接使用对端 TCP IP，缺失时退化为 `"unknown"`。
/// 仅用于内存滑动窗口去重与限流，不持久化原始 IP。
pub fn client_ip(headers: &HeaderMap, peer: Option<SocketAddr>) -> String {
    let trust_forwarded = peer.is_none_or(|addr| is_trusted_proxy_ip(addr.ip()));
    if trust_forwarded
        && let Some(forwarded) = headers
            .get("x-forwarded-for")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.split(',').next())
            .map(str::trim)
            .filter(|value| !value.is_empty())
    {
        return forwarded.to_owned();
    }
    if trust_forwarded
        && let Some(real_ip) = headers
            .get("x-real-ip")
            .and_then(|value| value.to_str().ok())
            .map(str::trim)
            .filter(|value| !value.is_empty())
    {
        return real_ip.to_owned();
    }
    peer.map(|addr| addr.ip().to_string())
        .unwrap_or_else(|| "unknown".to_owned())
}

/// 限流维度 IP（不含 `User-Agent`）：防止攻击者通过轮换 UA 绕过全部公开端限流。
pub(crate) fn rate_limit_ip(headers: &HeaderMap, peer: Option<&ClientPeer>) -> String {
    client_ip(headers, peer.and_then(|p| p.0))
}

/// 客户端标识（含连接对端校验后的 IP + User-Agent）：仅用于点赞去重与隐私摘要，不用于防刷限流。
pub(crate) fn client_fingerprint_with_peer(
    headers: &HeaderMap,
    peer: Option<&ClientPeer>,
) -> String {
    let user_agent = headers
        .get(header::USER_AGENT)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    format!("{}|{user_agent}", rate_limit_ip(headers, peer))
}

/// 客户端标识（无 `ConnectInfo` 上下文时回退使用）。
pub fn client_fingerprint(headers: &HeaderMap) -> String {
    client_fingerprint_with_peer(headers, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn client_ip_ignores_forwarded_headers_from_direct_public_peer() {
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-for", HeaderValue::from_static("1.2.3.4"));
        headers.insert("x-real-ip", HeaderValue::from_static("5.6.7.8"));
        let public_peer: SocketAddr = "203.0.113.9:12345".parse().unwrap();

        assert_eq!(client_ip(&headers, Some(public_peer)), "203.0.113.9");
    }

    #[test]
    fn client_ip_trusts_forwarded_headers_from_proxy_peer_or_tests() {
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-forwarded-for",
            HeaderValue::from_static("198.51.100.7, 172.18.0.2"),
        );
        let proxy_peer: SocketAddr = "172.18.0.2:40000".parse().unwrap();

        assert_eq!(client_ip(&headers, Some(proxy_peer)), "198.51.100.7");
        assert_eq!(client_ip(&headers, None), "198.51.100.7");
    }

    #[test]
    fn rate_limit_ip_excludes_user_agent() {
        let mut h1 = HeaderMap::new();
        h1.insert("x-forwarded-for", HeaderValue::from_static("198.51.100.8"));
        h1.insert(header::USER_AGENT, HeaderValue::from_static("BotA/1.0"));
        let mut h2 = HeaderMap::new();
        h2.insert("x-forwarded-for", HeaderValue::from_static("198.51.100.8"));
        h2.insert(header::USER_AGENT, HeaderValue::from_static("BotB/2.0"));

        assert_eq!(rate_limit_ip(&h1, None), rate_limit_ip(&h2, None));
    }
}
