# m7s-rs v1.16.0 交付说明（自适应慢观众上限、out 对象池、Agora/Zego 适配层）

日期：2026-12-17  
版本：`1.16.0`  
Tag / Release：`v1.16.0`  
基线：[DELIVERY_1_15_0.md](DELIVERY_1_15_0.md)、[DELIVERY_1_14_0.md](DELIVERY_1_14_0.md)、[DELIVERY_1_7_0.md](DELIVERY_1_7_0.md)

## 1. 本轮工作（建议 1 + 建议 3）

| 项 | 内容 |
|---|---|
| 30K 根因实验 | 固定上限 256KB→514MB、32KB→506MB、16KB→360–371MB（30K 全量、0 错误）；16KB 使高码率 4,000 观众扇出退化到 1.39GB → 需按码率自适应 |
| 自适应上限 | hub 估算码率 EMA（批次字节/dt，α=0.5），`cap=clamp(rate*3, 16KiB, 256KiB)`；`M7S_FLV_HUB_MAX_BUFFER` 仍可固定覆盖 |
| out 对象池 | 每 hub `free_out` ≤8 个/≤64KB 的 Vec 回收复用 |
| Agora/Zego 适配层 | `web/adapters/`：房间 WS、`/api/streams` 流事件、WHIP/WHEP、本地/远端 Track、设备、广播、事件；Node 测试 38 assertions |
| IDR/Opus→AAC | IDR 列表评估不引入（无分配扫描已足够）；自动 Opus→AAC 未实现（缺编解码依赖/独立转码管线），文档记录 |
| 复测 | 30K 410MB；扇出 4K 3.14Gbps；独立 Windows 50K 789MB；全量测试 376；适配层 38 assertions |
| 文档 | 新增 `OPTIMIZATION_1_16_0_2026-12-17.md`、`ADAPTERS.md`、`RELEASE_NOTES_1_16_0.md`、本文件；README/CHANGELOG/docs 索引更新 |

## 2. 关键结果

| 指标 | v1.15.0 | **v1.16.0** |
|---|---:|---:|
| 30K 观众峰值 RSS | 514 MB | **410 MB（-20.3%）** |
| 30K 结果 | 30000/30000、0 错误 | 30000/30000、0 错误；max 19.67 s；CPU 4,370；API 1.42 ms |
| 独立 Windows 50K 峰值 RSS | 1.01 GB | **789 MB（-22.3%）** |
| 独立 Windows 50K 结果 | 50,000/50,000 | **50,000/50,000、0 失败/0 读错误**；max 11.3–12.5 s；60 s 交付 328.1 MB |
| 4,000 观众高码率扇出 | 3.12 Gbps / RSS 148 MB | **3.14 Gbps / RSS 144 MB**（1K 781 Mbps、2K 1.61 Gbps） |
| 全量测试 | 376 | **376 passed, 0 failed** |
| 适配层 Node 测试 | — | **38 assertions passed**（common/zego/agora） |

- 固定 16KB 对低码率最好（360–371MB）但损伤高码率扇出；自适应在两者间取得平衡：30K 410MB、4K 扇出 3.14Gbps；
- Windows 动态端口 55K 生效约需 1–2 min（本轮 90s 时仍部分生效 30,828/50K；再等 1–2min 后全量）；已记录。

## 3. 交付物

- 源码：`main` @ `v1.16.0`；
- 文档：`docs/OPTIMIZATION_1_16_0_2026-12-17.md`、`docs/ADAPTERS.md`、`docs/RELEASE_NOTES_1_16_0.md`、本文件、`README.md`、`CHANGELOG.md`；
- 客户端适配层：`web/adapters/adapter_common.js`、`web/adapters/zego/{index.js,package.json}`、
  `web/adapters/agora/{index.js,package.json}`、`web/adapters/package.json`、`web/adapters/test/adapters.test.cjs`；
- 测试/脚本：`tests/`（376 项）、`tools/independent_viewers_*`、`hybrid_viewers_kiri.sh`、`wait_queue_e2e_kiri.sh`；
- 部署与基线：`Dockerfile`、`docker-compose.yml`、`deploy/`、`config/`、`docs/`。

## 4. 验证与门禁

- 全量测试 **376 passed, 0 failed**；fmt/clippy `-D warnings` 通过；
- `release_check.ps1 -Version 1.16.0` → READY；客户端 Node 测试 38 assertions passed；
- Kiri release 构建 22m49s；各场景服务端日志 0 `ERROR`/`WARN`/`panic`；
- 测试后 Windows 端口恢复 49152/16384；WSL 别名移除、sysctl 恢复默认；进程/日志/临时文件清理。

## 5. 升级/回滚

- 从 1.15.x 直接替换二进制；`M7S_FLV_HUB_MAX_BUFFER` 默认由固定 256KB 改为自适应 16–256KB（显式设置仍固定）；
- 无配置/数据/协议变化；客户端适配层为新增文件；
- 回滚到 `v1.15.0` 或更早均可；已知限制见 `RELEASE_NOTES_1_16_0.md` 与 `DELIVERY_1_7_0.md` §5。
