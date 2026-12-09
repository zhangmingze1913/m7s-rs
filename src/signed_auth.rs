//! Monibuca v5 compatible publish/subscribe URL signing.
//!
//! secret = md5(key + streamPath + expire), expire is lowercase hex unix time.

use md5::{Digest, Md5};

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

pub fn sign(key: &str, stream_path: &str, expire: u64) -> String {
    let expire = format!("{expire:x}");
    let mut h = Md5::new();
    h.update(format!("{key}{stream_path}{expire}").as_bytes());
    hex(&h.finalize())
}

pub fn check(key: &str, stream_path: &str, expire_hex: &str, secret: &str) -> bool {
    let Ok(expire) = u64::from_str_radix(expire_hex, 16) else {
        return false;
    };
    if expire < crate::time::now_ms() as u64 / 1000 {
        return false;
    }
    sign(key, stream_path, expire) == secret
}

/// `None` when subscribe auth is disabled.
pub fn subscribe_key() -> Option<String> {
    std::env::var("M7S_SUBSCRIBE_KEY")
        .ok()
        .filter(|k| !k.is_empty())
}

pub fn publish_key() -> Option<String> {
    std::env::var("M7S_PUBLISH_KEY")
        .ok()
        .filter(|k| !k.is_empty())
}

/// Parse `expire=...&secret=...` from a request target query.
pub fn check_query(key: &str, stream_path: &str, target: &str) -> bool {
    let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
    let expire = q.split('&').find_map(|kv| kv.strip_prefix("expire="));
    let secret = q.split('&').find_map(|kv| kv.strip_prefix("secret="));
    match (expire, secret) {
        (Some(e), Some(s)) => check(key, stream_path, e, s),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn md5_signature_roundtrip() {
        let expire = crate::time::now_ms() as u64 / 1000 + 60;
        let secret = sign("key", "live/test", expire);
        assert_eq!(secret.len(), 32);
        assert!(check("key", "live/test", &format!("{expire:x}"), &secret));
        assert!(!check(
            "other",
            "live/test",
            &format!("{expire:x}"),
            &secret
        ));
        assert!(!check("key", "live/other", &format!("{expire:x}"), &secret));
    }

    #[test]
    fn expired_rejected() {
        let expire = 1u64;
        let secret = sign("key", "live/test", expire);
        assert!(!check("key", "live/test", "1", &secret));
    }
}
