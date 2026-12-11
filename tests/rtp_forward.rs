use std::time::Duration;

#[test]
fn forwards_udp_rtp_with_ssrc_filter() {
    let target = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    target
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let target_addr = target.local_addr().unwrap().to_string();
    let id = m7s_rs::rtp_forward::start(
        "udp://127.0.0.1:0",
        &format!("udp://{target_addr}"),
        0x11223344,
        0,
    )
    .unwrap();
    let source = source_for(id);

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

fn source_for(id: u64) -> std::net::SocketAddr {
    let list = m7s_rs::rtp_forward::list();
    list["data"]["list"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["id"].as_u64() == Some(id))
        .unwrap()["source"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap()
}

#[test]
fn forwards_udp_to_tcp() {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let target = listener.local_addr().unwrap();
    listener.set_nonblocking(true).unwrap();
    let id =
        m7s_rs::rtp_forward::start("udp://127.0.0.1:0", &format!("tcp://{target}"), 0, 0).unwrap();
    let source = source_for(id);
    let sender = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let mut rtp = vec![0x80, 96, 0, 1, 0, 0, 0, 0, 1, 2, 3, 4];
    rtp.extend_from_slice(b"tcp");
    sender.send_to(&rtp, source).unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    let mut stream = loop {
        match listener.accept() {
            Ok((s, _)) => break s,
            Err(_) if std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(20))
            }
            Err(e) => panic!("accept: {e}"),
        }
    };
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(2)))
        .unwrap();
    let mut len = [0u8; 2];
    stream.read_exact(&mut len).unwrap();
    let mut packet = vec![0u8; u16::from_be_bytes(len) as usize];
    stream.read_exact(&mut packet).unwrap();
    assert_eq!(packet, rtp);
    let _ = stream.write_all(&[]);
    assert!(m7s_rs::rtp_forward::stop(id));
}

#[test]
fn forwards_tcp_to_udp() {
    use std::io::Write;
    let target = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    target
        .set_read_timeout(Some(std::time::Duration::from_secs(2)))
        .unwrap();
    let target_addr = target.local_addr().unwrap();
    let id = m7s_rs::rtp_forward::start("tcp://127.0.0.1:0", &format!("udp://{target_addr}"), 0, 0)
        .unwrap();
    let source = source_for(id);
    let mut stream = std::net::TcpStream::connect(source).unwrap();
    let mut rtp = vec![0x80, 96, 0, 1, 0, 0, 0, 0, 5, 6, 7, 8];
    rtp.extend_from_slice(b"udp");
    stream.write_all(&(rtp.len() as u16).to_be_bytes()).unwrap();
    stream.write_all(&rtp).unwrap();
    let mut buf = [0u8; 128];
    let (n, _) = target.recv_from(&mut buf).unwrap();
    assert_eq!(&buf[..n], &rtp);
    assert!(m7s_rs::rtp_forward::stop(id));
}

#[test]
fn forwards_tcp_to_tcp() {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let target = listener.local_addr().unwrap();
    listener.set_nonblocking(true).unwrap();
    let id =
        m7s_rs::rtp_forward::start("tcp://127.0.0.1:0", &format!("tcp://{target}"), 0, 0).unwrap();
    let source = source_for(id);
    let mut input = std::net::TcpStream::connect(source).unwrap();
    let mut rtp = vec![0x80, 96, 0, 1, 0, 0, 0, 0, 9, 10, 11, 12];
    rtp.extend_from_slice(b"tcp2tcp");
    input.write_all(&(rtp.len() as u16).to_be_bytes()).unwrap();
    input.write_all(&rtp).unwrap();

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    let mut output = loop {
        match listener.accept() {
            Ok((s, _)) => break s,
            Err(_) if std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(20))
            }
            Err(e) => panic!("accept: {e}"),
        }
    };
    output
        .set_read_timeout(Some(std::time::Duration::from_secs(2)))
        .unwrap();
    let mut len = [0u8; 2];
    output.read_exact(&mut len).unwrap();
    let mut packet = vec![0u8; u16::from_be_bytes(len) as usize];
    output.read_exact(&mut packet).unwrap();
    assert_eq!(packet, rtp);
    assert!(m7s_rs::rtp_forward::stop(id));
}

#[test]
fn rewrites_target_ssrc() {
    let target = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    target
        .set_read_timeout(Some(std::time::Duration::from_secs(2)))
        .unwrap();
    let target_addr = target.local_addr().unwrap();
    let id = m7s_rs::rtp_forward::start(
        "udp://127.0.0.1:0",
        &format!("udp://{target_addr}"),
        0,
        0xAAAABBBB,
    )
    .unwrap();
    let source = source_for(id);
    let sender = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let mut rtp = vec![0x80, 96, 0, 1, 0, 0, 0, 0, 0x11, 0x11, 0x11, 0x11];
    rtp.extend_from_slice(b"rewrite");
    sender.send_to(&rtp, source).unwrap();
    let mut buf = [0u8; 128];
    let (n, _) = target.recv_from(&mut buf).unwrap();
    assert_eq!(&buf[8..12], &[0xAA, 0xAA, 0xBB, 0xBB]);
    assert_eq!(&buf[12..n], b"rewrite");
    assert!(m7s_rs::rtp_forward::stop(id));
}
