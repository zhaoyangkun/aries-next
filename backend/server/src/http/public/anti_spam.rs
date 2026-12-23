//! 公开表单轻量反垃圾预筛：读取 IntegrationSettings、蜜罐字段、最短填写耗时、关键词/域名黑名单与链接数上限。
//! 规则在调用 Captcha/Markdown 渲染/AI 审核之前执行，尽量在低成本阶段拦截明显灌水。

use aries_core::settings::{IntegrationSettings, SettingGroup};

use crate::http::error::ApiError;
use crate::state::AppState;

/// 读取 `integrations` 分组设置（fail-closed：读取或解析失败时返回 500，防止安全校验被静默绕过）。
pub async fn load_integration_settings(state: &AppState) -> Result<IntegrationSettings, ApiError> {
    let record = state
        .settings
        .get_group(SettingGroup::Integrations)
        .await
        .map_err(|error| {
            tracing::warn!(error = %error, "failed to load integrations settings");
            ApiError::internal()
        })?;
    serde_json::from_value(record.payload).map_err(|error| {
        tracing::warn!(error = %error, "integrations settings payload is invalid");
        ApiError::internal()
    })
}

/// 隐藏蜜罐字段是否触发（仅启用且 trim 后非空时触发；缺省或空串放行以兼容无该字段的合法客户端）。
pub fn is_honeypot_triggered(settings: &IntegrationSettings, value: Option<&str>) -> bool {
    settings.honeypot_enabled && value.is_some_and(|raw| !raw.trim().is_empty())
}

/// 表单最短填写耗时校验；`min_submit_seconds == 0` 时直接放行。
/// 允许最多 60 秒的客户端时钟超前以防误伤正常访客。
pub fn check_min_submit_seconds(
    settings: &IntegrationSettings,
    form_rendered_at: Option<i64>,
    now_unix_secs: i64,
) -> Result<(), ApiError> {
    if settings.min_submit_seconds == 0 {
        return Ok(());
    }
    let Some(rendered_at) = form_rendered_at else {
        return Err(ApiError::bad_request(
            "SUBMIT_TOO_FAST",
            "Submission was too fast, please wait and retry",
        ));
    };
    if rendered_at > now_unix_secs.saturating_add(60)
        || now_unix_secs.saturating_sub(rendered_at) < i64::from(settings.min_submit_seconds)
    {
        return Err(ApiError::bad_request(
            "SUBMIT_TOO_FAST",
            "Submission was too fast, please wait and retry",
        ));
    }
    Ok(())
}

/// 执行关键词黑名单、域名黑名单与可选链接数上限校验。
/// - `text_fields`：会执行关键词匹配，并提取内嵌 `http(s)://` URL 检查域名黑名单。
/// - `urls`：独立 URL 字段（如个人主页、友链地址、RSS 地址），同时参与关键词与域名黑名单检查。
/// - `emails`：邮箱字段，提取 `@` 后域名参与域名黑名单检查。
/// - `markdown_for_link_count`：若提供且配置了 `comment_max_links`，限制其中 `http(s)://` 链接出现次数。
pub fn check_spam_rules(
    settings: &IntegrationSettings,
    text_fields: &[&str],
    urls: &[&str],
    emails: &[&str],
    markdown_for_link_count: Option<&str>,
) -> Result<(), ApiError> {
    if let Some(limit) = settings.comment_max_links
        && let Some(content) = markdown_for_link_count
        && count_http_links(content) > limit as usize
    {
        return Err(ApiError::bad_request(
            "CONTENT_REJECTED",
            "Comment contains too many links",
        ));
    }

    if !settings.spam_keywords.is_empty() {
        let lower_keywords: Vec<String> = settings
            .spam_keywords
            .iter()
            .map(|k| k.trim().to_lowercase())
            .filter(|k| !k.is_empty())
            .collect();
        for field in text_fields.iter().chain(urls.iter()) {
            let lower_field = field.to_lowercase();
            if lower_keywords.iter().any(|kw| lower_field.contains(kw)) {
                return Err(ApiError::bad_request(
                    "CONTENT_REJECTED",
                    "Submission rejected by anti-spam rules",
                ));
            }
        }
    }

    if !settings.spam_domains.is_empty() {
        let blocked_domains: Vec<String> = settings
            .spam_domains
            .iter()
            .map(|d| normalize_domain(d))
            .filter(|d| !d.is_empty())
            .collect();

        let mut hosts: Vec<String> = Vec::new();
        for raw_url in urls {
            if let Some(host) = extract_url_host(raw_url) {
                hosts.push(host);
            }
        }
        for field in text_fields {
            for embedded in extract_embedded_urls(field) {
                if let Some(host) = extract_url_host(embedded) {
                    hosts.push(host);
                }
            }
        }
        for email in emails {
            if let Some((_, domain)) = email.trim().split_once('@') {
                let normalized = normalize_domain(domain);
                if !normalized.is_empty() {
                    hosts.push(normalized);
                }
            }
        }

        if hosts.iter().any(|host| {
            blocked_domains
                .iter()
                .any(|blocked| domain_matches(host, blocked))
        }) {
            return Err(ApiError::bad_request(
                "CONTENT_REJECTED",
                "Submission rejected by anti-spam rules",
            ));
        }
    }

    Ok(())
}

