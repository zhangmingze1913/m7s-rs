# 剩余差距与实施计划（2026-12-09）

目标：Monibuca v5 业务 1:1 + v6 性能指标。
当前状态见 `PARITY_STATUS_2026-12-09.md`。

## P0 功能缺口（影响协议/业务 1:1）

| # | 缺口 | v5 参考 | 当前 | 验收标准 |
|---|---|---|---|---|
| P0-1 | H265/HEVC 录制与 HLS/fMP4 | `plugin/mp4`、`plugin/hls` | 已完成（含传统 MP4 box） | 推送 HEVC 流，录出可播放 MP4/HLS |
| P0-2 | AV1/VP9/VP8 | `plugin/webrtc`、`hls` | AV1 fMP4 HLS 已通 | 至少 WebRTC/HLS 一种链路可播 |
| P0-3 | Opus/ALaw/ULaw | `plugin/webrtc`、`rtmp` | 仅 AAC | 音频 codec 协商 + 录播 |
| P0-4 | GB28181 真实设备 | `plugin/gb28181` | loopback 验证 | 真实 IPC 注册/Catalog/点播/PTZ |
| P0-5 | 海康 SDK 接入 | `plugin/hiksdk` | 缺失 | 设备预览/回放 |
| P0-6 | ONVIF 多通道拉流/事件 | `plugin/onvif` | 单通道/基础事件 | 多通道 profile 拉流 + PullPoint |
| P0-7 | SRT push/caller | `plugin/srt` | 已实现 API + egress | SRT caller 推流到外部 |
| P0-8 | RTSP push | `plugin/rtsp` | 已实现 ANNOUNCE/RECORD | ANNOUNCE/RECORD 推流 |
| P0-9 | 租户 max_streams 强制 | 多租户 | 已实现（try_get_or_create） | 超限 publish 被拒 |
| P0-10 | event 录制触发策略 | 有 | alarm 自动触发 + pre/post API | 按 alarm/webhook 自动触发 |

## P1 功能缺口

| # | 缺口 | 说明 |
|---|---|---|
| P1-1 | HLS event/LLHLS 高级 | `#EXT-X-PART` 已有，缺完整低延迟配置矩阵 |
| P1-2 | WebRTC simulcast/SVC/DataChannel | 当前 WHIP/WHEP 基础 |
| P1-3 | cluster 完整一致性 | relay 会话、节点发现、心跳 |
| P1-4 | 告警指标扩展 | bitrate/subscribers/online 已支持；CPU/内存待补 |
| P1-5 | helper 插件补全 | alsa/v4l2/homekit/hiksdk/report 等 |

## P2 工程/验证

| # | 项 | 说明 |
|---|---|---|
| P2-1 | Linux/K8s 压力复测 | 当前 Docker 代理不可用，Windows 已验证 20K 流/观众 |
| P2-2 | 多机真实推流 | Windows 单机 10K RTMP 通过，20K 需多机 |
| P2-3 | fuzz/模糊测试 | RTMP/RTSP/GB28181 解析 |
| P2-4 | 长时间稳定性 | 24h 连续录制/播放 |

## 已提交证据

```text
lib 63 passed
tests 全部通过
10K 真实 RTMP 推流
20K debug 流 + 20K 观众
10K 观众订阅归零
```

## 建议顺序

1. P0-4/P0-6/P0-5 设备验证（需要硬件或模拟器）
2. P0-1/P0-3 编码扩展（需要样本流）
3. P0-9/P0-10 租户与事件闭环
4. P1/P2 压测与稳定性

## H265 试验记录（2026-12-09）

- ffmpeg 生成 HEVC FLV，RTMP 推流可进入 m7s-rs，`/api/streams` 正常；
- 解析 Enhanced-RTMP HEVC：
  - `90 hvc1` + HEVCDecoderConfigurationRecord；
  - `91 hvc1` + 3-byte CTS + 4-byte NAL length；
- 已加入 fMP4 `hvc1/hvcC` init 段构造与单测；
- 端到端录制文件首段可解析，但后续 sample 出现 `Invalid NAL unit size`，
  说明 trun/data offset 或 sample 切分仍有问题；
- **已从录制路径回退，避免产出损坏文件**；H265 录制仍为 `[ ]`。

下一步需要拆解 ffmpeg trace 中失败 sample 的 offset/长度，再接线。
## H265 fMP4 录制已接线（2026-12-09 更新）

