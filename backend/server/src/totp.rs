//! TOTP 双因素认证密码学实现：RFC 4648 Base32、RFC 6238/4226（HMAC-SHA1，30s 周期，6 位）、
//! 静态密钥加密（域分离 HMAC-SHA256 + SHA-256 CTR + Encrypt-then-MAC）与一次性恢复码。

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use hmac::{Hmac, KeyInit, Mac};
use sha1::Sha1;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::http::error::ApiError;

/// TOTP 时间步长（秒），RFC 6238 默认 30s。
pub const TOTP_PERIOD_SECS: i64 = 30;
/// 恢复码默认生成数量。
pub const RECOVERY_CODE_COUNT: usize = 8;
/// 恢复码字母表：移除易混淆字符 `0/1/I/O`。
const RECOVERY_ALPHABET: &[u8] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
const BASE32_ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
const CIPHERTEXT_VERSION: &str = "v1";

/// 生成 20 字节（160 位）密码学安全 TOTP 原始密钥。
pub fn generate_secret() -> Result<Vec<u8>, ApiError> {
    let mut secret = vec![0_u8; 20];
    getrandom::fill(&mut secret).map_err(|error| {
        tracing::error!(error = %error, "failed to generate TOTP secret");
        ApiError::internal()
    })?;
    Ok(secret)
}

/// RFC 4648 Base32 无填充编码。
pub fn base32_encode(input: &[u8]) -> String {
    if input.is_empty() {
        return String::new();
    }
    let mut output = String::with_capacity((input.len() * 8).div_ceil(5));
    let mut buffer = 0_u32;
    let mut bits_left = 0_u8;
    for &byte in input {
        buffer = (buffer << 8) | u32::from(byte);
        bits_left += 8;
        while bits_left >= 5 {
            let index = ((buffer >> (bits_left - 5)) & 0x1F) as usize;
            output.push(BASE32_ALPHABET[index] as char);
            bits_left -= 5;
        }
    }
    if bits_left > 0 {
        let index = ((buffer << (5 - bits_left)) & 0x1F) as usize;
        output.push(BASE32_ALPHABET[index] as char);
    }
    output
}

/// RFC 4648 Base32 解码（忽略空白与填充 `=`，大小写不敏感）。
pub fn base32_decode(input: &str) -> Option<Vec<u8>> {
    let mut output = Vec::with_capacity(input.len() * 5 / 8);
    let mut buffer = 0_u32;
    let mut bits_left = 0_u8;
    for ch in input.chars() {
        if ch.is_ascii_whitespace() || ch == '=' {
            continue;
        }
        let val = match ch.to_ascii_uppercase() {
            'A'..='Z' => (ch.to_ascii_uppercase() as u8 - b'A') as u32,
            '2'..='7' => (ch as u8 - b'2' + 26) as u32,
            _ => return None,
        };
        buffer = (buffer << 5) | val;
        bits_left += 5;
        if bits_left >= 8 {
            output.push(((buffer >> (bits_left - 8)) & 0xFF) as u8);
            bits_left -= 8;
        }
    }
    Some(output)
}

/// 计算指定时间步（`unix_time / 30`）的 6 位 TOTP 数字码。
pub fn totp_code(secret: &[u8], step: i64) -> u32 {
    let mut mac =
        Hmac::<Sha1>::new_from_slice(secret).expect("HMAC-SHA1 accepts keys of any length");
    mac.update(&(step as u64).to_be_bytes());
    let digest = mac.finalize().into_bytes();
    let offset = (digest[digest.len() - 1] & 0x0F) as usize;
    let binary = (u32::from(digest[offset] & 0x7F) << 24)
        | (u32::from(digest[offset + 1]) << 16)
        | (u32::from(digest[offset + 2]) << 8)
        | u32::from(digest[offset + 3]);
    binary % 1_000_000
}

/// 校验 6 位 TOTP 动态码（允许 ±1 个时间步时钟偏移，常量时间比较）。
/// 命中返回对应的时间步，供调用方做防重放登记。
pub fn verify_totp(secret: &[u8], code: &str, now_unix: i64) -> Option<i64> {
    let trimmed = code.trim();
    if trimmed.len() != 6 || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let current_step = now_unix.div_euclid(TOTP_PERIOD_SECS);
    let mut matched = None;
    for delta in [-1_i64, 0, 1] {
        let step = current_step + delta;
        let expected = format!("{:06}", totp_code(secret, step));
        if bool::from(expected.as_bytes().ct_eq(trimmed.as_bytes())) && matched.is_none() {
            matched = Some(step);
        }
    }
    matched
}

