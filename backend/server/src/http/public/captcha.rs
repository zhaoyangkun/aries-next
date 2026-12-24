//! Public Captcha 端点：自托管 Altcha PoW 挑战下发，以及 Turnstile / Altcha 统一服务端校验。
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use aries_core::settings::{CaptchaProvider, IntegrationSettings};
use axum::{Router, extract::State, http::HeaderMap, response::Response, routing::get};
use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::http::error::ApiError;
use crate::state::AppState;

use super::{CACHE_NO_STORE, ClientPeer, json_with_cache, rate_limit_ip};

type HmacSha256 = Hmac<Sha256>;

const ALTCHA_MAX_NUMBER: u64 = 50_000;
const ALTCHA_TTL_SECS: i64 = 300;
const CHALLENGE_RATE_LIMIT: usize = 30;
const CHALLENGE_RATE_WINDOW: Duration = Duration::from_secs(60);
const MAX_USED_CHALLENGES: usize = 10_000;

/// 进程内一次性防重放表（challenge -> 过期 unix 秒）：淘汰过期项而非整体清空，防止重放窗口被放大。
fn used_challenges() -> &'static Mutex<HashMap<String, i64>> {
    static USED: OnceLock<Mutex<HashMap<String, i64>>> = OnceLock::new();
    USED.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 复用 Turnstile 验签 HTTP 客户端，避免每次请求新建 TLS 连接池。
fn turnstile_http_client() -> Result<&'static reqwest::Client, ApiError> {
    static CLIENT: OnceLock<Option<reqwest::Client>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .timeout(Duration::from_secs(5))
                .build()
                .ok()
        })
        .as_ref()
        .ok_or_else(ApiError::internal)
}

