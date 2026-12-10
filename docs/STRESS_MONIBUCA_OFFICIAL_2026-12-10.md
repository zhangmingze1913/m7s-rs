# 官方 Monibuca stress + Go v5 SDK 兼容/性能测试（2026-12-10）

## 1. 工具与来源

| 工具 | 来源 | 用途 |
|---|---|---|
| Monibuca stress | `https://download.m7s.live/beta/stress_v6_windows_amd64.zip`（官方文档 `/guides/stress/`） | 独立压测：多协议推流/拉流 |
| Go v5 SDK/插件 | `m7s.live/v5`，分支 `v5`（本地 `tools/monibuca-v5`） | 用官方 Go 框架的 RTMP client 从本服务器拉流 |
| Go 工具链 | Go 1.24.10（`GOTOOLCHAIN=go1.24.10`） | 构建 Go v5 client |
| 服务端 | `target/release/m7s-rs-perf.exe`，`config/perf_stress.toml` | 被测 m7s-rs |

stress 使用官方文档推荐的独立进程方式；未使用 ffmpeg 作为压测客户端。
正式版 `bin` 路径当前 404，使用官方提供的 `beta` 包；包内为 `stress.exe` + `config.yaml`。

## 2. 干净环境协议

脚本：[scripts/perf_monibuca_stress.ps1](../scripts/perf_monibuca_stress.ps1)

1. 结束所有 `m7s-rs*`、`stress`、`ffmpeg` 残留进程；
2. 确认 8180 无监听，否则拒绝测试；
3. 扩大 Windows 动态端口（20000–59999）；
4. 启动全新 release 进程；
5. 启动官方 stress 控制台（默认 8787）；
6. 通过官方 API 启动推流，**等待 push active 达到目标**；
7. 再启动拉流，等待 pull active；
8. 保持一段时间后采样服务端 RSS/CPU（5 秒窗口）与 stress 状态；
9. 结束进程并恢复端口范围。

## 3. 官方 stress 测试结果

### 3.1 100 路 RTMP 推流 + 100 路 HTTP-FLV 拉流

单进程官方 stress，`live/stress_0` 源，FLV 文件 `data/bench/h264a.flv`：

| 指标 | 值 |
|---|---|
| push active / failed | 100 / 0 |
| pull active / failed | 100 / 0 |
| push 码率 | 约 11.18 Mbps |
| pull 码率 | 约 10.96 Mbps |
| 服务端 RSS | 38.2 MiB |
| 服务端 CPU（5s 窗口） | 0.45s（约 9% 单核） |
| `/api/summary` | streams=100, subscribers=100 |

10 路推 + 10 路拉同样 0 失败，CPU 约 0.06s/5s、RSS 约 10MiB。

### 3.2 更大规模与工具限制

- 单 stress 进程启动 **200 路 HTTP-FLV 拉流**时，官方 stress 在本机 Windows 上出现全部 pull 失败（`error decoding response body`）；100 路及以下稳定。
- 用 **5 个官方 stress 进程**（每个 100 路推流）可让服务端达到 **500 路 RTMP 推流**；服务端 RSS 约 286.7MiB、CPU 约 1.62s/5s，`/api/summary` 显示 400 streams/400 subscribers（聚合 pull 指标受多进程状态读取影响，不作为精确值）。
- 结论：官方 stress 单进程拉流上限是本机工具/句柄限制，不是服务端拒绝；服务端 100 路稳定、500 路推流可运行。

## 4. Go v5 SDK 互操作测试

构建一个小程序：

```go
import (
    "m7s.live/v5"
    _ "m7s.live/v5/plugin/flv"
    _ "m7s.live/v5/plugin/rtmp"
)
func main() { m7s.Run(context.Background(), *conf) }
```

配置让 Go v5 框架用其 RTMP 客户端从 m7s-rs 拉流并本地发布为 `live/go_pull`：

```yaml
global:
  http: { listenaddr: :8380 }
rtmp:
  listenaddr: :2035
  pull:
    live/go_pull: rtmp://127.0.0.1:1935/live/go_src
```

测试结果：

