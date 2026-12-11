use std::time::Duration;

#[test]
fn forwards_udp_rtp_with_ssrc_filter() {
    let target = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    target
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let target_addr = target.local_addr().unwrap().to_string();
    let id = m7s_rs::rtp_forward::start_udp("127.0.0.1:0", &target_addr, 0x11223344).unwrap();
    let list = m7s_rs::rtp_forward::list();
    let source = list["data"]["list"][0]["source"]
        .as_str()
        .unwrap()
        .parse::<std::net::SocketAddr>()
        .unwrap();

    let sender = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let mut rtp = vec![0x80, 96, 0, 1, 0, 0, 0, 0, 0x11, 0x22, 0x33, 0x44];
    rtp.extend_from_slice(b"payload");
    sender.send_to(&rtp, source).unwrap();
    let mut buf = [0u8; 128];
    let (n, _) = target.recv_from(&mut buf).unwrap();
    assert_eq!(&buf[..n], &rtp);

    // Wrong SSRC must be filtered out.
    let mut other = rtp.clone();
    other[8..12].copy_from_slice(&[0x55, 0x66, 0x77, 0x88]);
    sender.send_to(&other, source).unwrap();
    assert!(target.recv_from(&mut buf).is_err());

    assert!(m7s_rs::rtp_forward::stop(id));
    assert!(!m7s_rs::rtp_forward::stop(id));
}
