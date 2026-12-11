#![allow(clippy::items_after_test_module)]
//! Local plugin manifest / integrity helpers (plugin market subset).
//!
//! Manifests live in `plugins/*.json`:
//! `{"name":"...","version":"...","entry":"...","sha256":"..."}`.

use std::path::{Path, PathBuf};

fn manifest_dir() -> PathBuf {
    PathBuf::from("plugins")
}

/// SHA-256 of a file as lowercase hex.
pub fn sha256_file(path: &Path) -> Result<String, String> {
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    let digest = ring::digest::digest(&ring::digest::SHA256, &data);
    Ok(digest.as_ref().iter().map(|b| format!("{b:02x}")).collect())
}

pub fn verify(path: &str, expected: &str) -> Result<bool, String> {
    let actual = sha256_file(Path::new(path))?;
    Ok(actual.eq_ignore_ascii_case(expected.trim()))
}

pub fn list() -> Vec<serde_json::Value> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(manifest_dir()) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(mut value) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        value["manifest"] = serde_json::json!(path.display().to_string());
        out.push(value);
    }
    out.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    out
}

pub fn install(name: &str, manifest: &serde_json::Value) -> Result<serde_json::Value, String> {
    let name = name.trim();
    if name.is_empty() || name.contains(['/', '\\', '.']) {
        return Err("invalid plugin name".to_string());
    }
    for key in ["version", "entry"] {
        if manifest[key].as_str().unwrap_or("").is_empty() {
            return Err(format!("{key} is required"));
        }
    }
    std::fs::create_dir_all(manifest_dir()).map_err(|e| e.to_string())?;
    let path = manifest_dir().join(format!("{name}.json"));
    let mut stored = manifest.clone();
    stored["name"] = serde_json::json!(name);
    std::fs::write(
        &path,
        serde_json::to_vec_pretty(&stored).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    Ok(serde_json::json!({"code":0,"name":name,"manifest":path.display().to_string()}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_known_value() {
        let path = std::env::temp_dir().join(format!("m7s_plugin_{}.bin", std::process::id()));
        std::fs::write(&path, b"abc").unwrap();
        let digest = sha256_file(&path).unwrap();
        assert_eq!(
            digest,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert!(verify(&path.display().to_string(), &digest).unwrap());
        assert!(!verify(&path.display().to_string(), "00").unwrap());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn install_and_list_manifest() {
        let value = serde_json::json!({"version":"1.0.0","entry":"libdemo.so"});
        let out = install("unit-market", &value).unwrap();
        assert_eq!(out["name"], "unit-market");
        let found = list()
            .into_iter()
            .any(|v| v["name"] == "unit-market" && v["version"] == "1.0.0");
        assert!(found);
        let _ = std::fs::remove_file("plugins/unit-market.json");
    }
}

fn http_get(url: &str) -> Result<Vec<u8>, String> {
    use m7s_sdk::HttpClient;
    crate::http_client::HttpClientImpl.get(url)
}

fn registry_entries(body: &[u8]) -> Result<Vec<serde_json::Value>, String> {
    let value: serde_json::Value = serde_json::from_slice(body).map_err(|e| e.to_string())?;
    if let Some(list) = value.get("plugins").and_then(|v| v.as_array()) {
        return Ok(list.clone());
    }
    if let Some(list) = value.as_array() {
        return Ok(list.clone());
    }
    Ok(vec![value])
}

/// Fetch a remote plugin registry (`{"plugins":[...]}` or an array).
pub fn remote(url: &str) -> Result<Vec<serde_json::Value>, String> {
    let body = http_get(url)?;
    registry_entries(&body)
}

/// Install a manifest from a remote registry by plugin name, or from a direct
/// manifest URL when `name` is empty and the body is an object.
pub fn install_remote(url: &str, name: &str) -> Result<serde_json::Value, String> {
    let body = http_get(url)?;
    let entries = registry_entries(&body)?;
    let manifest = if name.is_empty() {
        entries
            .into_iter()
            .next()
            .ok_or_else(|| "empty registry".to_string())?
    } else {
        entries
            .into_iter()
            .find(|v| v["name"].as_str() == Some(name))
            .ok_or_else(|| format!("plugin {name} not found in registry"))?
    };
    let install_name = manifest["name"].as_str().unwrap_or(name);
    install(install_name, &manifest)
}
