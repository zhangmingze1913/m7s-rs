# m7s-rs 1.0 运维手册

适用版本：v0.8.x / v1.0.0。

## 1. 部署

### 1.1 二进制

```bash
cargo build --release -p m7s-rs --bin m7s-rs
./target/release/m7s-rs --config config/server.toml
```

### 1.2 容器

```bash
docker build -t m7s-rs:1.0 .
docker run --rm -p 8180:8180 -p 1935:1935 \
  -v $PWD/config:/app/config m7s-rs:1.0
```

或参考 `deploy/k8s/m7s-rs.yaml`。

### 1.3 端口

| 端口 | 协议 |
|---|---|
| 8180 | HTTP / API / FLV / HLS |
| 1935 | RTMP |
| 8554 | RTSP |
| 8081 | WHEP |
| 8082 | WHIP |
| 6000/udp | SRT（默认；与 WebRTC 9000-9100 错开） |
| 9000-9100/udp | WebRTC ICE 媒体 |
| 4443 | WebTransport |

## 2. 关键配置

```toml
[server]
http_bind = "0.0.0.0:8180"
rtmp_bind = "0.0.0.0:1935"
gop_cache = 256        # 约 10 s@25fps；长 GOP 请调大
idle_timeout = 30      # 无观众且无新帧的流清理秒数，0 关闭
dispatcher_workers = 0 # 0=auto（每 CPU 核 1 个 worker，上限 16）；N=精确 worker 数
backlog = 32768

[auth]
api_token = ""         # 生产必须设置
publish_key = ""       # 可选推流鉴权
```

- `gop_cache` 与内存：每流 ring 约 `gop_cache × 帧大小`；
- `idle_timeout` 不要小于最长 GOP/推流停顿预期；
- `dispatcher_workers` 修改后需重启生效；0 为自动（4 vCPU=4 worker），与 Monibuca v6 语义一致；
- 生产启用 `api_token` 或 JWT。

## 3. 观测

- `/api/summary`：streams/bytes/subscribers；
- `/api/streams`：每流 RSS 相关字段、延迟 p99；
- `/api/sysinfo`：进程信息；
- 日志：`RUST_LOG=info`；
- 建议监控：
  - fd 数量；
  - RSS 趋势；
  - streams 数；
  - 5xx/501 比例。

## 4. 常见故障

| 现象 | 排查 |
|---|---|
| 推流失败 | 端口/`publish_key`/租户配额 |
| FLV 无画面 | 是否等待 keyframe；GOP 是否超过 `gop_cache` |
| HLS 404 | 流是否存在、HLS 是否启用 |
| RSS 持续上涨 | 检查 `gop_cache`、观众数、录像 |
| 流不清理 | `idle_timeout`、paused 状态、观众仍在 |
| API 401 | `api_token`/JWT |

## 5. 升级

- 小版本升级：替换二进制、重启；
- 配置兼容：新字段有默认值；
- `gop_cache` 默认已从 500 调整为 256，长 GOP 部署请显式设置；
- 回滚：保留上一版本二进制与配置。

## 6. 安全

- 不要将 API 无鉴权暴露公网；
- 推流 key 与 API token 分权；
- 容器内不建议开启 tcpdump；宿主机可用 `GET /debug/api/tcpdump?iface=any&packets=200&duration=3`（admin，需 tcpdump 与抓包权限）
- GB28181/SIP 端口按需开放。
