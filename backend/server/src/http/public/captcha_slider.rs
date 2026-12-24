//! 自托管随机滑块拼图验证码：后端动态生成带随机缺口的背景 PNG 与拼图 PNG，
//! 目标坐标仅驻留服务端内存且单次尝试即销毁；校验通过后签发绑定作用域的一次性 HMAC Token。

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use aries_core::settings::CAPTCHA_ALLOWED_SCOPES;
use axum::{
    Router,
    extract::{Query, State},
    http::HeaderMap,
    response::Response,
    routing::{get, post},
};
use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use image::{ImageEncoder, Rgb, RgbImage, Rgba, RgbaImage, codecs::png::PngEncoder};
use serde::{Deserialize, Serialize};

use crate::http::{error::ApiError, extract::ApiJson};
use crate::state::AppState;

use super::captcha::{consume_one_time_token, sign_with_secret};
use super::{CACHE_NO_STORE, ClientPeer, json_with_cache, rate_limit_ip};

const SLIDER_WIDTH: u32 = 300;
const SLIDER_HEIGHT: u32 = 150;
const PIECE_PAD: f32 = 2.0;
const PIECE_CORE: f32 = 40.0;
const TAB_RADIUS: f32 = 8.0;
const NOTCH_RADIUS: f32 = 7.0;
const PIECE_BOX_W: u32 = 52;
const PIECE_BOX_H: u32 = 52;
const PIECE_X_MIN: u32 = 82;
const PIECE_X_MAX: u32 = SLIDER_WIDTH - PIECE_BOX_W - 14;
const PIECE_Y_MIN: u32 = 12;
const PIECE_Y_MAX: u32 = SLIDER_HEIGHT - PIECE_BOX_H - 12;

const SLIDER_TTL_SECS: i64 = 180;
const SLIDER_TOKEN_PREFIX: &str = "slider.v1.";
const SLIDER_TOLERANCE_PX: f64 = 5.0;
const MIN_SERVER_ELAPSED_MS: i64 = 300;
const MIN_CLIENT_DURATION_MS: u32 = 180;
const MAX_CLIENT_DURATION_MS: u32 = 180_000;
const MIN_TRAIL_POINTS: usize = 4;
const MAX_TRAIL_POINTS: usize = 500;
const MAX_CHALLENGE_ID_LEN: usize = 64;
const MAX_PENDING_SLIDERS: usize = 5_000;

const SLIDER_RATE_LIMIT: usize = 30;
const SLIDER_RATE_WINDOW: Duration = Duration::from_secs(60);

/// 服务端待校验滑块挑战：目标缺口 `target_x` 永远不离开进程内存。
struct SliderChallenge {
    target_x: u32,
    scope: String,
    created_at_ms: i64,
    expires_at: i64,
}

/// 进程内待校验滑块挑战表（challenge_id -> 状态）：首次校验尝试即移除，防暴力穷举 `x`。
fn pending_sliders() -> &'static Mutex<HashMap<String, SliderChallenge>> {
    static PENDING: OnceLock<Mutex<HashMap<String, SliderChallenge>>> = OnceLock::new();
    PENDING.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 滑块拼图验证路由（挂载在 `/api/public` 下）。
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/captcha/slider", get(get_slider_challenge))
        .route("/captcha/slider/verify", post(verify_slider_challenge))
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
pub struct SliderChallengeQuery {
    /// 验证作用域：`comment` / `link_apply` / `article_unlock` / `search_ask`。
    pub scope: String,
}

/// 滑块挑战响应体：绝不包含目标缺口水平坐标 `target_x`。
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct SliderChallengeResponse {
    pub challenge_id: String,
    /// 带随机缺口的 300×150 背景 PNG（data URL）。
    pub background: String,
    /// 52×52 透明背景拼图 PNG（data URL），顶部对齐 `piece_y`。
    pub piece: String,
    pub canvas_width: u32,
    pub canvas_height: u32,
    pub piece_width: u32,
    pub piece_height: u32,
    /// 拼图垂直偏移像素（逻辑画布坐标系）。
    pub piece_y: u32,
    pub expires_at: i64,
}

/// 拖动轨迹采样点（逻辑画布像素 + 相对拖动起点的毫秒数）。
#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct SliderTrailPoint {
    pub x: f64,
    pub y: f64,
    pub t: u32,
}

