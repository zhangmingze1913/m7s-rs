# m7s-rs v1.7.4 Release Notes

发布日期：2026-12-16。

极致性能压测与优化版本：完成 HTTP-FLV 观众规模、高码率扇出、高流数三类极限测试，
并优化 late-joiner 的 GOP/keyframe backlog 内存拷贝（20K 观众峰值 RSS 下降 37.6%）。

## 代码优化：late-joiner backlog 直接写 socket

- **问题**：hub 路径在观众加入时把 `config_batch + key_batch` 复制到每个观众的 `out` Vec；
  低码率 100 流（200 B/500 ms）下 backlog 约 50 KB，20K 观众同时加入时 20K 份副本，
  峰值 RSS 达 **1.06 GB**；
- **改动**（`src/http_flv.rs`）：
  - 新增 `write_direct`：直接向 socket 写 config/keyframe backlog，仅当 `poll_write` 返回
    `Pending` 时缓冲未写尾部；config 未完成时把 key_batch 排在其后，保持字节顺序；
  - 观众 `out` 初始为空 Vec；慢客户端 backlog 排空后若容量 > 64 KB 则释放；
  - 共享 backlog 不再逐观众展开；
- **效果**（20K 观众、100 路低码率流）：峰值 RSS **1,062,400 → 663,512 KB（-37.6%）**，
  `max_connect` 14,573 → 11,799 ms（-19%），20,000/20,000 成功、0 错误；
- 新增 `tools/extreme_viewers_kiri.sh`、`tools/extreme_fanout_kiri.sh`、`tools/extreme_streams_kiri.sh`。

## 极限压测结果（Kiri 4 vCPU / 10 GB，客户端同机）

### 观众规模（100 路低码率流 + HTTP-FLV）

| 观众 | 建连/响应头 | 失败/读错误 | max_connect | CPU ticks | 峰值 RSS | 结论 |
|---:|---|---|---:|---:|---:|---|
| 20,000 | 20000/20000 | 0/0 | 11.8 s | 2377（32 s） | 663 MB | 全量成功 |
| 30,000 | 30000/30000 | 0/0 | 16.7 s | 4764（62 s） | 1,276 MB | **全量成功（单客户端上限）** |
| 50,000 | 25,919/12,762 | 0/0 | 96.9 s | 4718（111 s） | 1,697 MB | 主机饱和，部分完成；服务端存活无错误 |

- 单客户端同目标临时端口上限为 28,230（`ip_local_port_range=32768-60999`）；测试时调整为
  `15000-65000` 后 30K 全量通过；
- 50K 时 loadavg 16.2、`/api/streams` 424 ms，服务端 RSS 1.44 GB、fd 26,114，无 `ERROR`/`WARN`/`panic`。

### 高码率扇出（100 路 4 KB/40 ms 推流 ≈ 10 MB/s 入流）

| 观众 | 成功率 | 拉流字节/20 s | 吞吐 | CPU ticks | max_connect | RSS 峰值 |
|---:|---|---:|---:|---:|---:|---:|
| 1,000 | 1000/1000 | 1.949 GB | 780 Mbps | 1023 | 141 ms | 144 MB |
| 2,000 | 2000/2000 | 3.988 GB | 1.60 Gbps | 1775 | 209 ms | 145 MB |
| 4,000 | 4000/4000 | 7.805 GB | **3.12 Gbps** | 3331 | 347 ms | 146 MB |

- 全部 0 failed / 0 read_errors；4,000 观众时扇出放大 39×；API 延迟 1.6–1.9 ms；
- 服务端 RSS 稳定 145 MB，主机 loadavg 4.4（客户端+服务端共同吃满 4 vCPU）。

### 高流数（每流 1 观众）

| 流/观众 | 拉流成功 | 失败/读错误 | CPU ticks | RSS 峰值 | fd | API 延迟 |
|---:|---|---:|---:|---:|---:|---:|
| 500 | 500/500 | 0/0 | 165 | 53 MB | 520 | 4.38 ms |
| 1,000 | 1000/1000 | 0/0 | 366 | 92 MB | 1020 | 8.16 ms |

## 验证

- 全量测试 **373 passed, 0 failed**；fmt/clippy `-D warnings` 通过；
- `release_check.ps1 -Version 1.7.4` → READY；
- 三类极限服务端日志无 `ERROR`/`WARN`/`panic`；
- 完整数据与复现：[EXTREME_1_7_4_2026-12-16.md](EXTREME_1_7_4_2026-12-16.md)。

## 已知限制

- 极限测试服务端/客户端同机，50K 时受 4 vCPU 共置限制；未做多机 50K/100K 服务端验证；
- 30K 观众峰值 RSS 1.22 GB（约 42 KB/观众）；进一步可做共享 `Bytes` backlog、合并读任务等；
- 其余同 v1.7.3：`tcpdump` 唯一 501；无 JT1078/官方 Admin/三级上报/ZEGO 适配；
  v6 代理元数据为运行时注册表；配置 TOML+Env+reload；GB28181/ONVIF 未真机联调。