- Go v5 日志：`connected` → `create` video/audio → `ready`；
- 通过 Go v5 的 HTTP-FLV 出口拉取 `http://127.0.0.1:8380/flv/live/go_pull`：
  - HTTP 200；
  - `Content-Type: video/x-flv`；
  - 4 秒内收到 73,478 字节；
- 修复前 Go v5 报 `h264parser: AVCDecoderConfRecord invalid`，根因是 m7s-rs RTMP 输出层问题（见下）。

## 5. 发现并修复的 RTMP 互操作缺陷

### 5.1 play 路径未发送 SetChunkSize

RTMP 播放路径把 `ChunkWriter` 本地 chunk size 设为 4096，却没有向客户端发送 SetChunkSize 控制消息。
客户端按默认 128 字节解析，出现：

```text
RTMP packet size mismatch
Incorrect chunk size
```

修复：`play_loop` 先发送 type=1 `SetChunkSize`，再切换本地 chunk size。

### 5.2 扩展时间戳未编码

当 FLV 时间戳 ≥ 0xFFFFFF 时，RTMP 消息头必须使用 `0xFFFFFF` 并附带 4 字节扩展时间戳：
- fmt0：扩展时间戳在 message stream id 之后；
- fmt3 续块：每个块都要重复扩展时间戳。

原实现只写 `0xFFFFFF`，导致客户端把后续长度/类型字节误读为扩展时间戳，出现 FLV 解析错位。

修复：
- `ChunkWriter` 正确写 fmt0/续块扩展时间戳；
- `ChunkReader` 正确读取 fmt3 续块扩展时间戳；
- 新增 `extended_timestamp_roundtrip` 单测；
- `rtmp_play` 测试断言播放路径发送 SetChunkSize。

修复后：
- FFmpeg 拉取 RTMP 无 packet size mismatch；
- Go v5 RTMP client 可正常解析并发布。

## 6. 性能观察

- 100 路推 + 100 路拉：CPU 约 9% 单核、RSS 38MiB，说明 HTTP-FLV Hub + RTMP  ingest 在该负载下余量充足；
- 500 路推流（5 进程）CPU 约 1.62s/5s（约 32% 单核）、RSS 287MiB；
- 本轮未发现需要在 100/100 档位进一步优化的服务端热点；官方 stress 单进程拉流上限是下一轮扩展测试的主要障碍。

## 7. 复现

```powershell
# 1) 下载官方 stress 到 tools/stress（已 gitignore）
# 2) 构建 release
cargo build --release -p m7s-rs
Copy-Item target\release\m7s-rs.exe target\release\m7s-rs-perf.exe

# 3) 干净环境 100 推/100 拉
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\perf_monibuca_stress.ps1 `
  -Push 100 -Pull 100 -HoldSeconds 10