/// 统计文本中 `http://` 与 `https://` 的出现次数（不区分大小写）。
fn count_http_links(text: &str) -> usize {
    let lower = text.to_ascii_lowercase();
    lower.matches("http://").count() + lower.matches("https://").count()
}

/// 提取文本中以 `http://` 或 `https://` 开头的链接片段（遇空白或常见闭合定界符截断）。
fn extract_embedded_urls(text: &str) -> Vec<&str> {
    let lower = text.to_ascii_lowercase();
    let mut urls = Vec::new();
    let mut offset = 0;
    while offset < lower.len() {
        let rest = &lower[offset..];
        let next = rest
            .find("https://")
            .into_iter()
            .chain(rest.find("http://"))
            .min();
        let Some(rel) = next else {
            break;
        };
        let start = offset + rel;
        let tail = &text[start..];
        let end_rel = tail
            .find(|ch: char| {
                ch.is_whitespace() || matches!(ch, ')' | ']' | '>' | '"' | '\'' | ',' | ';')
            })
            .unwrap_or(tail.len());
        urls.push(&text[start..start + end_rel]);
        offset = start + end_rel.max(1);
    }
    urls
}

/// 提取 URL 的规范化主机名（去端口、去 userinfo、去末尾点、转小写）。
fn extract_url_host(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    let rest = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, hp)| hp);
    let host = if let Some(after_open) = host_port.strip_prefix('[') {
        after_open.split(']').next()?
    } else {
        host_port.split(':').next()?
    };
    let normalized = normalize_domain(host);
    (!normalized.is_empty()).then_some(normalized)
}

/// 规范化域名规则：去空白、转小写、剥离通配符前缀（`*.` / `.`）与尾随点。
fn normalize_domain(raw: &str) -> String {
    raw.trim()
        .to_ascii_lowercase()
        .trim_start_matches("*.")
        .trim_start_matches('.')
        .trim_end_matches('.')
        .to_owned()
}

/// 判断 `host` 是否等于 `blocked` 或为其子域名（避免 `notspam.com` 误匹配 `spam.com`）。
fn domain_matches(host: &str, blocked: &str) -> bool {
    host == blocked
        || (host.len() > blocked.len()
            && host.ends_with(blocked)
            && host.as_bytes()[host.len() - blocked.len() - 1] == b'.')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn honeypot_triggers_only_when_enabled_and_non_empty() {
        let enabled = IntegrationSettings::default();
        assert!(!is_honeypot_triggered(&enabled, None));
        assert!(!is_honeypot_triggered(&enabled, Some("   ")));
        assert!(is_honeypot_triggered(&enabled, Some("bot-value")));

        let disabled = IntegrationSettings {
            honeypot_enabled: false,
            ..IntegrationSettings::default()
        };
        assert!(!is_honeypot_triggered(&disabled, Some("bot-value")));
    }

    #[test]
    fn min_submit_seconds_checks_elapsed_and_clock_skew() {
        let off = IntegrationSettings::default();
        assert!(check_min_submit_seconds(&off, None, 1_000).is_ok());

        let settings = IntegrationSettings {
            min_submit_seconds: 3,
            ..IntegrationSettings::default()
        };
        assert!(check_min_submit_seconds(&settings, None, 1_000).is_err());
        assert!(check_min_submit_seconds(&settings, Some(998), 1_000).is_err());
        assert!(check_min_submit_seconds(&settings, Some(1_100), 1_000).is_err());
        assert!(check_min_submit_seconds(&settings, Some(997), 1_000).is_ok());
        assert!(check_min_submit_seconds(&settings, Some(1_010), 1_000).is_err());
    }

    #[test]
    fn spam_rules_match_keywords_domains_and_link_limits() {
        let settings = IntegrationSettings {
            comment_max_links: Some(1),
            spam_keywords: vec!["Casino".to_owned()],
            spam_domains: vec!["*.spam.example".to_owned()],
            ..IntegrationSettings::default()
        };

        // 正常内容与不相关子串域名放行（notspam.example 不得误命中 spam.example）。
        assert!(
            check_spam_rules(
                &settings,
                &["你好，写得很好"],
                &["https://notspam.example"],
                &["reader@good.example"],
                Some("参考 https://good.example"),
            )
            .is_ok()
        );

        // 关键词（忽略大小写）。
        assert!(check_spam_rules(&settings, &["best online casino"], &[], &[], None).is_err());

        // 域名（URL 字段、正文内嵌 URL、邮箱域名）。
        assert!(
            check_spam_rules(
                &settings,
                &[],
                &["https://sub.spam.example:8443/x"],
                &[],
                None
            )
            .is_err()
        );
        assert!(
            check_spam_rules(
                &settings,
                &["看这里 (https://spam.example/promo)"],
                &[],
                &[],
                None,
            )
            .is_err()
        );
        assert!(check_spam_rules(&settings, &[], &[], &["bot@a.spam.example"], None).is_err());

        // 链接数量上限。
        assert!(
            check_spam_rules(
                &settings,
                &[],
                &[],
                &[],
                Some("https://a.example 和 http://b.example"),
            )
            .is_err()
        );
    }
}