/// 滑块校验请求体。
#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct SliderVerifyRequest {
    pub challenge_id: String,
    /// 拼图左上角相对逻辑画布左边缘的水平偏移像素。
    pub x: f64,
    /// 客户端记录的本次拖动耗时（毫秒）。
    pub duration_ms: u32,
    /// 拖动采样轨迹，用于阻断空轨迹与瞬移提交。
    pub trail: Vec<SliderTrailPoint>,
}

/// 滑块校验通过后签发的一次性作用域 Token（随业务表单 `captcha_token` 字段提交）。
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct SliderVerifyResponse {
    pub token: String,
    pub expires_at: i64,
}

#[derive(Debug, Serialize, Deserialize)]
struct SliderPassPayload {
    jti: String,
    scope: String,
    expires_at: i64,
}

/// 下发随机缺口滑块挑战（PNG 背景 + PNG 拼图，目标 X 仅存于服务端内存）。
#[utoipa::path(
    get,
    path = "/api/public/captcha/slider",
    tag = "Public Site",
    operation_id = "getSliderChallenge",
    summary = "获取自托管随机滑块拼图挑战",
    params(SliderChallengeQuery),
    responses(
        (status = 200, description = "滑块拼图挑战", body = SliderChallengeResponse),
        (status = 400, description = "作用域非法", body = crate::openapi::ErrorResponse),
        (status = 429, description = "请求过于频繁", body = crate::openapi::ErrorResponse),
    )
)]
async fn get_slider_challenge(
    State(state): State<AppState>,
    peer: Option<ClientPeer>,
    headers: HeaderMap,
    Query(query): Query<SliderChallengeQuery>,
) -> Result<Response, ApiError> {
    let scope = query.scope.trim();
    if !CAPTCHA_ALLOWED_SCOPES.contains(&scope) {
        return Err(ApiError::bad_request(
            "CAPTCHA_INVALID",
            "Invalid captcha scope",
        ));
    }
    let key = format!("captcha_slider|{}", rate_limit_ip(&headers, peer.as_ref()));
    let decision = state
        .rate_limiter
        .check(&key, SLIDER_RATE_LIMIT, SLIDER_RATE_WINDOW);
    if !decision.allowed() {
        return Err(ApiError::rate_limited_retry_after(decision.retry_after()));
    }

    let mut rng_bytes = [0u8; 24];
    getrandom::fill(&mut rng_bytes).map_err(|_| ApiError::internal())?;
    let challenge_id = hex_encode(&rng_bytes[..16]);
    let seed = u64::from_le_bytes(rng_bytes[16..24].try_into().unwrap_or([0; 8]));
    let x_span = PIECE_X_MAX - PIECE_X_MIN + 1;
    let y_span = PIECE_Y_MAX - PIECE_Y_MIN + 1;
    let target_x = PIECE_X_MIN + ((seed % u64::from(x_span)) as u32);
    let piece_y = PIECE_Y_MIN + (((seed >> 16) % u64::from(y_span)) as u32);

    // 图像渲染属于 CPU 密集任务，放到 blocking 线程池避免阻塞 Tokio worker。
    let (bg_png, piece_png) =
        tokio::task::spawn_blocking(move || render_slider_images(seed, target_x, piece_y))
            .await
            .map_err(|_| ApiError::internal())??;

    let now = time::OffsetDateTime::now_utc();
    let expires_at = now.unix_timestamp() + SLIDER_TTL_SECS;
    let created_at_ms = (now.unix_timestamp_nanos() / 1_000_000) as i64;

    {
        let mut store = pending_sliders().lock().unwrap_or_else(|e| e.into_inner());
        store_challenge(
            &mut store,
            challenge_id.clone(),
            SliderChallenge {
                target_x,
                scope: scope.to_owned(),
                created_at_ms,
                expires_at,
            },
            now.unix_timestamp(),
        );
    }

    Ok(json_with_cache(
        &SliderChallengeResponse {
            challenge_id,
            background: format!("data:image/png;base64,{}", STANDARD.encode(bg_png)),
            piece: format!("data:image/png;base64,{}", STANDARD.encode(piece_png)),
            canvas_width: SLIDER_WIDTH,
            canvas_height: SLIDER_HEIGHT,
            piece_width: PIECE_BOX_W,
            piece_height: PIECE_BOX_H,
            piece_y,
            expires_at,
        },
        CACHE_NO_STORE,
    ))
}

