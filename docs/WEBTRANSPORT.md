# WebTransport

## 服务端

- UDP `0.0.0.0:4443`，QUIC + HTTP/3（`web-transport-quinn`）；
- TLS 证书：默认测试证书，可用 `M7S_WEBTRANSPORT_CERT` / `M7S_WEBTRANSPORT_KEY` 覆盖；
- 支持：
  - WebTransport CONNECT；
  - datagram 回显与 MPEG-TS datagram 入流；
  - 双向/单向 stream 的 MPEG-TS 入流；
  - egress 推流到远端 WebTransport 服务。

## 入流

客户端把 MPEG-TS 发送到 `https://<host>:4443/live/<name>`：

- datagram：`examples/wt_ts.rs`；
- stream：`examples/wt_stream.rs`；
- 服务端复用 `srt::TsDemux` 将 H.264/AAC 转为 FLV tags，推入 `live/<name>`。

```text
ffmpeg -i http://127.0.0.1:8180/flv/live/wt.flv -t 1 -f null -
```

## 出流

```text
GET /api/webtransport/push?stream=live/src&url=https://host:4443/live/out
```

从 stream 读取 tags，经 HLS Segmenter 生成 MPEG-TS，按 1200B 分片发送。

## 测试

```text
tests/webtransport.rs  datagram/stream/egress
```

## 限制

- 浏览器端 WebTransport SDK 未纳入本仓库；
- 可靠媒体建议使用 stream，datagram 可能丢包；
- 证书自动化为部署侧责任。
