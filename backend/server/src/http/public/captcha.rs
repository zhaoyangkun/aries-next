//! Public Captcha 端点：自托管 Altcha PoW 挑战下发，以及 Turnstile / Altcha 统一服务端校验。
use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use aries_core::settings::{CaptchaProvider, IntegrationSettings, SettingGroup};
use axum::{Router, extract::State, http::HeaderMap, response::Response, routing::get};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::http::error::ApiError;
use crate::state::AppState;

use super::{CACHE_NO_STORE, client_fingerprint, json_with_cache};

type HmacSha256 = Hmac<Sha256>;

const ALTCHA_MAX_NUMBER: u64 = 50_000;
const ALTCHA_TTL_SECS: i64 = 300;
const CHALLENGE_RATE_LIMIT: usize = 30;
const CHALLENGE_RATE_WINDOW: Duration = Duration::from_secs(60);

/// 进程内一次性防重放集合（限制大小，超限清空防止内存增长）。
fn used_challenges() -> &'static Mutex<HashSet<String>> {
    static USED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    USED.get_or_init(|| Mutex::new(HashSet::new()))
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

fn sign_challenge(secret: &str, challenge: &str) -> String {
    let mut mac =
        HmacSha256::new_from_slice(secret.as_bytes()).expect("HMAC accepts keys of any length");
    mac.update(challenge.as_bytes());
    mac.finalize()
        .into_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn sha256_hex(input: &str) -> String {
    format!("{:x}", Sha256::digest(input.as_bytes()))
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
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let key = format!("captcha|{}", client_fingerprint(&headers));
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

/// 统一校验指定作用域的人机验证；未开启对应作用域时直接放行。
pub async fn verify_captcha_if_required(
    state: &AppState,
    scope: &str,
    token: Option<&str>,
) -> Result<(), ApiError> {
    let record = match state.settings.get_group(SettingGroup::Integrations).await {
        Ok(record) => record,
        Err(_) => return Ok(()),
    };
    let settings: IntegrationSettings = serde_json::from_value(record.payload).unwrap_or_default();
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
        Some(CaptchaProvider::Altcha) => verify_altcha(&state.config.bootstrap_secret, raw),
        Some(CaptchaProvider::Turnstile) => {
            let secret = settings
                .turnstile_secret_key
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(ApiError::internal)?;
            verify_turnstile(secret, raw).await
        }
        _ => Ok(()),
    }
}

fn verify_altcha(secret: &str, encoded: &str) -> Result<(), ApiError> {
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
    if let Some(exp_str) = payload.salt.split("?expires=").nth(1)
        && let Ok(exp) = exp_str.parse::<i64>()
        && exp < time::OffsetDateTime::now_utc().unix_timestamp()
    {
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
    let mut guard = used_challenges().lock().unwrap_or_else(|e| e.into_inner());
    if guard.len() > 10_000 {
        guard.clear();
    }
    if !guard.insert(payload.challenge) {
        return Err(ApiError::bad_request(
            "CAPTCHA_REUSED",
            "Captcha challenge already used",
        ));
    }
    Ok(())
}

async fn verify_turnstile(secret: &str, token: &str) -> Result<(), ApiError> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
        .map_err(|_| ApiError::internal())?;
    let resp = client
        .post("https://challenges.cloudflare.com/turnstile/v0/siteverify")
        .form(&[("secret", secret), ("response", token)])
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
