//! Snapshot endpoint adapter: capture via RTSP + optional bitmap watermark.

use std::path::PathBuf;

use image::{Rgb, RgbImage};

pub async fn capture(app: &str, name: &str) -> Result<PathBuf, String> {
    let url = format!("rtsp://127.0.0.1:8554/{app}/{name}");
    let path = PathBuf::from(format!("data/snapshot/{app}_{name}.jpg"));
    let out = path.clone();
    tokio::task::spawn_blocking(move || m7s_plugin_snap::capture(&url, &out))
        .await
        .map_err(|e| e.to_string())??;
    if !m7s_plugin_snap::is_jpeg(&path) {
        return Err("snapshot is not JPEG".to_string());
    }
    Ok(path)
}

pub async fn capture_with_watermark(
    app: &str,
    name: &str,
    text: Option<&str>,
) -> Result<PathBuf, String> {
    let path = capture(app, name).await?;
    if let Some(text) = text.filter(|t| !t.is_empty()) {
        let out = path.clone();
        let text = text.to_string();
        tokio::task::spawn_blocking(move || watermark_file(&out, &text))
            .await
            .map_err(|e| e.to_string())??;
    }
    record_snapshot(app, name, &path);
    Ok(path)
}

fn index_path() -> PathBuf {
    PathBuf::from("data/snapshot/index.jsonl")
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn record_snapshot(app: &str, name: &str, path: &std::path::Path) {
    let entry = serde_json::json!({
        "stream": format!("{app}/{name}"),
        "path": path.display().to_string(),
        "ts": now_ms(),
    });
    if let Some(dir) = index_path().parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    use std::io::Write;
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(index_path())
    {
        let _ = writeln!(file, "{entry}");
    }
}

fn load_index() -> Vec<serde_json::Value> {
    std::fs::read_to_string(index_path())
        .map(|text| {
            text.lines()
                .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
                .collect()
        })
        .unwrap_or_default()
}

/// Query snapshot history by stream and timestamp range (milliseconds).
pub fn history(
    stream: Option<&str>,
    start_ms: Option<u64>,
    end_ms: Option<u64>,
    limit: usize,
) -> Vec<serde_json::Value> {
    let limit = limit.clamp(1, 1000);
    let mut rows: Vec<serde_json::Value> = load_index()
        .into_iter()
        .filter(|v| {
            stream.is_none_or(|s| v["stream"].as_str() == Some(s))
                && start_ms.is_none_or(|s| v["ts"].as_u64().unwrap_or(0) >= s)
                && end_ms.is_none_or(|e| v["ts"].as_u64().unwrap_or(0) <= e)
        })
        .collect();
    rows.reverse();
    rows.truncate(limit);
    rows
}

/// Delete one snapshot file and its index entry.
pub fn delete(path: &str) -> bool {
    let file = std::path::Path::new(path);
    let removed_file = file.exists() && std::fs::remove_file(file).is_ok();
    let rows = load_index();
    let kept: Vec<serde_json::Value> = rows
        .into_iter()
        .filter(|v| v["path"].as_str() != Some(path))
        .collect();
    let _ = std::fs::write(
        index_path(),
        kept.iter().map(|v| format!("{v}\n")).collect::<String>(),
    );
    removed_file
}

/// Batch capture: returns `(stream, path)` or error text per entry.
pub async fn capture_batch(
    streams: &[(String, String)],
    text: Option<&str>,
) -> Vec<serde_json::Value> {
    let mut out = Vec::new();
    for (app, name) in streams {
        match capture_with_watermark(app, name, text).await {
            Ok(path) => out.push(serde_json::json!({
                "stream": format!("{app}/{name}"),
                "path": path,
            })),
            Err(e) => out.push(serde_json::json!({
                "stream": format!("{app}/{name}"),
                "error": e,
            })),
        }
    }
    out
}

/// 5×7 bitmap digits/punctuation used for the watermark (ASCII only).
const GLYPHS: &[(char, [u8; 7])] = &[
    (
        '0',
        [
            0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110,
        ],
    ),
    (
        '1',
        [
            0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
        ],
    ),
    (
        '2',
        [
            0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111,
        ],
    ),
    (
        '3',
        [
            0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110,
        ],
    ),
    (
        '4',
        [
            0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010,
        ],
    ),
    (
        '5',
        [
            0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110,
        ],
    ),
    (
        '6',
        [
            0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110,
        ],
    ),
    (
        '7',
        [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000,
        ],
    ),
    (
        '8',
        [
            0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110,
        ],
    ),
    (
        '9',
        [
            0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100,
        ],
    ),
    (
        ':',
        [
            0b00000, 0b00100, 0b00100, 0b00000, 0b00100, 0b00100, 0b00000,
        ],
    ),
    (
        '-',
        [
            0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000,
        ],
    ),
    (
        '.',
        [
            0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100,
        ],
    ),
    (
        '/',
        [
            0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000,
        ],
    ),
    (' ', [0; 7]),
];

fn glyph(c: char) -> [u8; 7] {
    let c = c.to_ascii_uppercase();
    GLYPHS
        .iter()
        .find(|(ch, _)| *ch == c)
        .map(|(_, rows)| *rows)
        .unwrap_or([0; 7])
}

/// Draw `text` on the bottom-right corner of a JPEG. The bitmap font covers
/// digits, `: - . /` and spaces; unsupported chars render blank.
pub fn watermark_file(path: &std::path::Path, text: &str) -> Result<(), String> {
    let mut img = image::open(path).map_err(|e| e.to_string())?.to_rgb8();
    draw_watermark(&mut img, text, 2);
    img.save(path).map_err(|e| e.to_string())
}

pub fn draw_watermark(img: &mut RgbImage, text: &str, scale: u32) {
    let scale = scale.clamp(1, 8);
    let chars: Vec<char> = text.chars().collect();
    let glyph_w = 6 * scale;
    let glyph_h = 8 * scale;
    let text_w = glyph_w * chars.len() as u32;
    let pad = 4 * scale;
    if text_w + pad * 2 >= img.width() || glyph_h + pad * 2 >= img.height() {
        return;
    }
    let x0 = img.width() - text_w - pad * 2;
    let y0 = img.height() - glyph_h - pad * 2;
    for y in y0..y0 + glyph_h + pad {
        for x in x0..x0 + text_w + pad {
            let p = img.get_pixel_mut(x, y);
            *p = Rgb([0, 0, 0]);
        }
    }
    for (i, ch) in chars.iter().enumerate() {
        let rows = glyph(*ch);
        for (row, bits) in rows.iter().enumerate() {
            for col in 0..5u32 {
                if bits & (1 << (4 - col)) != 0 {
                    for dy in 0..scale {
                        for dx in 0..scale {
                            let x = x0 + pad / 2 + i as u32 * glyph_w + col * scale + dx;
                            let y = y0 + pad / 2 + row as u32 * scale + dy;
                            img.put_pixel(x, y, Rgb([255, 255, 255]));
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watermark_changes_pixels() {
        let mut img = RgbImage::from_pixel(200, 100, Rgb([10, 20, 30]));
        draw_watermark(&mut img, "12:34", 2);
        let white = img.pixels().filter(|p| p.0 == [255, 255, 255]).count();
        let black = img.pixels().filter(|p| p.0 == [0, 0, 0]).count();
        assert!(white > 10, "white={white}");
        assert!(black > 10, "black={black}");
    }

    #[test]
    fn watermark_file_roundtrip() {
        let path = std::env::temp_dir().join(format!("m7s_wm_{}.jpg", std::process::id()));
        RgbImage::from_pixel(120, 80, Rgb([1, 2, 3]))
            .save(&path)
            .unwrap();
        watermark_file(&path, "9-9").unwrap();
        let img = image::open(&path).unwrap().to_rgb8();
        assert!(img.pixels().any(|p| p.0 == [255, 255, 255]));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn history_and_delete() {
        let path = std::env::temp_dir().join(format!("m7s_snap_hist_{}.jpg", std::process::id()));
        std::fs::write(&path, b"x").unwrap();
        record_snapshot("live", "hist", &path);
        let rows = history(Some("live/hist"), None, None, 10);
        assert!(!rows.is_empty());
        assert!(rows[0]["path"].as_str().unwrap().contains("m7s_snap_hist_"));
        assert!(delete(&path.display().to_string()));
        let after = history(Some("live/hist"), None, None, 10);
        assert!(after.iter().all(|v| v["path"] != rows[0]["path"]));
    }
}
