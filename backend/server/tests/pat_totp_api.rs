//! PAT（个人访问令牌）与 TOTP 2FA（双因素认证）HTTP 级集成测试。
mod common;

use anyhow::{Context, ensure};
use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use http_body_util::BodyExt;

fn png_bytes() -> Vec<u8> {
    STANDARD
        .decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==")
        .expect("embedded png")
}

async fn send_bearer(
    app: &common::TestApp,
    method: &str,
    path: &str,
    token: &str,
    cookie: Option<&str>,
    body: Option<serde_json::Value>,
) -> anyhow::Result<(StatusCode, serde_json::Value)> {
    let mut builder = Request::builder()
        .method(method)
        .uri(path)
        .header(header::AUTHORIZATION, format!("Bearer {token}"));
    if let Some(cookie) = cookie {
        builder = builder.header(header::COOKIE, cookie);
    }
    let body = if let Some(json) = body {
        builder = builder.header(header::CONTENT_TYPE, "application/json");
        Body::from(serde_json::to_vec(&json)?)
    } else {
        Body::empty()
    };
    let response = app.state_router_oneshot(builder.body(body)?).await?;
    let status = response.status();
    let bytes = response.into_body().collect().await?.to_bytes();
    let parsed = if bytes.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null)
    };
    Ok((status, parsed))
}

#[tokio::test]
async fn pat_scopes_origin_bypass_no_cookie_fallback_and_revoke() -> anyhow::Result<()> {
    let Some(app) = common::maybe_app().await? else {
        return Ok(());
    };
    let scenario = async {
        let cookie = app.bootstrap_owner().await?;

        // 1. 创建仅含 media:upload 的最小权限令牌（PicGo 场景）。
        let created_picgo = app
            .admin_post(
                "/api/admin/tokens",
                serde_json::json!({
                    "name": "PicGo",
                    "scopes": ["media:upload"],
                    "expires_in_days": 30
                }),
                Some(&cookie),
            )
            .await?;
        ensure!(created_picgo.status == StatusCode::CREATED, "{}", created_picgo.body);
        let picgo_token = created_picgo.body["token"]
            .as_str()
            .context("token")?
            .to_owned();
        let picgo_id = created_picgo.body["item"]["id"].as_i64().context("id")?;
        ensure!(picgo_token.starts_with("aries_pat_"));

        // 无 Origin 上传媒体（Bearer PAT）应成功 201。
        let boundary = "aries-pat-boundary";
        let mut mp = Vec::new();
        mp.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"file[]\"; filename=\"picgo.png\"\r\nContent-Type: image/png\r\n\r\n"
            )
            .as_bytes(),
        );
        mp.extend_from_slice(&png_bytes());
        mp.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let upload_req = Request::builder()
            .method("POST")
            .uri("/api/admin/media")
            .header(header::AUTHORIZATION, format!("Bearer {picgo_token}"))
            .header(
                header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={boundary}"),
            )
            .body(Body::from(mp))?;
        let upload_res = app.state_router_oneshot(upload_req).await?;
        ensure!(upload_res.status() == StatusCode::CREATED, "media upload via PAT failed: {}", upload_res.status());

        // 仅 media:upload 的 PAT 不得创建文章（403）。
        let (status, body) = send_bearer(
            &app,
            "POST",
            "/api/admin/articles",
            &picgo_token,
            None,
            Some(serde_json::json!({
                "title": "Blocked",
                "slug": "blocked-pat",
                "markdown_source": "hi"
            })),
        )
        .await?;
        ensure!(status == StatusCode::FORBIDDEN, "expected 403, got {status}: {body}");

        // PAT 禁止访问仅限交互 Session 的敏感接口（创建 PAT / 查看备份）。
        let (status, body) = send_bearer(
            &app,
            "POST",
            "/api/admin/tokens",
            &picgo_token,
            None,
            Some(serde_json::json!({ "name": "Nested", "scopes": ["media:upload"] })),
        )
        .await?;
        ensure!(status == StatusCode::FORBIDDEN && body["error"]["code"] == "SESSION_REQUIRED", "{status}: {body}");

        let (status, body) =
            send_bearer(&app, "GET", "/api/admin/backups", &picgo_token, None, None).await?;
        ensure!(status == StatusCode::FORBIDDEN && body["error"]["code"] == "SESSION_REQUIRED", "{status}: {body}");

        // 携带无效 Bearer + 有效 Cookie 时，不得回退到 Cookie。
        let (status, _) = send_bearer(
            &app,
            "GET",
            "/api/admin/media",
            "aries_pat_invalid_token_value",
            Some(&cookie),
            None,
        )
        .await?;
        ensure!(status == StatusCode::UNAUTHORIZED, "must not fall back to cookie, got {status}");

        // 2. 创建 content:manage 令牌（Obsidian 场景），免 Origin 创建草稿文章。
        let created_obs = app
            .admin_post(
                "/api/admin/tokens",
                serde_json::json!({
                    "name": "Obsidian",
                    "scopes": ["content:manage"]
                }),
                Some(&cookie),
            )
            .await?;
        ensure!(created_obs.status == StatusCode::CREATED, "{}", created_obs.body);
        let obs_token = created_obs.body["token"].as_str().context("obs token")?.to_owned();
        let (status, article) = send_bearer(
            &app,
            "POST",
            "/api/admin/articles",
            &obs_token,
            None,
            Some(serde_json::json!({
                "title": "From Obsidian",
                "slug": "from-obsidian",
                "summary": "sync test",
                "markdown_source": "Hello Obsidian"
            })),
        )
        .await?;
        ensure!(status == StatusCode::CREATED, "expected 201, got {status}: {article}");

        // 吊销 PicGo 令牌后立即失效。
        let rev = app
            .admin_delete(&format!("/api/admin/tokens/{picgo_id}"), &cookie)
            .await?;
        ensure!(rev.status == StatusCode::NO_CONTENT, "{}", rev.body);
        let (status, _) =
            send_bearer(&app, "GET", "/api/admin/media", &picgo_token, None, None).await?;
        ensure!(status == StatusCode::UNAUTHORIZED, "revoked token must return 401");
        Ok(())
    }
    .await;
    let cleanup = app.cleanup().await;
    scenario?;
    cleanup
}

