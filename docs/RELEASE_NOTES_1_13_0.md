# m7s-rs v1.13.0 Release Notes

发布日期：2026-12-17。

本轮执行上轮建议：用 **Windows 主机作为独立压测机** 对 Kiri WSL 服务端完成 **50,000/50,000 全量**
观众验证（0 失败/0 读错误）；完成 Windows+WSL 混合 100K 尝试并定位物理 4 线程上限；
HLS WaitQueue 缺失流等待超时后改为返回 **404**（收口上轮行为差异）。

## 1. 独立压测机 50K 全量（Windows → Kiri WSL）

- 物理机 i5-4210M（2 核 4 线程、12 GB）；Windows 侧运行 `flv_pull_load.exe` 作为独立压测端，
  目标为 Kiri `eth0` 的 172.30.144.59–62 四个 IP（WSL 临时添加别名）；服务端 HTTP 绑定 0.0.0.0:18080；
- Windows 动态端口默认仅 16,384 个（全局）：默认范围只连上 15,697/50K；临时扩到 50,000 端口
  后 48,994/50K；等 TIME_WAIT 清空并扩到 55,000 后 **50,000/50,000 全量成功**（实验后恢复）；
- 结果：**50,000 connected / 50,000 headers / 0 failed / 0 read_errors**；
  max_connect 8.4–10.1 s；60 s 交付 346.8 MB；服务端峰值 RSS **1.09 GB**；API 3.6 ms；
  0 `ERROR`/`WARN`/`panic`；
- 复现脚本：`tools/independent_viewers_kiri_server.sh`、`_status.sh`、`_sample.sh`、
  `independent_viewers_windows.ps1`、`hybrid_viewers_kiri.sh`。

## 2. 混合 100K 尝试（Windows 50K + WSL 50K）

- Windows 4×12,500 + WSL 2×25,000 同发 100,000 观众；
- Windows 41,179 connected / 38,429 headers / 8,821 failed / 2,584 read_errors；
  WSL 6,118 connected / 43,882 failed；服务端峰值 RSS 525 MB；0 服务端日志错误；
- 原因为 Windows 与 WSL 共用同一颗 2 核 4 线程物理 CPU，混合并发放大竞争；
  **100K 全量仍需 ≥2 台独立压测机**（本环境仅一台 Windows 主机 + 一个 WSL 实例）。

## 3. HLS WaitQueue 收口

- `serve_hls`：`wait_timeout > 0` 且 `.m3u8` 流等待后仍不存在 → **404 stream not found**
  （不再返回 200 空播放列表）；`wait_timeout=0` 保持旧行为；`redirect_hls` 立即重定向、`.ts` 不等待；
- `tools/wait_queue_e2e_kiri.sh` 增加 HLS 缺失流 404 断言。

## 4. 复测结果

- 独立 Windows 50K（v1.13 构建）：**50,000/50,000 connected/headers、0 failed/0 read_errors**；
  max_connect 5.24–6.23 s；60 s 交付 321.7 MB；峰值 RSS **1.11 GB**；0 服务端错误；
- 独立 Windows 50K（v1.12 构建）：同样 50,000/50,000；max 8.4–10.1 s；峰值 RSS 1.09 GB；
- 混合 100K（Windows+WSL）：合计约 47K 连接；服务端峰值 RSS 525 MB；0 服务端错误；
- HLS WaitQueue E2E：先订阅后推流 200 `#EXTM3U` @4.76 s；缺失流 **404 @15.02 s**；
  FLV：200 / 704,866 B / 20 s；缺失流 404 @15.01 s；
- 30K 观众（v1.13 干净复测）：30,000/30,000、0 错误；峰值 RSS **514 MB**、max 15.50 s、
  CPU 4,350 ticks、API 1.30 ms；
- 全量测试 **374 passed, 0 failed**；fmt/clippy `-D warnings` 通过；
  `release_check.ps1 -Version 1.13.0` → READY。

## 5. 验证与文档

- 全量测试 **374 passed, 0 failed**；fmt/clippy `-D warnings` 通过；
- `release_check.ps1 -Version 1.13.0` → READY；
- 新增 `docs/OPTIMIZATION_1_13_0_2026-12-17.md`、`docs/DELIVERY_1_13_0.md`；
- Windows 动态端口范围已恢复 49152/16384；WSL sysctl 恢复默认；测试进程/文件清理。

## 6. 已知限制

- 100K 全量需 ≥2 台独立压测机；本机已验证独立 Windows 50K 全量、共置 ~65K 连接；
- RTMP WaitQueue 未做；HLS WaitQueue 仅 `.m3u8`；
- 带凭据/WS/其它路由仍走约 77 KB 的 `handle_inner`（非 HTTP-FLV 观众主路径）；
- Agora/Zego 客户端 npm 适配包未发布；自动 Opus→AAC、独立 IDR 列表、对象池未实现；
- 其余同前：`tcpdump` 501、无 JT1078/官方 Admin/三级上报、GB28181/ONVIF 未真机联调。
