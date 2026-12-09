# m7s-rs 最终交付摘要（2026-12-09）

对标：Monibuca v5（`../monibuca`，Go/AGPL）+ v6 功能/性能指标；
实现：独立 Rust workspace（MIT），已推送 GitHub。

仓库：https://github.com/zhangmingze1913/m7s-rs
标签：[v0.4.1](https://github.com/zhangmingze1913/m7s-rs/releases/tag/v0.4.1)（含 v0.1.0 / v0.2.0 / v0.3.0 / v0.4.0）

## 1. 已实现并验证

| 能力 | 证据 |
|---|---|
| RTMP 推/拉 | 10K 真实 RTMP；H265/AV1/VP9 RTMP 播放 |
| HTTP-FLV | 20K 观众 20000/20000；10K 60s 稳定无泄漏；H265/AV1/VP9 播放 |
| HLS | TS/fMP4、LL-HLS、AES-128、VOD；H265 VOD hevc+aac |
| RTSP | H264/H265 推流 + 拉流 + AAC |
| SRT | listener/caller push + AAC |
| WebRTC | WHEP 单/双轨（Pion）、WHIP H264 推流（Pion） |
| WebTransport | listener/egress 测试 |
| GB28181 | 外部设备 REGISTER/Catalog/PTZ/回放 INVITE/ACK；RTP-PS→H264 解码 |
| ONVIF | 服务端 SOAP/WS-Discovery；客户端 add/profile/StreamUri/PTZ + RTSP pull |
| 录制 | MP4（H264/H265/AV1/VP9 + AAC）、FLV、HLS、fMP4、VOD |
| 集群 | QUIC relay/failover、HTTP-FLV relay |
| K8s | 3 节点 k3s、3 副本跨节点、NodePort、Pod 自愈 |
| 编解码 | H264/H265/AV1/VP9 + AAC；Enhanced-RTMP fourcc |
| API/MCP | 25 MCP 工具、MCP SSE、/events SSE、/jessica、/extract、/snap、/download |
| 安全 | Bearer/X-API-Token/?token、JWT、租户配额、签名 URL |
| 性能 | Windows 20K 流+20K 观众全通过（RSS 1113.8MiB，CPU 8.16s）；20K 观众 RSS 19.9MiB |

## 2. 质量门

```text
cargo fmt --all -- --check              exit 0
cargo test --workspace                  exit 0, 277 passed
cargo clippy --workspace --all-targets  exit 0, 0 warning
perf_gate -Viewers 10000                PASS
Web SDK / Admin tests                   sdk_ok / react_admin_ok
CI                                      Windows + Linux job
```

## 3. 明确未完成/外部依赖

- RTSP AV1/VP9 视频（客户端/封装未验证）；
- preview/cascade protobuf/vmlog/hiksdk（v5 插件，外部或厂商依赖）；
- 真实摄像机（GB28181/ONVIF 实机）、真实 PS 音视频媒体；
- SVC、100K 观众（需多主机）、原生 H.264/AAC 编码；
- 在线计费（多租户基础已实现）。

详细差异见 [FINAL_PARITY_REPORT_2026-12-09.md](FINAL_PARITY_REPORT_2026-12-09.md)、
[REMAINING_GAPS.md](REMAINING_GAPS.md)、[ACCEPTANCE_MATRIX.md](ACCEPTANCE_MATRIX.md)。

## 4. 结论

核心协议、编解码、录制、代理、集群、K8s、外部设备仿真与性能目标已完成并验证；
剩余项多为真实硬件、厂商 SDK 或大规模多机环境，当前不宣称业务功能已 100% 1:1。

## 性能优化（v0.4.0）

- HTTP-FLV Hub 共享批缓冲 + 可写 socket 直写 + ≥128 观众时 1ms 合并写；
- 干净环境 10K 观众真实推流 A/B：CPU 4.54s → 3.09s（约 -31.9%），
  连接 10000/10000；20K 观众 20000/20000（CPU 11.38s）；
- 帧写微基准：dispatch 约 102ns/帧，序列化约 189ns/帧；
- 详见 [PERF_OPTIMIZATION_2026-12-09.md](PERF_OPTIMIZATION_2026-12-09.md)。
## 性能优化补充（v0.4.1）

- 增加 Hub 投递延迟采样，10K 观众 p99 约 20.4–21.0ms；
- 同轮 A/B：基线 6.42s -> 优化 4.80s（约 -25.2%），10000/10000；
- 低延迟模式 `M7S_FLV_HUB_BATCH_MS=0`：p99 6.2–9.5ms，CPU 约 6.8s。
## 20K 观众活跃路径（v0.4.7）

- 20000/20000 成功，CPU 16.42s，RSS 76.9 MiB（连接关闭后采样），p99 7.3ms；\n- 稳态内存见 PERF_OPTIMIZATION 第 17 节（10K 约 1.4GiB，随 Hub 缓冲上限变化）。
- 相比基线 RSS 1236.2 MiB：下降约 93.8%。