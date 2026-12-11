use std::io::{Read, Write};
use std::time::Duration;

#[test]
fn remote_registry_and_install() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let body = r#"{"plugins":[{"name":"remote-demo","version":"1.2.3","entry":"libremote.so"}]}"#;
    let server = std::thread::spawn(move || {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        for _ in 0..2 {
            let mut stream = loop {
                match listener.accept() {
                    Ok((s, _)) => break s,
                    Err(_) if std::time::Instant::now() < deadline => {
                        std::thread::sleep(Duration::from_millis(10))
                    }
                    Err(e) => panic!("accept: {e}"),
                }
            };
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf);
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
        }
    });
    let url = format!("http://127.0.0.1:{port}/registry.json");
    let list = m7s_rs::plugin_market::remote(&url).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["name"], "remote-demo");
    let installed = m7s_rs::plugin_market::install_remote(&url, "remote-demo").unwrap();
    assert_eq!(installed["name"], "remote-demo");
    assert!(std::path::Path::new("plugins/remote-demo.json").exists());
    server.join().unwrap();
    let _ = std::fs::remove_file("plugins/remote-demo.json");
}
