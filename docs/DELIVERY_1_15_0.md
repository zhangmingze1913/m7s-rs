# m7s-rs v1.15.0 交付说明（连接 future 再瘦身：handle 1,728 B、FLV 在途 ~2.3 KB）

日期：2026-12-17  
版本：`1.15.0`  
Tag / Release：`v1.15.0`  
基线：[DELIVERY_1_14_0.md](DELIVERY_1_14_0.md)、[DELIVERY_1_13_0.md](DELIVERY_1_13_0.md)、[DELIVERY_1_7_0.md](DELIVERY_1_7_0.md)

## 1. 本轮工作

| 项 | 内容 |
|---|---|
| 诊断 | `handle` 中 `chunk=[0u8;4096]` 栈 scratch 与 4 KB 请求头缓冲计入 async 状态机；典型请求头 <1 KB |
| 优化 | `src/http.rs`：`prefix` 容量 4096→512；`chunk` 4096→1024；读取/回放/认证/快速路径逻辑不变 |
| Future 实测 | `http::handle` **4,872 → 1,728 B（-64.5%）**；普通 FLV 在途 **~5.5 → ~2.3 KB**（原始 79.3 KB → **-97.1%**）；`serve` 592 B、`serve_ws` 680 B |
| 复测 | 30K 观众（514 MB、0 错误）；独立 Windows 50K（50,000/50,000、峰值 1.01 GB、0 错误）；WaitQueue/认证测试沿用 |
| 文档 | 新增 `OPTIMIZATION_1_15_0_2026-12-17.md`、`RELEASE_NOTES_1_15_0.md`、本文件；README/CHANGELOG/docs 索引更新 |

## 2. 关键结果

| 指标 | 结果 |
|---|---|
| `http::handle` future | 4,872 → **1,728 B（-64.5%）** |
| 普通 FLV 在途状态 | 5.5 KB → **~2.3 KB（-97.1% vs 原始 79.3 KB）** |
| 30K 观众（v1.15） | 30,000/30,000、0 错误；峰值 RSS **514 MB**（v1.14 517 MB）；max 15.58 s；CPU 4,351 ticks；API 1.40 ms |
| 独立 Windows 50K（v1.15） | **50,000/50,000、0 失败/0 读错误**；max 11.5–13.4 s；60 s 交付 343.1 MB；峰值 RSS **1.01 GB**；0 服务端错误 |
| Windows 端口范围生效 | 修改 dynamicport 后需 ~30–60 s 生效；首次立即运行按旧 16K 端口表现（17,267 连接），等待约 2 min 后 50K 全量 |
| 全量测试 | **376 passed, 0 failed** |
| 数据面对标 | v1.12/v1.13/v1.14 结果继续适用：4,000 观众 3.12 Gbps、1,000 流 330 ticks/91 MB、100 推+100 拉 295/298 ticks、v6 3.38×/4.64× CPU 优势、10 min soak 147.0 MB |

- 30K 峰值仅再降约 3 MB：连接 future 不再是主要内存来源（剩余为 hub/客户端状态、live 队列、allocator/socket 等）；
  514 MB 仍满足 <700 MB 目标。

## 3. 验证与门禁

- 全量测试 **376 passed, 0 failed**；fmt/clippy `-D warnings` 通过；
- `release_check.ps1 -Version 1.15.0` → READY；
- Kiri release 构建 20m56s；各场景服务端日志 0 `ERROR`/`WARN`/`panic`；
- 测试后：Windows 动态端口恢复 `49152/16384`；WSL 临时别名移除、sysctl 恢复默认；进程/临时文件清理。

## 4. 升级/回滚

- 从 1.14.x 直接替换二进制；无配置/数据/协议变化；
- 回滚到 `v1.14.0` 或更早均可；已知限制见 `RELEASE_NOTES_1_15_0.md` 与 `DELIVERY_1_7_0.md` §5。

## 5. 交付物

- 源码：`main` @ `v1.15.0`；
- 文档：`docs/OPTIMIZATION_1_15_0_2026-12-17.md`、`docs/RELEASE_NOTES_1_15_0.md`、本文件、`README.md`、`CHANGELOG.md`；
- 测试/脚本：`tests/`（376 项）、`tools/independent_viewers_*`、`hybrid_viewers_kiri.sh`、`wait_queue_e2e_kiri.sh`；
- 部署与基线：`Dockerfile`、`docker-compose.yml`、`deploy/`、`config/`、`docs/`。
