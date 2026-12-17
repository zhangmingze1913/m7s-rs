# m7s-rs v1.15.0 Release Notes

发布日期：2026-12-17。

本轮进一步缩减连接入口 future：将 `handle` 中 4 KB 栈 scratch 与 4 KB 请求头缓冲容量
降到 1 KB / 512 B，`http::handle` future **4,872 → 1,728 B（-64.5%）**；
普通 HTTP-FLV 在途状态（handle + boxed serve 592 B）约 **2.3 KB**，较原始 79.3 KB **-97.1%**。

## 1. 代码改动（`src/http.rs`）

- 连接入口 `prefix: Vec::with_capacity(4096)` → 512；`chunk = [0u8; 4096]` → `[0u8; 1024]`；
- 仍循环读取直到 `\r\n\r\n` 或 16 KB，请求头/请求体回放逻辑（`ReplayStream`）不变；
- 认证/租户/WS-FLV 快速路径、`http_flv::serve`（592 B）/`serve_ws`（680 B）不变。

## 2. 实测 Future 大小

| 项 | v1.12 | v1.15 |
|---|---:|---:|
| `http_flv::serve::<TcpStream>` | 592 B | 592 B |
| `http::handle::<TcpStream>` | 4,872 B | **1,728 B（-64.5%）** |
| 普通 FLV 在途状态 | ~5.5 KB | **~2.3 KB（原始 79.3 KB → -97.1%）** |

## 3. 复测结果

- 全量测试 **376 passed, 0 failed**；fmt/clippy/gate 通过；
- 30K 观众（v1.15）：30,000/30,000、0 失败/0 读错误；峰值 RSS **514 MB**（v1.14 517 MB）；
  max 15.58 s；CPU 4,351 ticks（61 s）；API 1.40 ms；服务端 0 错误；
- 独立 Windows 50K（v1.15）：**50,000/50,000 connected/headers、0 failed/0 read_errors**；
  max 11.5–13.4 s；60 s 交付 343.1 MB；峰值 RSS **1.01 GB**（v1.14 1.06 GB、v1.13 1.09 GB）；
  0 服务端错误；
- 首次独立 50K 运行在 Windows 端口范围刚恢复 55,000 时按旧 16K 端口池表现（17,267 连接、
  341 read_errors），等待约 2 min 后 50K 全量；`netsh dynamicport` 生效延迟（~30–60 s）已记录；
- v1.12/v1.13/v1.14 的全场景数据面对标继续适用（扇出 3.12 Gbps、1,000 流、100 推+100 拉、
  1K/5K/10K、v6 对标 3.38×/4.64×、10 min soak 147.0 MB、WaitQueue E2E、认证/租户/WS 快速路径）。

## 4. 验证与文档

- 全量测试 **376 passed, 0 failed**；fmt/clippy `-D warnings` 通过；
- `release_check.ps1 -Version 1.15.0` → READY；
- 新增 `docs/OPTIMIZATION_1_15_0_2026-12-17.md`、`docs/DELIVERY_1_15_0.md`；
- 测试后清理进程/日志/临时文件与 sysctl。

## 5. 已知限制

- 100K 全量需 ≥2 台独立压测机（独立 Windows 50K 全量；共置 ~65K 连接）；
- Agora/Zego 客户端 npm 适配包、自动 Opus→AAC、独立 IDR 列表、对象池未实现；
- RTMP 订阅先于发布天然支持（无超时/404）；HLS `.ts` 不等待；
- 其余同前：`tcpdump` 501、无 JT1078/官方 Admin/三级上报、GB28181/ONVIF 未真机联调。
