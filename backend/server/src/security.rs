//! Token 生成、SHA-256 摘要与常量时间比较等密码学小工具。
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::http::error::ApiError;

/// 生成密码学安全随机 Token（URL-Safe Base64）。
pub fn generate_token() -> Result<String, ApiError> {
    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes).map_err(|error| {
        tracing::error!(error = %error, "failed to generate security token");
        ApiError::internal()
    })?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

/// Token 的 SHA-256 摘要：Session / Reset Token 落库只存该摘要。
pub fn hash_token(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

/// Token 的十六进制 SHA-256 摘要，用于文本列存储的订阅确认凭据。
pub fn hash_token_hex(token: &str) -> String {
    hash_token(token)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// 生成持续有效的单订阅者退订签名；Email 是签名主体的一部分。
pub fn subscription_signature(secret: &str, subscriber_id: i64, email: &str) -> String {
    let mut mac = Hmac::<sha2::Sha256>::new_from_slice(secret.as_bytes())
        .expect("HMAC accepts keys of any length");
    mac.update(format!("subscription-unsubscribe:{subscriber_id}:{email}").as_bytes());
    URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes())
}

/// 常量时间比较，防时序侧信道泄露匹配前缀。
pub fn secrets_equal(left: &str, right: &str) -> bool {
    let left_hash = Sha256::digest(left.as_bytes());
    let right_hash = Sha256::digest(right.as_bytes());
    left_hash.ct_eq(&right_hash).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_tokens_are_random_and_url_safe() {
        let first = generate_token().unwrap();
        let second = generate_token().unwrap();

        assert_ne!(first, second);
        assert!(!first.contains(['+', '/', '=']));
        assert_eq!(hash_token(&first).len(), 32);
    }
}
