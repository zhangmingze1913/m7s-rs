# m7s-rs v1.13.0 交付说明（独立 Windows 压测机 50K 全量、混合 100K 尝试、HLS 404 收口）

日期：2026-12-17  
版本：`1.13.0`  
Tag / Release：`v1.13.0`  
基线：[DELIVERY_1_12_0.md](DELIVERY_1_12_0.md)、[DELIVERY_1_11_0.md](DELIVERY_1_11_0.md)、[DELIVERY_1_7_0.md](DELIVERY_1_7_0.md)

## 1. 本轮工作

| 项 | 内容 |
|---|---|
| 独立压测机 | Windows 主机（i5-4210M 4 线程/12 GB）`flv_pull_load.exe` → Kiri WSL 服务端（4 vCPU/10 GB）；WSL 临时别名 172.30.144.59–65；Windows 动态端口临时扩到 55K（测试后恢复 49152/16384） |
| 50K 独立结果 | **50,000/50,000 connected、50,000 headers、0 failed/0 read_errors**；max_connect 8.4–10.1 s；峰值 RSS **1.09 GB**；API 3.6 ms；0 服务端错误 |
| 混合 100K | Windows 4×12,500 + WSL 2×25,000 同发；Windows 41,179 连接、WSL 6,118 连接；物理 4 线程竞争，未超越独立 50K；100K 需 ≥2 台独立压测机 |
| 差异收口 | HLS WaitQueue：`wait_timeout>0` 等待超时后缺失流返回 **404**（不再 200 空播放列表）；`wait_timeout=0` 旧行为不变；E2E 断言 |
| 复测 | 30K / 独立 50K / WaitQueue FLV+HLS E2E / 全量测试 374 / fmt/clippy/gate |
| 文档 | 新增 `OPTIMIZATION_1_13_0_2026-12-17.md`、`RELEASE_NOTES_1_13_0.md`、本文件；README/CHANGELOG/docs 索引更新；独立压测脚本入库 |

## 2. 关键结果

| 指标 | 结果 |
|---|---|
| 独立 Windows 50K 观众 | **50,000/50,000 全量成功；0 失败/0 读错误**；峰值 RSS 1.09 GB；max 8.4–10.1 s |
| Windows 端口默认范围（16,384） | 15,697/50K（端口耗尽） |
| Windows 50,000 端口 | 48,994/50K（TIME_WAIT 残留） |
| Windows 55,000 端口（TIME_WAIT 清空） | **50,000/50K 全量** |
| 混合 100K（Windows+WSL） | 合计约 47K 连接；物理 4 线程饱和；0 服务端错误 |
| HLS WaitQueue 缺失流 | 等待后 **404 stream not found**（`wait_timeout>0`） |
| HLS WaitQueue 先订阅后推流 | 200 `#EXTM3U`（v1.12 E2E：4.76 s） |
| 30K 观众（v1.13 构建） | **30,000/30,000、0 错误**；峰值 RSS **514 MB**、max 15.50 s、CPU 4,350 ticks、API 1.30 ms |
| 全量测试 | 374 passed, 0 failed |

## 3. 验证与门禁

- 全量测试 **374 passed, 0 failed**；fmt/clippy `-D warnings` 通过；
- `release_check.ps1 -Version 1.13.0` → READY；
- Kiri release 构建时间见报告；各场景服务端日志 0 `ERROR`/`WARN`/`panic`；
- 测试后：Windows 动态端口恢复 `49152 / 16384`；WSL sysctl 恢复默认；Kiri 进程/别名/临时文件清理。

## 4. 升级/回滚

- 从 1.12.x 直接替换二进制；无配置/数据变化；
- HLS 缺失流在 `wait_timeout>0` 时由 200 空播放列表改为 404（`wait_timeout=0` 不变）；
- 回滚到 `v1.12.0` 或更早均可；已知限制见 `RELEASE_NOTES_1_13_0.md` 与 `DELIVERY_1_7_0.md` §5。

## 5. 交付物

- 源码：`main` @ `v1.13.0`；
- 文档：`docs/OPTIMIZATION_1_13_0_2026-12-17.md`、`docs/RELEASE_NOTES_1_13_0.md`、本文件、`README.md`、`CHANGELOG.md`；
- 脚本：`tools/independent_viewers_kiri_server.sh`、`independent_viewers_kiri_status.sh`、
  `independent_viewers_kiri_sample.sh`、`independent_viewers_windows.ps1`、`hybrid_viewers_kiri.sh`、
  `wait_queue_e2e_kiri.sh`（FLV+HLS）；
- 部署与基线：`Dockerfile`、`docker-compose.yml`、`deploy/`、`config/`、`docs/`。