/// 校验滑块拖动位置、耗时与轨迹；单次尝试即销毁挑战，成功后签发作用域绑定的短期 Token。
#[utoipa::path(
    post,
    path = "/api/public/captcha/slider/verify",
    tag = "Public Site",
    operation_id = "verifySliderChallenge",
    summary = "校验随机滑块拼图并换取一次性 Token",
    request_body(content = SliderVerifyRequest, content_type = "application/json"),
    responses(
        (status = 200, description = "校验通过，返回一次性验证码 Token", body = SliderVerifyResponse),
        (status = 400, description = "校验失败或挑战已过期", body = crate::openapi::ErrorResponse),
        (status = 429, description = "请求过于频繁", body = crate::openapi::ErrorResponse),
    )
)]
async fn verify_slider_challenge(
    State(state): State<AppState>,
    peer: Option<ClientPeer>,
    headers: HeaderMap,
    ApiJson(req): ApiJson<SliderVerifyRequest>,
) -> Result<Response, ApiError> {
    let key = format!(
        "captcha_slider_verify|{}",
        rate_limit_ip(&headers, peer.as_ref())
    );
    let decision = state
        .rate_limiter
        .check(&key, SLIDER_RATE_LIMIT, SLIDER_RATE_WINDOW);
    if !decision.allowed() {
        return Err(ApiError::rate_limited_retry_after(decision.retry_after()));
    }

    let now = time::OffsetDateTime::now_utc();
    let now_secs = now.unix_timestamp();
    let now_ms = (now.unix_timestamp_nanos() / 1_000_000) as i64;

    let mut jti_bytes = [0u8; 16];
    getrandom::fill(&mut jti_bytes).map_err(|_| ApiError::internal())?;
    let jti = hex_encode(&jti_bytes);

    let (token, expires_at) = {
        let mut store = pending_sliders().lock().unwrap_or_else(|e| e.into_inner());
        verify_slider_attempt(
            &state.config.bootstrap_secret,
            &mut store,
            &req,
            now_secs,
            now_ms,
            jti,
        )?
    };

    Ok(json_with_cache(
        &SliderVerifyResponse { token, expires_at },
        CACHE_NO_STORE,
    ))
}

/// 校验业务表单提交的滑块 `captcha_token`：验证 HMAC 签名、过期时间、作用域绑定及一次性防重放。
pub fn verify_slider_token(
    secret: &str,
    expected_scope: &str,
    raw_token: &str,
) -> Result<(), ApiError> {
    let now = time::OffsetDateTime::now_utc().unix_timestamp();
    let body = raw_token
        .strip_prefix(SLIDER_TOKEN_PREFIX)
        .ok_or_else(|| ApiError::bad_request("CAPTCHA_INVALID", "Invalid slider token"))?;
    let (payload_b64, sig) = body
        .split_once('.')
        .ok_or_else(|| ApiError::bad_request("CAPTCHA_INVALID", "Invalid slider token"))?;
    let expected_sig = sign_with_secret(secret, payload_b64);
    if !crate::security::secrets_equal(sig, &expected_sig) {
        return Err(ApiError::bad_request(
            "CAPTCHA_INVALID",
            "Invalid slider token signature",
        ));
    }
    let decoded = URL_SAFE_NO_PAD
        .decode(payload_b64.as_bytes())
        .map_err(|_| ApiError::bad_request("CAPTCHA_INVALID", "Invalid slider token payload"))?;
    let payload: SliderPassPayload = serde_json::from_slice(&decoded)
        .map_err(|_| ApiError::bad_request("CAPTCHA_INVALID", "Invalid slider token payload"))?;
    if payload.expires_at < now {
        return Err(ApiError::bad_request(
            "CAPTCHA_EXPIRED",
            "Captcha verification expired",
        ));
    }
    if payload.scope != expected_scope {
        return Err(ApiError::bad_request(
            "CAPTCHA_INVALID",
            "Captcha scope mismatch",
        ));
    }
    // 复用统一防重放表，加前缀避免与 Altcha 挑战 key 碰撞。
    consume_one_time_token(format!("slider:{}", payload.jti), payload.expires_at, now)
}

