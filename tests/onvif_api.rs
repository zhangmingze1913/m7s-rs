use m7s_rs::cluster::Cluster;
use m7s_rs::config::{ClusterConfig, HlsConfig};
use m7s_rs::hls::HlsManager;
use m7s_rs::http::{AppState, run as http_run};
use m7s_rs::stream::StreamManager;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

async fn request(port: u16, method: &str, path: &str) -> (u16, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let req = format!("{method} {path} HTTP/1.1\r\nHost: t\r\nContent-Length: 0\r\n\r\n");
    s.write_all(req.as_bytes()).await.unwrap();
    let mut buf = Vec::new();
    s.read_to_end(&mut buf).await.unwrap();
    let text = String::from_utf8_lossy(&buf).to_string();
    let status = text
        .split_whitespace()
        .nth(1)
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let body = text
        .split_once("\r\n\r\n")
        .map(|(_, b)| b.to_string())
        .unwrap_or_default();
    (status, body)
}

#[test]
fn onvif_v6_device_aliases() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let streams = StreamManager::new(10);
            let state = AppState {
                streams: streams.clone(),
                cluster: Cluster::new(
                    ClusterConfig {
                        enabled: false,
                        ..ClusterConfig::default()
                    },
                    StreamManager::new(10),
                ),
                hls: HlsManager::new(streams, HlsConfig::default()),
                node_id: "onvif".to_string(),
                api_token: String::new(),
            };
            tokio::spawn(http_run(listener, state));
            let (status, body) = request(port, "GET", "/onvif/api/list").await;
            assert_eq!(status, 200, "{body}");
            assert!(body.contains("\"list\""), "{body}");
            let endpoint = "http://127.0.0.1:9/onvif/device_service";
            let path = format!(
                "/onvif/api/adddevice?endpoint={}&user=u&password=p",
                endpoint.replace(':', "%3A").replace('/', "%2F")
            );
            let (status, body) = request(port, "POST", &path).await;
            assert_eq!(status, 200, "{body}");
            assert!(body.contains("\"code\":0"), "{body}");
            let encoded = endpoint.replace(':', "%3A").replace('/', "%2F");
            let (status, body) = request(
                port,
                "POST",
                &format!("/onvif/api/deldevice?endpoint={encoded}"),
            )
            .await;
            assert_eq!(status, 200, "{body}");
            assert!(body.contains("removed"), "{body}");

            // Imaging service: fake SOAP endpoint.
            let fake = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let fake_addr = fake.local_addr().unwrap();
            tokio::spawn(async move {
                let (mut s, _) = fake.accept().await.unwrap();
                let mut buf = vec![0u8; 8192];
                let n = s.read(&mut buf).await.unwrap();
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                assert!(req.starts_with("POST /onvif/imaging_service"), "{req}");
                assert!(req.contains("GetImagingSettings"), "{req}");
                let xml = "<s:Envelope xmlns:s=\"http://www.w3.org/2003/05/soap-envelope\" xmlns:timg=\"http://www.onvif.org/ver20/imaging/wsdl\" xmlns:tt=\"http://www.onvif.org/ver10/schema\"><s:Body><timg:GetImagingSettingsResponse><timg:ImagingSettings><tt:Brightness>50</tt:Brightness></timg:ImagingSettings></timg:GetImagingSettingsResponse></s:Body></s:Envelope>";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{xml}",
                    xml.len()
                );
                s.write_all(resp.as_bytes()).await.unwrap();
            });
            let endpoint = format!("http://{fake_addr}/onvif/device_service");
            let path = format!("/onvif/api/adddevice?endpoint={endpoint}");
            let (status, body) = request(port, "POST", &path).await;
            assert_eq!(status, 200, "{body}");
            let service = format!("http://{fake_addr}/onvif/imaging_service");
            let path = format!(
                "/onvif/api/imageProfile?endpoint={endpoint}&serviceUrl={service}&profileToken=t1"
            );
            let (status, body) = request(port, "GET", &path).await;
            assert_eq!(status, 200, "{body}");
            assert!(
                body.contains("ImagingSettings") && body.contains("50"),
                "{body}"
            );
        });
}
