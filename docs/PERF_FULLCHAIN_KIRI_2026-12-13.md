# m7s-rs 全链路压测与性能优化（Kiri，2026-12-13，v0.7.0）

## 1. 环境与负载

- Kiri（Alpine 3.24 WSL2），4 vCPU / 10 GB；
- release 构建，关闭录像/RTSP/SRT/GB/ONVIF；
- 每轮清理服务端、推流、拉流进程；
- 负载：
  - 100 路 RTMP 推流，4 KB/帧 × 40 ms（约 0.8 Mbps/路，合计约 80 Mbps）；
  - 100 路 HTTP-FLV，每流 1 个观众（`flv_pull_load`）；
  - 20 s。

## 2. 本轮优化

### 2.1 Apifox 兼容层快路径（代码重构）

- 将约 950 行 Apifox 兼容判断与 GB 管理别名集中在 `compat_path` 条件下；
- 对 `/flv`、`/hls`、RTMP、WHEP 等媒体路径直接跳过兼容层；
- 避免每个 FLV/HLS 请求执行大量字符串前缀匹配和 JSON 解析；
- `src/http.rs` 的兼容路由与 `src/gb_compat.rs` 状态模型分离。

### 2.2 GOP ring 默认容量 500 → 256

- `server.gop_cache` 默认从 500 tag 调整为 256 tag；
- 典型 25 fps 下覆盖约 10 s，仍可覆盖常见 2–4 s GOP；
- 需要更长历史的部署可显式设置 `[server] gop_cache = 500` 或环境变量 `M7S_GOP_CACHE`；
- 每流 ring 内存约从 2 MB 降到 1 MB（4 KB 帧）。

### 2.3 已评估但未采用：mimalloc

- 在 musl 构建中实验 `mimalloc` 全局分配器；
- 结果：全链路内存升至 347 MB，CPU 无稳定收益；
- 已回退，不引入额外 C 依赖。

## 3. 结果（100 推 + 100 拉，20 s）

| GOP cache | 运行 | CPU ticks | RSS 峰值 | 拉流输出 | 连接 |
|---:|---|---:|---:|---:|---|
| 500 | #1 | 904 | 263 MB | 125.0 MB | 100/100 |
| 500 | #2 | 381 | 266 MB | 125.3 MB | 100/100 |
| 500 | #3 | 713 | 263 MB | 122.1 MB | 100/100 |
| **256** | #1 | **320** | **171 MB** | 124.7 MB | 100/100 |
| **256** | #2 | **341** | **168 MB** | 122.2 MB | 100/100 |
| **256** | #3 | **345** | **170 MB** | 126.7 MB | 100/100 |
| **256 + keyframe gating** | v0.7.2 | **404** | **147 MB** | 88.6 MB | 100/100 |

- 连接失败 0、读取错误 0；
- 最大建连 53–95 ms；
- `/api/streams` 延迟 1.5–13 ms；
- 相对 gop_cache=500：**RSS 约下降 35%，CPU 中位数显著下降**（Kiri 后台 k3s 造成一定波动）。

## 4. 复现

```bash
# Kiri，默认 gop_cache=256
bash tools/fullchain_kiri.sh

# 对比 gop_cache=500
M7S_GOP_CACHE=500 bash tools/fullchain_kiri.sh
```

脚本：
- `tools/fullchain_kiri.sh`
- `tools/push_only_kiri.sh`
- `tools/thread_profile_kiri.sh`

## 5. 业务正确性

- 推流 100 路、拉流 100 路全部成功；
- 每流收到完整 FLV 头与媒体字节；
- 不改变协议与数据格式；
- `gop_cache` 默认窗口 10 s（25 fps），支持配置回退到 500。

## 6. 结论

- 兼容层快路径降低媒体请求的固定开销；
- GOP ring 默认 256 在保证常见 GOP 起播的前提下，将 100 路场景内存从约 263 MB 降到约 170 MB；
- 所有 100/100 推拉连接成功，无读错误；
- v0.7.0 默认启用上述优化。
