//! 共享 SSRF 防护模块：供媒体远程抓取、友链探活、朋友圈 RSS 拉取与 Webhook 投递统一复用。
//! 规则：仅允许 http/https，逐跳解析 DNS 并拒绝内网/环回/链路本地/元数据/多播/未指定地址，限制重定向次数。
use std::net::IpAddr;
use std::time::Duration;

/// 默认最大重定向次数。
pub const MAX_REDIRECTS: usize = 5;

/// SSRF 校验错误。
#[derive(Debug, thiserror::Error)]
pub enum NetGuardError {
    #[error("invalid url")]
    InvalidUrl,
    #[error("url scheme must be http or https")]
    UnsupportedScheme,
    #[error("target host resolves to a forbidden address")]
    ForbiddenHost,
    #[error("too many redirects")]
    TooManyRedirects,
    #[error("request failed: {0}")]
    Request(String),
    #[error("response body too large")]
    BodyTooLarge,
}

/// 判断 IP 是否位于禁止访问的私有/环回/链路本地/保留段。
pub fn is_forbidden_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let octets = v4.octets();
            v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_broadcast()
                || v4.is_documentation()
                || v4.is_unspecified()
                || v4.is_multicast()
                // 运营商 NAT 100.64.0.0/10 与云元数据 169.254.169.254 已包含于 link_local/下方判断
                || (octets[0] == 100 && (64..=127).contains(&octets[1]))
        }
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_forbidden_ip(IpAddr::V4(mapped));
            }
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                // Unique Local fc00::/7 与 Link-Local fe80::/10
                || (v6.segments()[0] & 0xfe00) == 0xfc00
                || (v6.segments()[0] & 0xffc0) == 0xfe80
        }
    }
}

/// 校验 URL 合法性并对 Host 做 DNS 解析与内网段拦截。
pub async fn validate_outbound_url(raw: &str) -> Result<reqwest::Url, NetGuardError> {
    let url = reqwest::Url::parse(raw.trim()).map_err(|_| NetGuardError::InvalidUrl)?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(NetGuardError::UnsupportedScheme);
    }
    let host = url.host_str().ok_or(NetGuardError::InvalidUrl)?;
    if host.eq_ignore_ascii_case("localhost") || host.ends_with(".localhost") {
        return Err(NetGuardError::ForbiddenHost);
    }
    if let Ok(ip) = host.trim_matches(['[', ']']).parse::<IpAddr>() {
        if is_forbidden_ip(ip) {
            return Err(NetGuardError::ForbiddenHost);
        }
        return Ok(url);
    }
    let port = url.port_or_known_default().unwrap_or(80);
    let addrs = tokio::net::lookup_host((host, port))
        .await
        .map_err(|e| NetGuardError::Request(format!("dns lookup failed: {e}")))?;
    let mut found = false;
    for addr in addrs {
        found = true;
        if is_forbidden_ip(addr.ip()) {
            return Err(NetGuardError::ForbiddenHost);
        }
    }
    if !found {
        return Err(NetGuardError::ForbiddenHost);
    }
    Ok(url)
}

/// 安全构建禁用自动重定向的 HTTP Client。
pub fn safe_http_client(timeout: Duration) -> Result<reqwest::Client, NetGuardError> {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(timeout)
        .user_agent("AriesNextBot/1.0")
        .build()
        .map_err(|e| NetGuardError::Request(e.to_string()))
}

/// 安全 GET 抓取远端文本/字节，逐跳校验重定向并限制最大体积。
pub async fn fetch_bytes_safe(
    raw_url: &str,
    timeout: Duration,
    max_bytes: usize,
) -> Result<(u16, Vec<u8>), NetGuardError> {
    let client = safe_http_client(timeout)?;
    let mut current = validate_outbound_url(raw_url).await?;
    for _ in 0..=MAX_REDIRECTS {
        let response = client
            .get(current.clone())
            .send()
            .await
            .map_err(|e| NetGuardError::Request(e.to_string()))?;
        let status = response.status();
        if status.is_redirection() {
            let location = response
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or(NetGuardError::InvalidUrl)?;
            let next = current
                .join(location)
                .map_err(|_| NetGuardError::InvalidUrl)?;
            current = validate_outbound_url(next.as_str()).await?;
            continue;
        }
        if let Some(len) = response.content_length()
            && len as usize > max_bytes
        {
            return Err(NetGuardError::BodyTooLarge);
        }
        let mut buf = Vec::new();
        let mut resp = response;
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| NetGuardError::Request(e.to_string()))?
        {
            if buf.len() + chunk.len() > max_bytes {
                return Err(NetGuardError::BodyTooLarge);
            }
            buf.extend_from_slice(&chunk);
        }
        return Ok((status.as_u16(), buf));
    }
    Err(NetGuardError::TooManyRedirects)
}

/// 安全探活：先尝试 HEAD，若遇到 405/403 等则回退轻量 GET（不拉完整正文）。
pub async fn probe_url_health(raw_url: &str, timeout: Duration) -> Result<u16, NetGuardError> {
    let client = safe_http_client(timeout)?;
    let mut current = validate_outbound_url(raw_url).await?;
    for _ in 0..=MAX_REDIRECTS {
        let response = client
            .head(current.clone())
            .send()
            .await
            .map_err(|e| NetGuardError::Request(e.to_string()))?;
        let status = response.status();
        if status.is_redirection() {
            let location = response
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or(NetGuardError::InvalidUrl)?;
            let next = current
                .join(location)
                .map_err(|_| NetGuardError::InvalidUrl)?;
            current = validate_outbound_url(next.as_str()).await?;
            continue;
        }
        if status.as_u16() == 405 || status.as_u16() == 403 || status.as_u16() == 400 {
            let get_resp = client
                .get(current)
                .send()
                .await
                .map_err(|e| NetGuardError::Request(e.to_string()))?;
            return Ok(get_resp.status().as_u16());
        }
        return Ok(status.as_u16());
    }
    Err(NetGuardError::TooManyRedirects)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forbidden_ip_blocks_private_and_loopback() {
        assert!(is_forbidden_ip("127.0.0.1".parse().unwrap()));
        assert!(is_forbidden_ip("10.0.0.1".parse().unwrap()));
        assert!(is_forbidden_ip("192.168.1.1".parse().unwrap()));
        assert!(is_forbidden_ip("169.254.169.254".parse().unwrap()));
        assert!(is_forbidden_ip("100.64.0.1".parse().unwrap()));
        assert!(is_forbidden_ip("::1".parse().unwrap()));
        assert!(is_forbidden_ip("fc00::1".parse().unwrap()));
        assert!(is_forbidden_ip("fe80::1".parse().unwrap()));
        assert!(!is_forbidden_ip("93.184.216.34".parse().unwrap()));
    }
}
