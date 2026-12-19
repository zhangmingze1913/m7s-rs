# m7s-rs 1.0 FAQ

## 1. 为什么新观众加入 HTTP-FLV 后要等一会儿才有画面？

服务端从关键帧开始发送视频；如果当前缓存里没有关键帧（GOP 超过 `gop_cache`），
会等待下一个关键帧。可：

- 增大 `server.gop_cache`；
- 缩短编码器 GOP；
- 使用支持快速起播的编码配置。

## 2. `gop_cache` 应该设多大？

- 默认 256 tag，约 10 s@25fps；
- 常见 2–4 s GOP 足够；
- 长 GOP/低帧率按 `GOP 秒数 × fps` 设置，并考虑每流内存。

## 3. 流什么时候会被删除？

以下同时满足时按 `server.idle_timeout`（默认 30 s）删除：

- 没有观众；
- 没有新帧；
- 流未暂停。

paused 流不会被 idle 清理。

## 4. 为什么还有 API 返回 501？

`tcpdump` 已支持有界抓包（`/debug/api/tcpdump`，admin；需主机安装 tcpdump 与抓包权限）——无二进制时返回 501；
RTP/PS 的 send/receive 已在 v1.3.0 实现，stress API 已在 v1.4.0 实现。
详见 `API_UNSUPPORTED_2026-12-13.md`。

## 5. GB28181 接口能用吗？

路由与内存管理模型可用；真实 SIP 设备/平台级联未在当前环境验证，
见 `GB28181_VALIDATION_2026-12-13.md`。

## 6. 支持哪些播放协议？

RTMP、HTTP-FLV、HLS、WebRTC(WHEP)、WHIP、SRT、RTSP 等，按配置启用。

## 7. 如何看实时指标？

- `/api/summary`、`/api/streams`、`/api/sysinfo`；
- 延迟 p99 在 stream 详情；
- 建议采集 fd/RSS/streams 趋势。

## 8. RSS 偏高怎么办？

- 降低 `gop_cache`；
- 减少观众/流数量；
- 检查录像、转码、缓存；
- 1.0 默认 256 较 500 已降低约 35% 内存。

## 9. 如何启用鉴权？

```toml
[auth]
api_token = "change-me"
publish_key = "change-me"
```

或使用 JWT（`M7S_JWT_SECRET`）。

## 10. 如何构建 musl/容器版本？

```bash
cargo build --release --target x86_64-unknown-linux-musl -p m7s-rs
```

容器参考 `Dockerfile` / `deploy/k8s`。

## 11. 测试失败怎么办？

先单独运行失败测试；全量测试要求 373 passed。已知历史偶发失败已通过
QUIC 就绪轮询修复。

## v1.25.0：WHEP 还慢吗？

- 不再慢：v1.25 修复了 WHEP HTTP handler 等 ICE 连接后才关闭响应连接、代理等待 EOF 才转发 answer 的根因；实测全新 WHEP 2,659 ms（fetch-done 146 ms），WHIP-first 后 WHEP 152 ms，适配层 prewarm 165 ms / play 155 ms / subscribe 142 ms。历史 v1.18–v1.23 的 15 s 记录保留为历史；详见 `docs/OPTIMIZATION_1_25_0_2026-12-19.md`。
- 浏览器 WHIP 推流请使用适配层/设置 H.264（适配层 `whipPublish` 已自动设置 `setCodecPreferences`）；直接 POST SDP 仅协商 VP8 视频仍不支持；音频 Opus→AAC 自动转换。