pub fn router() -> Router<AppState> {
    Router::new().route("/captcha/challenge", get(get_altcha_challenge))
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct AltchaChallengeResponse {
    pub algorithm: String,
    pub challenge: String,
    pub maxnumber: u64,
    pub salt: String,
    pub signature: String,
}

#[derive(Debug, Deserialize)]
struct AltchaPayload {
    algorithm: String,
    challenge: String,
    number: u64,
    salt: String,
    signature: String,
}

pub(super) fn sign_with_secret(secret: &str, message: &str) -> String {
    let mut mac =
        HmacSha256::new_from_slice(secret.as_bytes()).expect("HMAC accepts keys of any length");
    mac.update(message.as_bytes());
    mac.finalize()
        .into_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn sign_challenge(secret: &str, challenge: &str) -> String {
    sign_with_secret(secret, challenge)
}

/// 在进程内一次性防重放表中记录并拒绝重复 Token/挑战（优先淘汰过期条目）。
pub(super) fn consume_one_time_token(
    key: String,
    expires_at: i64,
    now_unix_secs: i64,
) -> Result<(), ApiError> {
    let mut used = used_challenges().lock().unwrap_or_else(|e| e.into_inner());
    insert_one_time_token(&mut used, key, expires_at, now_unix_secs)
}

fn insert_one_time_token(
    used: &mut HashMap<String, i64>,
    key: String,
    expires_at: i64,
    now_unix_secs: i64,
) -> Result<(), ApiError> {
    // 优先回收已过期挑战；若仍达上限，仅淘汰最早过期条目，避免清空导致活跃挑战可被重放。
    used.retain(|_, &mut exp| exp >= now_unix_secs);
    if used.contains_key(&key) {
        return Err(ApiError::bad_request(
            "CAPTCHA_REUSED",
            "Captcha challenge already used",
        ));
    }
    if used.len() >= MAX_USED_CHALLENGES
        && let Some(oldest_key) = used
            .iter()
            .min_by_key(|(_, exp)| *exp)
            .map(|(k, _)| k.clone())
    {
        used.remove(&oldest_key);
    }
    used.insert(key, expires_at);
    Ok(())
}

fn sha256_hex(input: &str) -> String {
    Sha256::digest(input.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// 下发自托管 Altcha PoW 挑战（无需第三方服务或 Cookie）。
#[utoipa::path(
    get,
    path = "/api/public/captcha/challenge",
    tag = "Public Site",
    operation_id = "getAltchaChallenge",
    summary = "获取自托管 Altcha PoW 挑战",
    responses(
        (status = 200, description = "挑战参数", body = AltchaChallengeResponse),
        (status = 429, description = "请求过于频繁", body = crate::openapi::ErrorResponse),
    )
)]
async fn get_altcha_challenge(
    State(state): State<AppState>,
    peer: Option<ClientPeer>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let key = format!("captcha|{}", rate_limit_ip(&headers, peer.as_ref()));
    let decision = state
        .rate_limiter
        .check(&key, CHALLENGE_RATE_LIMIT, CHALLENGE_RATE_WINDOW);
    if !decision.allowed() {
        return Err(ApiError::rate_limited_retry_after(decision.retry_after()));
    }
    let mut rng_bytes = [0u8; 16];
    getrandom::fill(&mut rng_bytes).map_err(|_| ApiError::internal())?;
    let rand_hex: String = rng_bytes.iter().map(|b| format!("{b:02x}")).collect();
    let number = (u64::from_le_bytes(rng_bytes[..8].try_into().unwrap_or([0; 8]))
        % ALTCHA_MAX_NUMBER)
        .max(1);
    let expires = time::OffsetDateTime::now_utc().unix_timestamp() + ALTCHA_TTL_SECS;
    let salt = format!("{rand_hex}?expires={expires}");
    let challenge = sha256_hex(&format!("{salt}{number}"));
    let signature = sign_challenge(&state.config.bootstrap_secret, &challenge);

    Ok(json_with_cache(
        &AltchaChallengeResponse {
            algorithm: "SHA-256".to_owned(),
            challenge,
            maxnumber: ALTCHA_MAX_NUMBER,
            salt,
            signature,
        },
        CACHE_NO_STORE,
    ))
}

/// 统一校验指定作用域的人机验证；配置读取失败采用 fail-closed 返回 500。
pub async fn verify_captcha_if_required(
    state: &AppState,
    scope: &str,
    token: Option<&str>,
    remote_ip: Option<&str>,
) -> Result<(), ApiError> {
    let settings = super::anti_spam::load_integration_settings(state).await?;
    verify_captcha_with_settings(
        &state.config.bootstrap_secret,
        &settings,
        scope,
        token,
        remote_ip,
    )
    .await
}

/// 复用已加载的 `IntegrationSettings` 校验人机验证；未开启对应作用域时直接放行。
pub async fn verify_captcha_with_settings(
    secret: &str,
    settings: &IntegrationSettings,
    scope: &str,
    token: Option<&str>,
    remote_ip: Option<&str>,
) -> Result<(), ApiError> {
    if !settings.requires_captcha(scope) {
        return Ok(());
    }
    let raw = token
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ApiError::bad_request("CAPTCHA_REQUIRED", "Captcha verification is required")
        })?;

    match settings.captcha_provider {
        Some(CaptchaProvider::Altcha) => verify_altcha(secret, raw),
        Some(CaptchaProvider::Slider) => {
            super::captcha_slider::verify_slider_token(secret, scope, raw)
        }
        Some(CaptchaProvider::Turnstile) => {
            let turnstile_secret = settings
                .turnstile_secret_key
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(ApiError::internal)?;
            verify_turnstile(turnstile_secret, raw, remote_ip).await
        }
        _ => Ok(()),
    }
}

fn verify_altcha(secret: &str, encoded: &str) -> Result<(), ApiError> {
    let now = time::OffsetDateTime::now_utc().unix_timestamp();
    let mut guard = used_challenges().lock().unwrap_or_else(|e| e.into_inner());
    verify_altcha_with_store(secret, encoded, now, &mut guard)
}