fn store_challenge(
    store: &mut HashMap<String, SliderChallenge>,
    challenge_id: String,
    challenge: SliderChallenge,
    now_secs: i64,
) {
    store.retain(|_, ch| ch.expires_at >= now_secs);
    if store.len() >= MAX_PENDING_SLIDERS
        && let Some(oldest) = store
            .iter()
            .min_by_key(|(_, ch)| ch.expires_at)
            .map(|(k, _)| k.clone())
    {
        store.remove(&oldest);
    }
    store.insert(challenge_id, challenge);
}

fn verify_slider_attempt(
    secret: &str,
    store: &mut HashMap<String, SliderChallenge>,
    req: &SliderVerifyRequest,
    now_secs: i64,
    now_ms: i64,
    jti: String,
) -> Result<(String, i64), ApiError> {
    let id = req.challenge_id.trim();
    if id.is_empty() || id.len() > MAX_CHALLENGE_ID_LEN {
        return Err(ApiError::bad_request(
            "CAPTCHA_INVALID",
            "Invalid slider challenge",
        ));
    }
    store.retain(|_, ch| ch.expires_at >= now_secs);
    // 无论对错立即消费 challenge，彻底阻止同一缺口被多次二分或穷举。
    let challenge = store.remove(id).ok_or_else(|| {
        ApiError::bad_request("CAPTCHA_EXPIRED", "Slider challenge expired or consumed")
    })?;
    if challenge.expires_at < now_secs {
        return Err(ApiError::bad_request(
            "CAPTCHA_EXPIRED",
            "Slider challenge expired",
        ));
    }
    if !req.x.is_finite() || req.x < 0.0 || req.x > f64::from(SLIDER_WIDTH - PIECE_BOX_W) {
        return Err(ApiError::bad_request(
            "CAPTCHA_INVALID",
            "Slider position out of range",
        ));
    }
    // 服务端时钟校验最短耗时，防止脚本零延迟伪造 duration_ms。
    let server_elapsed = now_ms.saturating_sub(challenge.created_at_ms);
    if server_elapsed < MIN_SERVER_ELAPSED_MS
        || req.duration_ms < MIN_CLIENT_DURATION_MS
        || req.duration_ms > MAX_CLIENT_DURATION_MS
    {
        return Err(ApiError::bad_request(
            "CAPTCHA_INVALID",
            "Slider verification failed",
        ));
    }
    validate_trail(&req.trail, req.x)?;

    let delta = (req.x - f64::from(challenge.target_x)).abs();
    if delta > SLIDER_TOLERANCE_PX {
        return Err(ApiError::bad_request(
            "CAPTCHA_INVALID",
            "Slider alignment mismatch",
        ));
    }

    let expires_at = now_secs + SLIDER_TTL_SECS;
    let payload = SliderPassPayload {
        jti,
        scope: challenge.scope,
        expires_at,
    };
    let payload_json = serde_json::to_vec(&payload).map_err(|_| ApiError::internal())?;
    let payload_b64 = URL_SAFE_NO_PAD.encode(payload_json);
    let sig = sign_with_secret(secret, &payload_b64);
    Ok((
        format!("{SLIDER_TOKEN_PREFIX}{payload_b64}.{sig}"),
        expires_at,
    ))
}

/// 轻量轨迹合理性校验：阻断空轨迹、倒序时间戳、起点/终点脱节与单帧瞬移，
/// 不强制要求 Y 轴抖动，避免误伤触控板或键盘无障碍用户。
fn validate_trail(trail: &[SliderTrailPoint], final_x: f64) -> Result<(), ApiError> {
    if trail.len() < MIN_TRAIL_POINTS || trail.len() > MAX_TRAIL_POINTS {
        return Err(ApiError::bad_request(
            "CAPTCHA_INVALID",
            "Invalid slider interaction",
        ));
    }
    for point in trail {
        if !point.x.is_finite() || !point.y.is_finite() {
            return Err(ApiError::bad_request(
                "CAPTCHA_INVALID",
                "Invalid slider interaction",
            ));
        }
    }
    let first = &trail[0];
    let last = &trail[trail.len() - 1];
    if first.x.abs() > 10.0 || (last.x - final_x).abs() > 10.0 {
        return Err(ApiError::bad_request(
            "CAPTCHA_INVALID",
            "Invalid slider interaction",
        ));
    }
    if last.t.saturating_sub(first.t) < 120 {
        return Err(ApiError::bad_request(
            "CAPTCHA_INVALID",
            "Slider interaction too fast",
        ));
    }
    let mut prev = first;
    let mut max_step = 0.0_f64;
    for point in &trail[1..] {
        if point.t < prev.t {
            return Err(ApiError::bad_request(
                "CAPTCHA_INVALID",
                "Invalid slider interaction",
            ));
        }
        let step = (point.x - prev.x).abs();
        if step > max_step {
            max_step = step;
        }
        prev = point;
    }
    if final_x >= 60.0 && max_step > final_x * 0.92 {
        return Err(ApiError::bad_request(
            "CAPTCHA_INVALID",
            "Invalid slider interaction",
        ));
    }
    Ok(())
}