#[tokio::test]
async fn totp_two_factor_full_lifecycle_replay_lockout_and_recovery() -> anyhow::Result<()> {
    let Some(app) = common::maybe_app().await? else {
        return Ok(());
    };
    let scenario = async {
        let cookie = app.bootstrap_owner().await?;

        // 初始状态未启用。
        let status = app.admin_get("/api/admin/profile/totp", &cookie).await?;
        ensure!(status.status == StatusCode::OK && status.body["enabled"] == false);

        // 1. 初始化绑定。
        let setup = app
            .admin_post(
                "/api/admin/profile/totp/setup",
                serde_json::json!({ "current_password": common::OWNER_PASSWORD }),
                Some(&cookie),
            )
            .await?;
        ensure!(setup.status == StatusCode::OK, "{}", setup.body);
        let secret_b32 = setup.body["secret"].as_str().context("secret")?;
        let secret = aries_server::totp::base32_decode(secret_b32).context("decode base32")?;
        let now_step = time::OffsetDateTime::now_utc()
            .unix_timestamp()
            .div_euclid(aries_server::totp::TOTP_PERIOD_SECS);
        let code_step_0 = format!("{:06}", aries_server::totp::totp_code(&secret, now_step));

        // 2. 确认启用并拿到 8 枚恢复码。
        let enabled = app
            .admin_post(
                "/api/admin/profile/totp/verify",
                serde_json::json!({ "code": code_step_0 }),
                Some(&cookie),
            )
            .await?;
        ensure!(enabled.status == StatusCode::OK, "{}", enabled.body);
        let recovery_codes: Vec<String> = enabled.body["recovery_codes"]
            .as_array()
            .context("recovery codes")?
            .iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect();
        ensure!(recovery_codes.len() == 8);

        // 3. 重新登录：第一步不得直接下发 Session Cookie。
        let login1 = app
            .admin_post(
                "/api/admin/auth/login",
                serde_json::json!({ "login": "owner", "password": common::OWNER_PASSWORD }),
                None,
            )
            .await?;
        ensure!(login1.status == StatusCode::OK, "{}", login1.body);
        ensure!(login1.body["requires_totp"] == true, "{}", login1.body);
        ensure!(
            login1.set_cookie.is_none(),
            "must not set cookie before 2FA"
        );
        let challenge1 = login1.body["challenge_token"]
            .as_str()
            .context("challenge")?
            .to_owned();

        // 重放同一时间步（code_step_0）必须被拒。
        let replay = app
            .admin_post(
                "/api/admin/auth/login/totp",
                serde_json::json!({ "challenge_token": challenge1, "code": code_step_0 }),
                None,
            )
            .await?;
        ensure!(
            replay.status == StatusCode::UNAUTHORIZED,
            "replay must fail: {}",
            replay.body
        );

        // 连续 4 次再错（合计 5 次）应使挑战作废。
        for _ in 0..4 {
            let bad = app
                .admin_post(
                    "/api/admin/auth/login/totp",
                    serde_json::json!({ "challenge_token": challenge1, "code": "000000" }),
                    None,
                )
                .await?;
            ensure!(bad.status == StatusCode::UNAUTHORIZED);
        }
        // 使用下一有效时间步验证已作废的挑战必须失败。
        let code_step_1 = format!(
            "{:06}",
            aries_server::totp::totp_code(&secret, now_step + 1)
        );
        let locked = app
            .admin_post(
                "/api/admin/auth/login/totp",
                serde_json::json!({ "challenge_token": challenge1, "code": code_step_1 }),
                None,
            )
            .await?;
        ensure!(
            locked.status == StatusCode::UNAUTHORIZED,
            "exhausted challenge must stay invalid"
        );

        // 4. 新发起挑战：先验证 6 位动态码（now_step + 1，±1 容错窗口内且高于 last_used_step）成功登录。
        let login_totp = app
            .admin_post(
                "/api/admin/auth/login",
                serde_json::json!({ "login": "owner", "password": common::OWNER_PASSWORD }),
                None,
            )
            .await?;
        let challenge_totp = login_totp.body["challenge_token"]
            .as_str()
            .context("challenge_totp")?
            .to_owned();
        let totp_ok = app
            .admin_post(
                "/api/admin/auth/login/totp",
                serde_json::json!({ "challenge_token": challenge_totp, "code": code_step_1 }),
                None,
            )
            .await?;
        ensure!(
            totp_ok.status == StatusCode::OK,
            "valid TOTP login failed: {}",
            totp_ok.body
        );
        ensure!(
            totp_ok.set_cookie.is_some(),
            "expected session cookie after TOTP login"
        );

        // 5. 再发起挑战并用恢复码登录一次。
        let login2 = app
            .admin_post(
                "/api/admin/auth/login",
                serde_json::json!({ "login": "owner", "password": common::OWNER_PASSWORD }),
                None,
            )
            .await?;
        let challenge2 = login2.body["challenge_token"]
            .as_str()
            .context("challenge2")?
            .to_owned();
        let rec_login = app
            .admin_post(
                "/api/admin/auth/login/totp",
                serde_json::json!({ "challenge_token": challenge2, "code": recovery_codes[0] }),
                None,
            )
            .await?;
        ensure!(rec_login.status == StatusCode::OK, "{}", rec_login.body);
        ensure!(
            rec_login.set_cookie.is_some(),
            "expected session cookie after recovery login"
        );
        let new_cookie = rec_login
            .set_cookie
            .context("cookie")?
            .split(';')
            .next()
            .unwrap()
            .to_owned();

        // 剩余恢复码应为 7。
        let st2 = app
            .admin_get("/api/admin/profile/totp", &new_cookie)
            .await?;
        ensure!(st2.body["recovery_codes_remaining"] == 7, "{}", st2.body);

        // 5. 使用下一枚恢复码禁用 2FA。
        let disabled = app
            .admin_post(
                "/api/admin/profile/totp/disable",
                serde_json::json!({
                    "current_password": common::OWNER_PASSWORD,
                    "code": recovery_codes[1]
                }),
                Some(&new_cookie),
            )
            .await?;
        ensure!(
            disabled.status == StatusCode::NO_CONTENT,
            "{}",
            disabled.body
        );

        // 禁用后恢复单步登录。
        let login3 = app
            .admin_post(
                "/api/admin/auth/login",
                serde_json::json!({ "login": "owner", "password": common::OWNER_PASSWORD }),
                None,
            )
            .await?;
        ensure!(login3.status == StatusCode::OK && login3.body["requires_totp"] == false);
        ensure!(login3.set_cookie.is_some());
        Ok(())
    }
    .await;
    let cleanup = app.cleanup().await;
    scenario?;
    cleanup
}