```

Go v5 client 见 `tools/m7s-go-client/`（`go.mod` 使用本地 `replace`，需要先克隆 v5 源码到 `tools/monibuca-v5`；`m7s-client.exe`、`go.sum` 已 gitignore）。

## 8. 多进程扩展测试（补充）

为绕开官方 stress 单进程 100 路拉流限制，新增
[scripts/perf_monibuca_stress_multi.ps1](../scripts/perf_monibuca_stress_multi.ps1)：

- 动态选择空闲控制端口（避免 8787 系列端口被其它进程占用）；
- 每个 stress 进程最多 100 路，推流前缀按进程区分；
- 等待所有 push active 后再启动 pull。

结果：

| 场景 | 服务端结果 | 说明 |
|---|---|---|
| 5 进程 × 100 推流 + 5 进程 × 100 拉流 | 500 streams、push active 500、RSS 216.8MiB、CPU 2.03s/5s；pull 失败 500 | 官方 stress 在多进程并发拉流时出现客户端侧 `tcp set_nodelay error 10022`/解码失败 |
| 1 进程 × 100 推流 + 10 进程 × 100 拉流 | 100 streams、push active 100；pull 失败 1000 | 拉流未建立，仍为客户端侧限制 |
| 跨进程 1×100 推 + 1×100 拉 | 100 streams、subscribers 100、pull active 100、failed 0 | 证明服务端跨 stress 进程可正常服务；失败与多进程并发拉流有关 |

结论：

- 服务端 500 路 RTMP ingest 可运行（CPU 约 40% 单核、RSS 217MiB）；
- 官方 stress 单进程 100 路拉流稳定；多进程同时拉流在本机 Windows 上受工具/句柄限制，不作为服务端容量结论；
- 后续容量测试应在多机或多进程错峰拉流下进行。
## 9. 多进程拉流阈值（补充）

同一台 Windows 主机上继续细分：

| 拉流压力 | 结果 |
|---|---|
| 1 个 stress 进程 ×100 | 100/100 成功 |
| 2 个 stress 进程 ×100（不同源流，200 订阅） | 200/200 成功，服务端 subscribers=200 |
| 5 个 stress 进程 ×100（不同源流，500 订阅） | 全部失败（客户端侧），服务端 subscribers=0 |
| 10 个 stress 进程 ×100 | 全部失败 |

结论：本机官方 stress 多进程拉流阈值在 2 个进程/200 路左右；500+ 拉流应在独立压测机/多机运行。服务端 200 订阅、500 推流路径均已验证。
## 10. v0.6.21 最终回归（2026-12-10）

release 重新构建后，干净环境官方 stress 100 推 + 100 拉：

| 指标 | 值 |
|---|---|
| push/pull failed | 0 / 0 |
| push 码率 | 约 11.19 Mbps |
| pull 码率 | 约 10.97 Mbps |
| 服务端 RSS | 38.2 MiB |
| 服务端 CPU（5s） | 0.16s（约 3% 单核） |
| streams / subscribers | 100 / 100 |

结论：后续功能改动（HLS/Room/GB28181）未回归 HTTP-FLV/RTMP 性能。
## 11. 多协议拉流矩阵（2026-12-10）

同一台干净环境、100 路 RTMP 推流（`data/bench/h264a.flv`）下，用官方 stress 分别拉流：

| 拉流协议 | 目标 | 结果 |
|---|---|---|
| HTTP-FLV | `http://127.0.0.1:8180/flv/live/...flv` | 100/100，0 失败，约 10.97 Mbps，RSS 38.2 MiB |
| RTSP | `rtsp://127.0.0.1:8554/live/...` | 100/100，0 失败，约 11.11 Mbps |
| HLS | `http://127.0.0.1:8180/hls/live/.../index.m3u8` | 100/100，0 失败；stress 统计码率偏低（32.6 kbps），仅作连接/可用性验证 |

说明：RTSP/HLS 拉流在 `/api/summary` 的 subscribers 统计口径不同（summary 仅聚合 HTTP-FLV 订阅者），以 stress 状态为准。
## 12. WebRTC 官方 stress 验证（v0.6.30）

为兼容官方 stress 的 WebRTC URL 形式，新增 HTTP 兼容代理：

- `POST /webrtc/push/<app>/<name>` → 转发到 WHIP `127.0.0.1:8082/whip/<app>/<name>`；
- `POST /webrtc/pull/<app>/<name>` → 转发到 WHEP `127.0.0.1:8081/whep/<app>/<name>`。

结果：
- 官方 stress `--push 1 --push-url http://127.0.0.1:8180/webrtc/push/live/wr_%d` 成功建立 WebRTC 推流，`/api/summary` streams=1、bytes≈57KB；\n- `--push 10`（同一 URL 模式）：streams=10、bytes≈1.13MB、RSS 20.5MiB，10 路 WebRTC 推流全部建立；
- WebRTC 拉流（stress pull URL）当前 stress 将 `http://.../webrtc/pull/...` 识别为 FLV 协议而失败，未计入矩阵；WHEP 直连需真实浏览器/WebRTC 客户端验证。
## 13. HLS 首包预热（v0.6.38）

HLS 原本在首个 playlist 请求时才启动切片，首个请求可能拿到空列表。现在：

- 若底层流已存在且 HLS 尚无 segment，首个 playlist 请求最多等待 `segment_secs`（≤4s），避免客户端缓存空列表；
- 若流不存在，立即返回空列表，不阻塞；
- 官方 stress 100 路 HLS 拉流：100/100 成功、0 失败；stress bitrate 统计约 9–33 kbps，判断其口径主要覆盖 playlist 请求，不作为媒体带宽结论。