/// 拼图轮廓有符号距离场（SDF）：< 0 表示内部，= 0 为边界，用于抗锯齿缺口与拼图裁剪。
fn sdf_puzzle_piece(rx: f32, ry: f32) -> f32 {
    let min_x = PIECE_PAD;
    let max_x = PIECE_PAD + PIECE_CORE;
    let min_y = PIECE_PAD + TAB_RADIUS;
    let max_y = min_y + PIECE_CORE;
    let cx = min_x + PIECE_CORE * 0.5;
    let cy = min_y + PIECE_CORE * 0.5;

    let d_box = sd_rounded_box(rx, ry, min_x, min_y, max_x, max_y, 3.0);
    let d_top = (rx - cx).hypot(ry - min_y) - TAB_RADIUS;
    let d_right = (rx - max_x).hypot(ry - cy) - TAB_RADIUS;
    let d_union = d_box.min(d_top).min(d_right);
    let d_notch = (rx - min_x).hypot(ry - cy) - NOTCH_RADIUS;
    d_union.max(-d_notch)
}

fn sd_rounded_box(x: f32, y: f32, min_x: f32, min_y: f32, max_x: f32, max_y: f32, r: f32) -> f32 {
    let cx = (min_x + max_x) * 0.5;
    let cy = (min_y + max_y) * 0.5;
    let hx = (max_x - min_x) * 0.5 - r;
    let hy = (max_y - min_y) * 0.5 - r;
    let qx = (x - cx).abs() - hx;
    let qy = (y - cy).abs() - hy;
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
}

struct XorShift64(u64);

impl XorShift64 {
    fn new(seed: u64) -> Self {
        Self(if seed == 0 {
            0x9e37_79b9_7f4a_7c15
        } else {
            seed
        })
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn next_f32(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u32 << 24) as f32
    }
}

struct Palette {
    a: [f32; 3],
    b: [f32; 3],
    accent1: [f32; 3],
    accent2: [f32; 3],
}

const PALETTES: &[Palette] = &[
    // 碧海青蓝
    Palette {
        a: [20.0, 74.0, 118.0],
        b: [62.0, 158.0, 178.0],
        accent1: [242.0, 206.0, 148.0],
        accent2: [122.0, 212.0, 198.0],
    },
    // 暖橙日落
    Palette {
        a: [78.0, 52.0, 110.0],
        b: [212.0, 118.0, 96.0],
        accent1: [246.0, 210.0, 138.0],
        accent2: [164.0, 112.0, 172.0],
    },
    // 松林晨雾
    Palette {
        a: [26.0, 72.0, 62.0],
        b: [94.0, 156.0, 118.0],
        accent1: [224.0, 214.0, 158.0],
        accent2: [130.0, 196.0, 172.0],
    },
    // 靛蓝微光
    Palette {
        a: [34.0, 44.0, 88.0],
        b: [86.0, 126.0, 196.0],
        accent1: [236.0, 168.0, 156.0],
        accent2: [148.0, 208.0, 232.0],
    },
    // 岩灰琥珀
    Palette {
        a: [48.0, 62.0, 76.0],
        b: [112.0, 138.0, 148.0],
        accent1: [232.0, 182.0, 108.0],
        accent2: [184.0, 214.0, 198.0],
    },
];

struct CircleShape {
    cx: f32,
    cy: f32,
    radius: f32,
    color: [f32; 3],
    alpha: f32,
    hollow: bool,
}

