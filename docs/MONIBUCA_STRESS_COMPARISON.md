# Monibuca 官方 stress 对比记录

## 工具来源

- 官方文档：<https://monibuca.com/guides/stress/>
- 下载：`https://download.m7s.live/beta/stress_v6_windows_amd64.zip`
- 版本：`stress_v6` Windows amd64（正式版 `bin` 路径当前 404，Beta 可用）
- 解压内容：`stress.exe` + `config.yaml`

官方定位：独立多协议压测程序，原生 RTMP/RTSP/HTTP-FLV/HLS 客户端，MP4/FLV 循环源，不依赖 FFmpeg，支持 CLI 与 `:8787` 控制台/API。

## 本机执行

服务端：本项目 `target/release/m7s-rs.exe --config config/server.toml --demo`，HTTP-FLV 路径：

```text
http://127.0.0.1:8180/flv/live/test.flv
```

命令：

```powershell
.\stress_v6\stress.exe pull --count 100 --url http://127.0.0.1:8180/flv/live/test.flv --duration 20 --no-serve
```

输出：

```text
stress pull scheduled (burst) count=100 protocol=flv burst_batch=64
stress running for fixed duration secs=20
stress pull stopped stopped=100
pull.active=0, pull.bytes=0, pull.bitrate_kbps=0, pull.connecting=0, pull.spawned=0
```

也尝试过顶层参数：

```powershell
.\stress_v6\stress.exe --pull 100 --pull-url http://127.0.0.1:8180/flv/live/test.flv --duration 20 --no-serve
```

结果相同：任务被登记并停止，但没有实际连接/字节统计。未取得官方工具的 50K/60K/70K/80K 数据。

## 与当前项目自研压测工具对比

| 维度 | Monibuca 官方 stress | 本项目自研 |
|---|---|---|
| 语言/实现 | Rust 原生多协议客户端 | C epoll、C++ epoll、Go goroutine |
| 推流 | RTMP/RTSP（完整版含 SRT/WHIP） | 无推流，仅 HTTP-FLV 拉流 |
| 拉流 | HTTP-FLV/HLS/RTSP/RTMP | HTTP-FLV |
| 媒体源 | MP4/FLV 循环 | 依赖服务端 demo 流 |
| 控制台/API | `:8787` UI + HTTP API | 无，CLI |
| 独立部署 | 是 | 是，容器镜像 |
| 本机验证 | 100 pulls 登记但 spawned=0 | C/C++/Go 各 10K 全通过 |
| 高并发数据 | 未取得 | K8s Node 50K 全通过（两次） |

## 差距

1. 官方工具覆盖推流和多协议拉流；本项目压测工具只覆盖 HTTP-FLV 拉流。
2. 官方工具有 MP4/FLV 媒体源和 UI/API；本项目依赖 demo 流、仅 CLI。
3. 官方工具本机执行未产生连接，需要进一步排查 URL/协议/源文件或版本问题；不能据此断言官方工具性能。
4. 本项目当前可靠上限：C/C++/Go 单容器 10K；Node K8s 50K 全通过；60K 不稳定。

## 下一步

- 用官方 stress 的 RTMP 推流 + HTTP-FLV 拉流组合，在独立压测机复测；
- 准备合法 `test.mp4`，验证 `--push-file`；
- 若官方工具仍 spawned=0，提交 issue 并附 URL/配置/日志；
- 本项目补齐推流、HLS/RTSP 压测，才能与官方工具同口径对比。

## 2026-11-29 补充：官方 stress 推流已跑通

用 ffmpeg 容器生成合法 `test.mp4`（H.264/AAC，3s，99508B）。

命令：

```powershell
.\stress_v6\stress.exe --push 1 `
  --push-url rtmp://127.0.0.1:1935/live/stress_%d `
  --push-file test.mp4 `
  --pull 100 `
  --pull-url http://127.0.0.1:8180/flv/live/stress_0.flv `
  --duration 60
```

日志确认：

```text
preloaded mp4 into memory
stress push scheduled count=1 protocol=rtmp
RTMP publish started stream=stress_0
stress pull scheduled count=100 protocol=flv
```

结论：

- 官方 stress 的 RTMP 推流可用；
- HTTP-FLV 拉流任务被登记，但仍未取得 active/bytes 指标；
- `--no-serve` 无状态输出；默认 serve 时 `:8787` 偶发不可连接；
- 没有官方工具的高并发 50K/60K/70K/80K 数据。

因此对比只能确认“官方推流可用、拉流未跑通”，不能据此评价官方工具性能。