/// 生成标准 `otpauth://totp/...` URI，供二维码与手动录入使用。
pub fn build_otpauth_uri(issuer: &str, account: &str, secret_base32: &str) -> String {
    let enc_issuer = percent_encode(issuer);
    let enc_account = percent_encode(account);
    format!(
        "otpauth://totp/{enc_issuer}:{enc_account}?secret={secret_base32}&issuer={enc_issuer}&algorithm=SHA1&digits=6&period={TOTP_PERIOD_SECS}"
    )
}

/// 生成指定数量的 8 位一次性恢复码（格式 `XXXX-XXXX`）。
pub fn generate_recovery_codes(count: usize) -> Result<Vec<String>, ApiError> {
    let mut codes = Vec::with_capacity(count);
    for _ in 0..count {
        let mut raw = [0_u8; 8];
        getrandom::fill(&mut raw).map_err(|error| {
            tracing::error!(error = %error, "failed to generate recovery code");
            ApiError::internal()
        })?;
        let chars: String = raw
            .iter()
            .map(|&b| RECOVERY_ALPHABET[(b as usize) % RECOVERY_ALPHABET.len()] as char)
            .collect();
        codes.push(format!("{}-{}", &chars[..4], &chars[4..]));
    }
    Ok(codes)
}

/// 归一化用户输入的恢复码（移除短横线与空白并转大写）。
pub fn normalize_recovery_code(input: &str) -> String {
    input
        .chars()
        .filter(|c| !matches!(c, '-' | ' ' | '\t' | '\n' | '\r'))
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

/// 使用主密钥派生的加密/鉴权密钥加密 TOTP 原始密钥（格式 `v1:<nonce>:<ct>:<mac>`）。
pub fn encrypt_secret(master_key: &str, secret: &[u8]) -> Result<String, ApiError> {
    let (enc_key, mac_key) = derive_keys(master_key);
    let mut nonce = [0_u8; 16];
    getrandom::fill(&mut nonce).map_err(|error| {
        tracing::error!(error = %error, "failed to generate TOTP encryption nonce");
        ApiError::internal()
    })?;
    let ciphertext = xor_keystream(&enc_key, &nonce, secret);
    let tag = compute_mac(&mac_key, &nonce, &ciphertext);
    Ok(format!(
        "{CIPHERTEXT_VERSION}:{}:{}:{}",
        URL_SAFE_NO_PAD.encode(nonce),
        URL_SAFE_NO_PAD.encode(ciphertext),
        URL_SAFE_NO_PAD.encode(tag),
    ))
}

/// 验签并解密 TOTP 原始密钥；密文格式非法或被篡改时返回内部错误。
pub fn decrypt_secret(master_key: &str, stored: &str) -> Result<Vec<u8>, ApiError> {
    let mut parts = stored.split(':');
    let version = parts.next().ok_or_else(ApiError::internal)?;
    if version != CIPHERTEXT_VERSION {
        return Err(ApiError::internal());
    }
    let nonce_b64 = parts.next().ok_or_else(ApiError::internal)?;
    let ct_b64 = parts.next().ok_or_else(ApiError::internal)?;
    let mac_b64 = parts.next().ok_or_else(ApiError::internal)?;
    if parts.next().is_some() {
        return Err(ApiError::internal());
    }
    let nonce = URL_SAFE_NO_PAD
        .decode(nonce_b64)
        .map_err(|_| ApiError::internal())?;
    let ciphertext = URL_SAFE_NO_PAD
        .decode(ct_b64)
        .map_err(|_| ApiError::internal())?;
    let provided_mac = URL_SAFE_NO_PAD
        .decode(mac_b64)
        .map_err(|_| ApiError::internal())?;

    let (enc_key, mac_key) = derive_keys(master_key);
    let expected_mac = compute_mac(&mac_key, &nonce, &ciphertext);
    if !bool::from(expected_mac.as_slice().ct_eq(&provided_mac)) {
        return Err(ApiError::internal());
    }
    Ok(xor_keystream(&enc_key, &nonce, &ciphertext))
}

/// 从 `BOOTSTRAP_SECRET` 域分离派生加密密钥与 MAC 密钥。
fn derive_keys(master_key: &str) -> ([u8; 32], [u8; 32]) {
    let enc = hmac_sha256(master_key.as_bytes(), b"aries-totp-enc-v1");
    let mac = hmac_sha256(master_key.as_bytes(), b"aries-totp-mac-v1");
    (enc, mac)
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("HMAC-SHA256 accepts any key length");
    mac.update(data);
    mac.finalize().into_bytes().into()
}

fn xor_keystream(key: &[u8; 32], nonce: &[u8], input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len());
    for (block_idx, chunk) in input.chunks(32).enumerate() {
        let mut hasher = Sha256::new();
        hasher.update(key);
        hasher.update(nonce);
        hasher.update((block_idx as u64).to_be_bytes());
        let stream = hasher.finalize();
        for (byte, mask) in chunk.iter().zip(stream.iter()) {
            out.push(byte ^ mask);
        }
    }
    out
}