fn render_slider_images(
    seed: u64,
    piece_x: u32,
    piece_y: u32,
) -> Result<(Vec<u8>, Vec<u8>), ApiError> {
    let mut rng = XorShift64::new(seed);
    let palette = &PALETTES[(rng.next_u64() as usize) % PALETTES.len()];
    let phase = rng.next_f32() * std::f32::consts::TAU;

    let mut shapes = Vec::with_capacity(14);
    for idx in 0..14 {
        let color = if idx % 2 == 0 {
            palette.accent1
        } else {
            palette.accent2
        };
        shapes.push(CircleShape {
            cx: rng.next_f32() * SLIDER_WIDTH as f32,
            cy: rng.next_f32() * SLIDER_HEIGHT as f32,
            radius: 10.0 + rng.next_f32() * 34.0,
            color,
            alpha: if idx % 3 == 0 { 0.34 } else { 0.22 },
            hollow: idx % 4 == 0,
        });
    }

    // 1. 生成干净的程序化纹理背景，供背景挖槽与拼图块共用相同像素源。
    let mut clean_bg = RgbImage::new(SLIDER_WIDTH, SLIDER_HEIGHT);
    for y in 0..SLIDER_HEIGHT {
        let yf = y as f32 / SLIDER_HEIGHT as f32;
        for x in 0..SLIDER_WIDTH {
            let xf = x as f32 / SLIDER_WIDTH as f32;
            let mix = (xf * 0.72 + yf * 0.28).clamp(0.0, 1.0);
            let wave = ((xf * 9.0 + yf * 4.0 + phase).sin() * 0.5 + 0.5) * 14.0;
            let mut r = lerp(palette.a[0], palette.b[0], mix) + wave * 0.5;
            let mut g = lerp(palette.a[1], palette.b[1], mix) + wave * 0.4;
            let mut b = lerp(palette.a[2], palette.b[2], mix) + wave * 0.6;

            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            for shape in &shapes {
                let dist = (fx - shape.cx).hypot(fy - shape.cy);
                let coverage = if shape.hollow {
                    let ring = (dist - shape.radius).abs();
                    (2.0 - ring).clamp(0.0, 1.0)
                } else {
                    (shape.radius - dist + 0.5).clamp(0.0, 1.0)
                };
                if coverage > 0.0 {
                    let a = shape.alpha * coverage;
                    r = lerp(r, shape.color[0], a);
                    g = lerp(g, shape.color[1], a);
                    b = lerp(b, shape.color[2], a);
                }
            }

            // 轻微固定噪点提高纹理层次，避免大面积纯色。
            let noise = ((rng.next_u64() % 9) as f32) - 4.0;
            clean_bg.put_pixel(
                x,
                y,
                Rgb([
                    clamp_u8(r + noise),
                    clamp_u8(g + noise),
                    clamp_u8(b + noise),
                ]),
            );
        }
    }

    // 2. 从原背景裁剪带白色高光描边与柔和投影的拼图块。
    let mut piece_img = RgbaImage::new(PIECE_BOX_W, PIECE_BOX_H);
    for ry in 0..PIECE_BOX_H {
        for rx in 0..PIECE_BOX_W {
            let fx = rx as f32 + 0.5;
            let fy = ry as f32 + 0.5;
            let d = sdf_puzzle_piece(fx, fy);
            let fill = (0.5 - d).clamp(0.0, 1.0);
            if fill > 0.0 {
                let src = clean_bg.get_pixel(piece_x + rx, piece_y + ry).0;
                // 边缘白色内高光让拼图在任何底色上都清晰可辨。
                let rim = if d > -2.0 {
                    ((d + 2.0) / 2.0).clamp(0.0, 1.0) * 0.78
                } else {
                    0.0
                };
                let pr = lerp(f32::from(src[0]), 255.0, rim);
                let pg = lerp(f32::from(src[1]), 255.0, rim);
                let pb = lerp(f32::from(src[2]), 255.0, rim);
                piece_img.put_pixel(
                    rx,
                    ry,
                    Rgba([
                        clamp_u8(pr),
                        clamp_u8(pg),
                        clamp_u8(pb),
                        clamp_u8(fill * 255.0),
                    ]),
                );
            } else if d < 2.2 {
                let shadow = ((2.2 - d) / 2.2).clamp(0.0, 1.0) * 0.42;
                piece_img.put_pixel(rx, ry, Rgba([0, 0, 0, clamp_u8(shadow * 255.0)]));
            }
        }
    }

    // 3. 在背景图的随机位置挖出拼图缺口（深色凹槽 + 细亮描边）。
    let mut bg_img = clean_bg;
    for ry in 0..PIECE_BOX_H {
        for rx in 0..PIECE_BOX_W {
            let fx = rx as f32 + 0.5;
            let fy = ry as f32 + 0.5;
            let d = sdf_puzzle_piece(fx, fy);
            if d > 1.4 {
                continue;
            }
            let px = piece_x + rx;
            let py = piece_y + ry;
            let src = bg_img.get_pixel(px, py).0;
            let mut r = f32::from(src[0]);
            let mut g = f32::from(src[1]);
            let mut b = f32::from(src[2]);
            let inside = (0.5 - d).clamp(0.0, 1.0);
            if inside > 0.0 {
                // 凹槽内部压暗并微偏深蓝灰。
                let shade = 0.62 * inside;
                r = lerp(r, 14.0, shade);
                g = lerp(g, 20.0, shade);
                b = lerp(b, 30.0, shade);
            }
            let border = (1.0 - (d + 0.35).abs() / 1.1).clamp(0.0, 1.0) * 0.72;
            r = lerp(r, 255.0, border);
            g = lerp(g, 255.0, border);
            b = lerp(b, 255.0, border);
            bg_img.put_pixel(px, py, Rgb([clamp_u8(r), clamp_u8(g), clamp_u8(b)]));
        }
    }

    Ok((encode_rgb_png(&bg_img)?, encode_rgba_png(&piece_img)?))
}

