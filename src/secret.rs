//! Optional at-rest encryption for device credentials.
//!
//! `M7S_SECRET_KEY` derives an AES-256-GCM key with SHA-256. Ciphertext is
//! stored as `enc:<nonce-b64>:<ciphertext-b64>`; legacy plaintext is read as-is.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use ring::rand::{SecureRandom, SystemRandom};

fn key() -> Option<LessSafeKey> {
    let secret = std::env::var("M7S_SECRET_KEY").ok()?;
    if secret.is_empty() {
        return None;
    }
    let digest = ring::digest::digest(&ring::digest::SHA256, secret.as_bytes());
    let key = UnboundKey::new(&AES_256_GCM, digest.as_ref()).ok()?;
    Some(LessSafeKey::new(key))
}

pub fn encrypt(value: &str) -> String {
    let Some(key) = key() else {
        return value.to_string();
    };
    let mut nonce_bytes = [0u8; 12];
    if SystemRandom::new().fill(&mut nonce_bytes).is_err() {
        return value.to_string();
    }
    let mut in_out = value.as_bytes().to_vec();
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);
    if key
        .seal_in_place_append_tag(nonce, Aad::empty(), &mut in_out)
        .is_err()
    {
        return value.to_string();
    }
    format!(
        "enc:{}:{}",
        STANDARD.encode(nonce_bytes),
        STANDARD.encode(in_out)
    )
}

pub fn decrypt(value: &str) -> String {
    let Some(rest) = value.strip_prefix("enc:") else {
        return value.to_string();
    };
    let Some((nonce_b64, data_b64)) = rest.split_once(':') else {
        return value.to_string();
    };
    let (Ok(nonce), Ok(mut data)) = (STANDARD.decode(nonce_b64), STANDARD.decode(data_b64)) else {
        return value.to_string();
    };
    if nonce.len() != 12 {
        return value.to_string();
    }
    let Some(key) = key() else {
        return value.to_string();
    };
    let nonce = Nonce::try_assume_unique_for_key(&nonce).ok();
    let Some(nonce) = nonce else {
        return value.to_string();
    };
    match key.open_in_place(nonce, Aad::empty(), &mut data) {
        Ok(plain) => String::from_utf8_lossy(plain).to_string(),
        Err(_) => value.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plaintext_passthrough_without_key() {
        assert_eq!(decrypt("plain"), "plain");
    }
}