fn compute_mac(mac_key: &[u8; 32], nonce: &[u8], ciphertext: &[u8]) -> [u8; 32] {
    let mut mac =
        Hmac::<Sha256>::new_from_slice(mac_key).expect("HMAC-SHA256 accepts any key length");
    mac.update(CIPHERTEXT_VERSION.as_bytes());
    mac.update(b"|");
    mac.update(nonce);
    mac.update(b"|");
    mac.update(ciphertext);
    mac.finalize().into_bytes().into()
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc6238_sha1_test_vectors_match() {
        // RFC 6238 Appendix B 官方 SHA-1 向量密钥（截取 6 位）。
        let secret = b"12345678901234567890";
        assert_eq!(format!("{:06}", totp_code(secret, 59 / 30)), "287082");
        assert_eq!(
            format!("{:06}", totp_code(secret, 1_111_111_109 / 30)),
            "081804"
        );
        assert_eq!(
            format!("{:06}", totp_code(secret, 1_234_567_890 / 30)),
            "005924"
        );
    }

    #[test]
    fn verify_totp_allows_adjacent_steps_and_rejects_wider_drift() {
        let secret = b"12345678901234567890";
        let now = 1_700_000_000_i64;
        let current_step = now.div_euclid(TOTP_PERIOD_SECS);
        let prev = format!("{:06}", totp_code(secret, current_step - 1));
        let cur = format!("{:06}", totp_code(secret, current_step));
        let next = format!("{:06}", totp_code(secret, current_step + 1));
        let too_old = format!("{:06}", totp_code(secret, current_step - 2));

        assert_eq!(verify_totp(secret, &prev, now), Some(current_step - 1));
        assert_eq!(verify_totp(secret, &cur, now), Some(current_step));
        assert_eq!(verify_totp(secret, &next, now), Some(current_step + 1));
        assert_eq!(verify_totp(secret, &too_old, now), None);
        assert_eq!(verify_totp(secret, "12345", now), None);
    }

    #[test]
    fn base32_roundtrips_and_rejects_invalid_characters() {
        let secret = b"aries-totp-secret-20";
        let encoded = base32_encode(secret);
        assert_eq!(base32_decode(&encoded).as_deref(), Some(secret.as_slice()));
        assert_eq!(
            base32_decode(&encoded.to_ascii_lowercase()).as_deref(),
            Some(secret.as_slice())
        );
        assert_eq!(base32_decode("INVALID!1"), None);
    }

    #[test]
    fn secret_encryption_roundtrips_and_detects_tampering() {
        let key = "aries-test-bootstrap-secret-0123456789";
        let secret = b"super-secret-totp-key";
        let encrypted = encrypt_secret(key, secret).expect("encrypt");
        assert!(!encrypted.contains("super-secret"));
        let decrypted = decrypt_secret(key, &encrypted).expect("decrypt");
        assert_eq!(decrypted, secret);

        // 篡改密文或 MAC 必须失败。
        let mut chars: Vec<char> = encrypted.chars().collect();
        let last = chars.len() - 1;
        chars[last] = if chars[last] == 'A' { 'B' } else { 'A' };
        let tampered: String = chars.into_iter().collect();
        assert!(decrypt_secret(key, &tampered).is_err());
        assert!(decrypt_secret("wrong-master-key-0123456789", &encrypted).is_err());
    }

    #[test]
    fn recovery_codes_format_and_normalize() {
        let codes = generate_recovery_codes(RECOVERY_CODE_COUNT).expect("generate codes");
        assert_eq!(codes.len(), RECOVERY_CODE_COUNT);
        for code in &codes {
            assert_eq!(code.len(), 9);
            assert_eq!(code.as_bytes()[4], b'-');
        }
        assert_eq!(normalize_recovery_code(" abcd-efgh "), "ABCDEFGH");
    }
}