fn encode_rgb_png(img: &RgbImage) -> Result<Vec<u8>, ApiError> {
    let mut out = Vec::with_capacity(16 * 1024);
    let mut cursor = Cursor::new(&mut out);
    PngEncoder::new(&mut cursor)
        .write_image(
            img.as_raw(),
            img.width(),
            img.height(),
            image::ExtendedColorType::Rgb8,
        )
        .map_err(|_| ApiError::internal())?;
    Ok(out)
}

fn encode_rgba_png(img: &RgbaImage) -> Result<Vec<u8>, ApiError> {
    let mut out = Vec::with_capacity(4 * 1024);
    let mut cursor = Cursor::new(&mut out);
    PngEncoder::new(&mut cursor)
        .write_image(
            img.as_raw(),
            img.width(),
            img.height(),
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|_| ApiError::internal())?;
    Ok(out)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn clamp_u8(v: f32) -> u8 {
    v.round().clamp(0.0, 255.0) as u8
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn human_like_trail(target_x: f64, duration_ms: u32) -> Vec<SliderTrailPoint> {
        let steps = 8;
        (0..=steps)
            .map(|i| {
                let ratio = i as f64 / steps as f64;
                // 平滑缓出曲线模拟人工拖动。
                let eased = 1.0 - (1.0 - ratio).powi(2);
                SliderTrailPoint {
                    x: target_x * eased,
                    y: (i as f64 * 0.7).sin() * 2.5,
                    t: (duration_ms as f64 * ratio).round() as u32,
                }
            })
            .collect()
    }

    #[test]
    fn slider_accepts_valid_drag_and_consumes_challenge_once() {
        let secret = "test-secret-key-long-enough";
        let now_secs = 1_700_000_000;
        let now_ms = now_secs * 1_000 + 800;
        let mut store = HashMap::new();
        store.insert(
            "ch1".to_owned(),
            SliderChallenge {
                target_x: 156,
                scope: "comment".to_owned(),
                created_at_ms: now_secs * 1_000,
                expires_at: now_secs + 180,
            },
        );
        let req = SliderVerifyRequest {
            challenge_id: "ch1".to_owned(),
            x: 159.0,
            duration_ms: 680,
            trail: human_like_trail(159.0, 680),
        };
        let (token, _) = verify_slider_attempt(
            secret,
            &mut store,
            &req,
            now_secs,
            now_ms,
            "jti-1".to_owned(),
        )
        .unwrap();
        assert!(token.starts_with(SLIDER_TOKEN_PREFIX));
        // 同一 challenge 第二次校验必须失败（防止穷举）。
        assert!(
            verify_slider_attempt(
                secret,
                &mut store,
                &req,
                now_secs,
                now_ms,
                "jti-2".to_owned()
            )
            .is_err()
        );
    }

    #[test]
    fn slider_rejects_wrong_position_and_destroys_challenge() {
        let secret = "test-secret-key-long-enough";
        let now_secs = 1_700_000_000;
        let now_ms = now_secs * 1_000 + 900;
        let mut store = HashMap::new();
        store.insert(
            "ch-miss".to_owned(),
            SliderChallenge {
                target_x: 140,
                scope: "comment".to_owned(),
                created_at_ms: now_secs * 1_000,
                expires_at: now_secs + 180,
            },
        );
        let miss = SliderVerifyRequest {
            challenge_id: "ch-miss".to_owned(),
            x: 120.0,
            duration_ms: 700,
            trail: human_like_trail(120.0, 700),
        };
        assert!(
            verify_slider_attempt(
                secret,
                &mut store,
                &miss,
                now_secs,
                now_ms,
                "jti-m".to_owned()
            )
            .is_err()
        );
        // 猜错后原 challenge 已被销毁，紧接着提交正确坐标也不能通过。
        let retry = SliderVerifyRequest {
            challenge_id: "ch-miss".to_owned(),
            x: 140.0,
            duration_ms: 900,
            trail: human_like_trail(140.0, 900),
        };
        assert!(
            verify_slider_attempt(
                secret,
                &mut store,
                &retry,
                now_secs,
                now_ms,
                "jti-r".to_owned()
            )
            .is_err()
        );
    }

    #[test]
    fn slider_rejects_too_fast_or_empty_trail() {
        let secret = "test-secret-key-long-enough";
        let now_secs = 1_700_000_000;
        let mut store = HashMap::new();
        store.insert(
            "ch-fast".to_owned(),
            SliderChallenge {
                target_x: 120,
                scope: "comment".to_owned(),
                created_at_ms: now_secs * 1_000,
                expires_at: now_secs + 180,
            },
        );
        let fast = SliderVerifyRequest {
            challenge_id: "ch-fast".to_owned(),
            x: 120.0,
            duration_ms: 500,
            trail: human_like_trail(120.0, 500),
        };
        assert!(
            verify_slider_attempt(
                secret,
                &mut store,
                &fast,
                now_secs,
                now_secs * 1_000 + 100,
                "jti-f".to_owned()
            )
            .is_err()
        );

        let empty_trail = SliderVerifyRequest {
            challenge_id: "ch-empty".to_owned(),
            x: 120.0,
            duration_ms: 600,
            trail: Vec::new(),
        };
        store.insert(
            "ch-empty".to_owned(),
            SliderChallenge {
                target_x: 120,
                scope: "comment".to_owned(),
                created_at_ms: now_secs * 1_000,
                expires_at: now_secs + 180,
            },
        );
        assert!(
            verify_slider_attempt(
                secret,
                &mut store,
                &empty_trail,
                now_secs,
                now_secs * 1_000 + 800,
                "jti-e".to_owned()
            )
            .is_err()
        );
    }

    #[test]
    fn slider_token_checks_scope_and_replay() {
        let secret = "test-secret-key-long-enough";
        let now_secs = time::OffsetDateTime::now_utc().unix_timestamp();
        let mut store = HashMap::new();
        store.insert(
            "ch-tok".to_owned(),
            SliderChallenge {
                target_x: 168,
                scope: "comment".to_owned(),
                created_at_ms: (now_secs - 2) * 1_000,
                expires_at: now_secs + 180,
            },
        );
        let req = SliderVerifyRequest {
            challenge_id: "ch-tok".to_owned(),
            x: 168.0,
            duration_ms: 620,
            trail: human_like_trail(168.0, 620),
        };
        let (token, _) = verify_slider_attempt(
            secret,
            &mut store,
            &req,
            now_secs,
            now_secs * 1_000,
            "unique-slider-jti-test".to_owned(),
        )
        .unwrap();
        // 跨作用域使用应被拒绝，且不会消耗正确作用域的Token。
        assert!(verify_slider_token(secret, "link_apply", &token).is_err());
        assert!(verify_slider_token(secret, "comment", &token).is_ok());
        // 第二次重放应被拒绝。
        assert!(verify_slider_token(secret, "comment", &token).is_err());
    }

    #[test]
    fn slider_renders_valid_png_images() {
        let (bg, piece) = render_slider_images(42, 160, 44).unwrap();
        let decoded_bg = image::load_from_memory(&bg).unwrap();
        let decoded_piece = image::load_from_memory(&piece).unwrap();
        assert_eq!(
            (decoded_bg.width(), decoded_bg.height()),
            (SLIDER_WIDTH, SLIDER_HEIGHT)
        );
        assert_eq!(
            (decoded_piece.width(), decoded_piece.height()),
            (PIECE_BOX_W, PIECE_BOX_H)
        );
    }
}
