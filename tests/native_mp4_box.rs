use std::sync::Arc;

use m7s_rs::flv::FlvTag;
use m7s_rs::stream::StreamManager;

fn avc_config() -> Vec<u8> {
    // FLV AVC sequence header: 17 00 000000 + AVCDecoderConfigurationRecord
    let sps = [
        0x67, 0x42, 0x00, 0x1e, 0x95, 0xa8, 0x28, 0x0f, 0x00, 0x44, 0xfc, 0xb8, 0x08,
    ];
    let pps = [0x68, 0xce, 0x3c, 0x80];
    let mut v = vec![
        0x17, 0x00, 0x00, 0x00, 0x00, 0x01, 0x42, 0x00, 0x1e, 0xff, 0xe1,
    ];
    v.extend_from_slice(&(sps.len() as u16).to_be_bytes());
    v.extend_from_slice(&sps);
    v.push(1);
    v.extend_from_slice(&(pps.len() as u16).to_be_bytes());
    v.extend_from_slice(&pps);
    v
}

fn frame(key: bool, _ts: u32) -> Vec<u8> {
    let mut v = vec![if key { 0x17 } else { 0x27 }, 0x01, 0x00, 0x00, 0x00];
    v.extend_from_slice(&4u32.to_be_bytes());
    v.extend_from_slice(&[0x65, 1, 2, 3]);
    v
}

#[test]
fn native_mp4_box_is_readable() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let streams = StreamManager::new(10);
        let stream = streams.get_or_create("live", "box");
        stream.push(Arc::new(FlvTag::new(9, 0, avc_config())));
        stream.push(Arc::new(FlvTag::new(8, 0, vec![0xaf, 0x00, 0x12, 0x10])));
        for i in 0..5 {
            stream.push(Arc::new(FlvTag::new(9, i * 40, frame(i == 0, i * 40))));
            stream.push(Arc::new(FlvTag::new(8, i * 40, vec![0xaf, 0x01, 1, 2, 3])));
        }
        let path = m7s_rs::mp4::record_mp4_box(&streams, "live", "box", 1)
            .await
            .expect("record");
        let file = std::fs::File::open(&path).unwrap();
        let size = file.metadata().unwrap().len();
        let reader = std::io::BufReader::new(file);
        let mp4 = mp4::Mp4Reader::read_header(reader, size).expect("valid mp4");
        assert_eq!(mp4.tracks().len(), 2);
        assert!(size > 500);
        let _ = std::fs::remove_file(path);
    });
}