fn verify_altcha_with_store(
    secret: &str,
    encoded: &str,
    now_unix_secs: i64,
    used: &mut HashMap<String, i64>,
) -> Result<(), ApiError> {
    use base64::{Engine as _, engine::general_purpose::STANDARD};

    let decoded = STANDARD
        .decode(encoded.as_bytes())
        .map_err(|_| ApiError::bad_request("CAPTCHA_INVALID", "Invalid captcha payload"))?;
    let payload: AltchaPayload = serde_json::from_slice(&decoded)
        .map_err(|_| ApiError::bad_request("CAPTCHA_INVALID", "Invalid captcha payload"))?;
    if payload.algorithm != "SHA-256" || payload.number > ALTCHA_MAX_NUMBER {
        return Err(ApiError::bad_request(
            "CAPTCHA_INVALID",
            "Invalid captcha parameters",
        ));
    }
    let expected_sig = sign_challenge(secret, &payload.challenge);
    if !crate::security::secrets_equal(&payload.signature, &expected_sig) {
        return Err(ApiError::bad_request(
            "CAPTCHA_INVALID",
            "Invalid captcha signature",
        ));
    }
    let expires_at = payload
        .salt
        .split("?expires=")
        .nth(1)
        .and_then(|s| s.parse::<i64>().ok())
        .ok_or_else(|| ApiError::bad_request("CAPTCHA_INVALID", "Invalid captcha expiration"))?;
    if expires_at < now_unix_secs {
        return Err(ApiError::bad_request(
            "CAPTCHA_EXPIRED",
            "Captcha challenge expired",
        ));
    }
    let computed = sha256_hex(&format!("{}{}", payload.salt, payload.number));
    if !crate::security::secrets_equal(&computed, &payload.challenge) {
        return Err(ApiError::bad_request(
            "CAPTCHA_INVALID",
            "Captcha verification failed",
        ));
    }
    insert_one_time_token(used, payload.challenge, expires_at, now_unix_secs)
}

async fn verify_turnstile(
    secret: &str,
    token: &str,
    remote_ip: Option<&str>,
) -> Result<(), ApiError> {
    let client = turnstile_http_client()?;
    let mut form = vec![("secret", secret), ("response", token)];
    if let Some(ip) = remote_ip.filter(|ip| !ip.is_empty() && *ip != "unknown") {
        form.push(("remoteip", ip));
    }
    let resp = client
        .post("https://challenges.cloudflare.com/turnstile/v0/siteverify")
        .form(&form)
        .send()
        .await
        .map_err(|_| ApiError::bad_request("CAPTCHA_FAILED", "Captcha service unavailable"))?;
    let body: serde_json::Value = resp
        .json()
        .await
        .map_err(|_| ApiError::bad_request("CAPTCHA_FAILED", "Invalid captcha response"))?;
    if body.get("success").and_then(|v| v.as_bool()) == Some(true) {
        Ok(())
    } else {
        Err(ApiError::bad_request(
            "CAPTCHA_INVALID",
            "Captcha verification failed",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{Engine as _, engine::general_purpose::STANDARD};

    fn make_encoded_solution(
        secret: &str,
        expires_at: i64,
        number: u64,
        salt_prefix: &str,
    ) -> String {
        let salt = format!("{salt_prefix}?expires={expires_at}");
        let challenge = sha256_hex(&format!("{salt}{number}"));
        let signature = sign_challenge(secret, &challenge);
        let json = serde_json::json!({
            "algorithm": "SHA-256",
            "challenge": challenge,
            "number": number,
            "salt": salt,
            "signature": signature,
        });
        STANDARD.encode(json.to_string().as_bytes())
    }

    #[test]
    fn altcha_accepts_valid_once_and_rejects_replay_and_expiry() {
        let secret = "test-secret-key-long-enough";
        let now = 1_700_000_000;
        let mut used = HashMap::new();
        let token = make_encoded_solution(secret, now + 120, 42, "abc123");

        assert!(verify_altcha_with_store(secret, &token, now, &mut used).is_ok());
        // 第二次复用应报 CAPTCHA_REUSED。
        assert!(verify_altcha_with_store(secret, &token, now, &mut used).is_err());

        // 过期挑战拒绝。
        let expired = make_encoded_solution(secret, now - 1, 7, "exp123");
        assert!(verify_altcha_with_store(secret, &expired, now, &mut used).is_err());

        // 篡改签名拒绝。
        let wrong_sig = make_encoded_solution("other-secret", now + 120, 9, "bad123");
        assert!(verify_altcha_with_store(secret, &wrong_sig, now, &mut used).is_err());
    }

    #[test]
    fn altcha_prunes_expired_entries_without_clearing_active() {
        let secret = "test-secret-key-long-enough";
        let now = 1_700_000_000;
        let mut used = HashMap::new();
        used.insert("expired-challenge".to_owned(), now - 10);
        used.insert("active-challenge".to_owned(), now + 100);

        let token = make_encoded_solution(secret, now + 120, 5, "fresh");
        assert!(verify_altcha_with_store(secret, &token, now, &mut used).is_ok());
        assert!(!used.contains_key("expired-challenge"));
        assert!(used.contains_key("active-challenge"));
    }
}
