pub use m7s_plugin_gb28181::*;

use std::path::Path;

/// Convert a PS download to MP4. Uses an available FFmpeg for a standard MP4
/// remux and falls back to the built-in fragmented MP4 packer.
pub fn convert_ps_to_mp4(input: &Path, output: &Path) -> anyhow::Result<(u64, u32)> {
    let data = std::fs::read(input)?;
    let (parts, videos, _) =
        m7s_plugin_gb28181::ps_flv::ps_tags(&data).map_err(|e| anyhow::anyhow!(e.to_string()))?;
    let _ = m7s_plugin_mp4::record(&input.display().to_string(), output, 86_400);
    if m7s_plugin_mp4::is_mp4(output) {
        return Ok((std::fs::metadata(output)?.len(), videos));
    }
    let tags: Vec<crate::flv::FlvTag> = parts
        .into_iter()
        .map(|(kind, timestamp, data)| crate::flv::FlvTag::new(kind, timestamp, data))
        .collect();
    let (init, segments) =
        crate::fmp4::pack_all(&tags).ok_or_else(|| anyhow::anyhow!("cannot build fMP4 from PS"))?;
    let mut out = init;
    for segment in segments {
        out.extend_from_slice(&segment.data);
    }
    std::fs::write(output, &out)?;
    Ok((out.len() as u64, videos))
}

#[cfg(test)]
mod tests {
    #[test]
    fn synthetic_ps_to_fmp4() {
        let sps = [0x67, 0x42, 0x00, 0x1e, 0xaa, 0xbb];
        let pps = [0x68, 0xce, 0x3c, 0x80];
        let idr = [0x65, 1, 2, 3, 4];
        let mut video = vec![0, 0, 1];
        video.extend_from_slice(&sps);
        video.extend_from_slice(&[0, 0, 1]);
        video.extend_from_slice(&pps);
        video.extend_from_slice(&[0, 0, 1]);
        video.extend_from_slice(&idr);
        let ps = m7s_plugin_gb28181::ps::PsMuxer::default().pack(9000, &video, None, None);
        let dir = std::env::temp_dir();
        let input = dir.join(format!("gb_mp4_{}.ps", std::process::id()));
        let output = dir.join(format!("gb_mp4_{}.mp4", std::process::id()));
        std::fs::write(&input, &ps).unwrap();
        let (bytes, videos) = super::convert_ps_to_mp4(&input, &output).unwrap();
        assert!(bytes > 16);
        assert_eq!(videos, 1);
        let mp4 = std::fs::read(&output).unwrap();
        assert_eq!(&mp4[4..8], b"ftyp");
        let _ = std::fs::remove_file(input);
        let _ = std::fs::remove_file(output);
    }
}