修复：

- 区分 Enhanced-RTMP CodedFrames（3 字节 CTS）与 CodedFramesX（无 CTS）；
- 通过 NAL 长度合理性选择 payload 偏移；
- NAL keyframe 检测在 payload 偏移 +4 处。

端到端：

```text
HEVC RTMP 推送 -> /api/record/start?type=fmp4 -> 录制文件
ffmpeg -i <file> -f null NUL
exit=0
```

仍有一个 B 帧 PTS/DTS 顺序 warning（缺少 ctts），但文件可解码。
H265 MP4/HLS 尚未接线。
## Linux/K8s 复测阻塞（2026-12-09）

- Docker 网络已恢复，可拉取镜像；
- Dockerfile 已修正为 `rust:1.94-bookworm`；
- 但本机 Kiri 容器运行时自动停止，docker 返回：

```text
Kiri is stopped: run `kiri start`
```

- `kiri start` 需要 Kiri 窗口/服务恢复，当前无法执行；
- 因此 Linux/K8s 复测仍阻塞，非代码问题。

Dockerfile FROM 修正已提交。
## Linux Docker 复测（2026-12-09）

Kiri 恢复后：

```text
docker build -t m7s-rs-linux-test .  成功
image 216MB
```

容器运行：

```json
{"os":"linux","rss_mb":9.55,"threads":5,"cpu_secs":0.07}
```

HTTP-FLV：

```text
1000 观众: ok=1000 failed=0
10K 观众: 通过宿主 Docker NAT 映射失败（宿主端口耗尽/代理限制）
```

H265+AAC TS HLS：

```text
seg-3.ts -> ffmpeg 识别 hevc + aac
```

结论：Linux 容器可构建/运行/播放；大规模压测需容器网络或 K8s 内直连。
## 全 workspace 测试

```text
cargo test --workspace
```

结果：所有 crate 测试通过（lib 68 passed，GB28181 33 passed 等）。

K8s：本机无 kubectl/集群，暂不能多机复测。
## GB28181 外部仿真器评估（2026-12-09）

- 拉取并运行 ProtoForge（IoT 协议仿真，含 GB28181）；
- 使用 admin 登录，创建 GB28181 摄像头设备；
- ProtoForge 的 GB28181 模式是“平台侧 SIP 模拟器 + 本地设备”，
  设备注册到其自身 SIP 端口（5061），不向外部平台（m7s-rs 5060）REGISTER；
- 因此未形成外部设备注册验证。

结论：真实 GB28181 设备注册仍需实体设备或支持上行注册的仿真器。
## ONVIF 外部仿真器评估（2026-12-09）

- 拉取 `ezequielmr94/onvif-ip-camera-mock` + mediamtx；
- 容器可启动并推 RTSP 流；
- 其 ONVIF SOAP 端点 `:8000/onvif/device_service` 对
  GetDeviceInformation 返回空 200，未提供可用设备服务；
- 未能完成 ONVIF 真实设备/仿真器联调。

结论：ONVIF 真实设备验证仍需实体摄像机或完整 ONVIF 仿真服务。
## H265 TS HLS AAC 验证（2026-12-09）

- 早前 "0 channels" 来自抓取了尚在写入的最新分段（只有视频 PES）；
- 抓取完整分段后 ffmpeg 识别：

```text
Audio: aac (LC), 44100 Hz, mono, fltp, 71 kb/s
```

- ADTS 头：`ff f1 50 40 21 3f fc`，profile=LC、freq=44100、mono，正确；
- 新增 `segmenter_emits_audio_pid` 单元测试，验证 TS 含音频 PID 0x101。
## /extract GOP（2026-12-09）

- 已实现 `/extract/gop`、`/extract/compressed`；
- 从 cache_snapshot_all 取 config + 最新关键帧，再 fmp4::pack_all；
- ffmpeg 验证 h264 160x120 可解码；
- 新增 /api/debug/tags 便于排查 tag/config 保留。

## GB28181 真实 PS 解复用试验（2026-12-09）

用 ffmpeg 生成 MPEG-PS（H264），切成 RTP 包发送到 30000：

```text
ps_size=12288
rtp_packets=9
ps_packets=5
bytes=12288
streams: gb/127.0.0.1
```

RTP/PS 包与统计正常，但 `cached_tags=0`、`video_codec` 为空，
说明 PS demux 未产出 FLV tag；下一步需检查 PS/PES 解析与序列处理。
## GB28181 PS/PES 解析改进（2026-12-09）

