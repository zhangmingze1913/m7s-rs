# SRT

## 配置

```toml
[srt]
enabled = true
listen = "0.0.0.0:6000"   # 默认 6000，与 WebRTC 9000-9100 错开
passphrase = ""           # 10..79 字节时启用 AES
latency_ms = 120
```

## 已实现

- HSv5 caller/listener、stream_id、live 数据；
- MPEG-TS 解复用（PAT/PMT/PES → H.264/AAC → FLV tags → StreamManager）；
- 推流接收（publish）与转发（egress）；
- AES passphrase 加密；
- HTTP 入口：`GET /api/srt/push?stream=live/src&url=srt://host:6000&id=live/out`。

## 推流示例

```bash
ffmpeg -re -f lavfi -i testsrc=size=320x240:rate=25 -t 5 \
  -c:v libx264 -preset ultrafast -tune zerolatency -pix_fmt yuv420p \
  -f mpegts "srt://127.0.0.1:6000?streamid=live/test"
```

播放：`http://127.0.0.1:8180/flv/live/test.flv`。

加密：

```bash
M7S_SRT_PASSPHRASE=secret12345 ./m7s-rs --config config/server.toml
ffmpeg ... -f mpegts "srt://127.0.0.1:6000?streamid=live/enc&passphrase=secret12345"
```

## 测试

```text
tests/srt_publish.rs     SRT 推流 → 流可读
tests/srt_egress.rs      egress 推送
tests/srt_encrypted.rs   加密流
```

## 限制

- 未做真实第三方广播设备联调；
- 不支持 SRT 文件/双向模式；
- 传输参数（latency/bandwidth）仅配置子集。