- 重写 `PsDemuxer::next_pes`：
  - 支持 MPEG-2 pack stuffing；
  - 不再在 PES 未收全时丢弃已读 pack；
  - PES 头支持 MPEG-1/MPEG-2 两种布局；
  - 视频 PES 从首个 `00 00 01` AnnexB 起点取 payload。
- 用 ffmpeg MPEG-PS 分 RTP 发送，已能解析出：

```text
GB PES code=0xe2 len=2015/2030/1029
```

- 但 `stream.push_tag` 后 `cached_tags` 仍为 0，待查 TagStream 写入路径。
- `m7s-plugin-gb28181` 33 passed。
## GB28181 PS/RTP 媒体解码验证成功（2026-12-09）

- PS/PES 解析修复后，使用 AnnexB H264 生成 MPEG-PS；
- RTP 发送到 30000；
- 结果：

```json
{"key":"gb/127.0.0.1","video_codec":"h264","cached_tags":28,"bytes":5515}
```

GB28181 RTP/PS 媒体接收 → PS/PES → FLV H264 tag 全链路验证通过。
## RTSP 播放编解码验证（2026-12-09）

推流后 RTSP 拉流：

```text
H265: exit=0
AV1:  exit=0
VP9:  拉流挂起（未支持 VP9 RTP 封装）
```

RTSP H264/H265/AV1 播放通过；VP9 RTSP 列为已知缺口。
## RTSP 编解码更正（2026-12-09）

复核 SDP/流：

```text
H265/AV1 仅协商到 AAC 音轨，没有视频 track；
RTSP 服务端 SDP 目前只输出 H264。
```

因此更正：RTSP 播放实际为 **H264 视频 + AAC 音频**；
H265/AV1/VP9 视频 RTSP 暂不支持（VP9 还会挂起）。已同步 FINAL/REMAINING。
## RTSP H265 视频支持（2026-12-09）

- DESCRIBE 识别 hvc1/hev1 配置，输出 H265/90000 SDP（sprop-vps/sps/pps）；
- PLAY 增加 RFC 7798 H265 RTP 打包（单 NAL/FU），TCP 与 UDP 均支持。

实测：

```text
ffmpeg -rtsp_transport tcp -i rtsp://127.0.0.1:8554/live/hevca -t 2 -c copy out.ts
out.ts: Video hevc (Main) + Audio aac
```

RTSP H265 视频 + AAC 播放验证通过。
## 传统 MP4 音轨说明（2026-12-09）

H265/AV1/VP9 的原生传统 MP4（moov/mdat）当前只写视频轨，
AAC 音频轨待补；fMP4/HLS 的 av 轨已包含音频。

已更新 FINAL/REMAINING_GAPS，避免把“传统 MP4”误读为含音频。
## 传统 MP4 音轨补齐（2026-12-09）

`pack_mp4_hevc/av1/vp9` 现在在存在 AAC 配置时：
- 复制视频 trak 并重建 stbl；
- 从 `init_segment_audio` 复制音频 trak 并重建 stbl；
- 生成 moov（mvhd + video trak + audio trak）与交错 mdat，回填 stco。

实测录制文件：

```text
H265 mp4: Video hevc (hvc1) + Audio aac, size 89007
AV1  mp4: Video av1 (av01)  + Audio aac, size 12890
VP9  mp4: Video vp9 (vp09)  + Audio aac, size 124629
```

三种编码的传统 MP4 已含 AAC 音轨。
## RTSP VP9 尝试（2026-12-09）

实现了 SDP VP9/90000 与 RFC 7741 简单封装，但：

```text
ffmpeg: RTP/VP9 support is still experimental（未解析到流）
VLC:    输出 0 字节
```

未能获得可信客户端验证，已回退该改动；RTSP VP9 继续列为未支持。
## RTSP H265 推流验证（2026-12-09）

```text
ffmpeg -f rtsp rtsp://127.0.0.1:8554/live/rtsphevc (h265 copy)
-> stream live/rtsphevc: audio aac, video 空
-> ffmpeg: SETUP failed: 461 Error
```

RTSP 推流（ANNOUNCE/RECORD）目前只支持 H264 视频；H265 视频推流为已知缺口。

更正：上面 RTSP H265 推流缺口已在 2026-12-09 修复并验证。
