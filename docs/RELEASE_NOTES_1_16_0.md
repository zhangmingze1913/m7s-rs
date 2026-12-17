# m7s-rs v1.16.0 Release Notes

发布日期：2026-12-17。

本轮执行建议 1 与 3：通过固定上限实验定位 30K 峰值来自 live `out` 队列，落地**按码率自适应慢观众上限**
与 **out 缓冲对象池**；实现 **Agora/Zego 客户端适配包**（`web/adapters/`）；评估并记录 IDR 列表 / Opus→AAC。

## 1. 30K 内存根因与优化

- 固定上限实验（v1.15 二进制）：256 KB→514 MB；32 KB→506 MB；16 KB→**360–371 MB**（-27.7%），
  30K 仍全量、0 读错误；但 16 KB 使高码率 4,000 观众扇出从 7.85 GB 跌至 1.39 GB → 需自适应；
- 根因：连接风暴 15 s 期间每观众 live `out` 队列累积 16–32 KB（Vec 容量放大），非连接 future；
- **自适应上限**：hub 按最近批次字节/时间估算码率 EMA（α=0.5），
  `cap = clamp(rate*3, 16 KiB, 256 KiB)`（约 3 秒码率）；`M7S_FLV_HUB_MAX_BUFFER` 可显式固定；
- **out 对象池**：每 hub 保存 ≤8 个、容量 ≤64 KB 的空闲 `out` Vec，观众断开回收、新观众复用。

### 结果

| 场景 | v1.15.0 | **v1.16.0** |
|---|---:|---:|
| 30K 观众峰值 RSS | 514 MB | **410 MB（-20.3%）** |
| 30K 结果 | 30000/30000、0 错误 | 30000/30000、0 错误；max 19.67 s；CPU 4,370 ticks；API 1.42 ms |
| 独立 Windows 50K 峰值 RSS | 1.01 GB | **789 MB（-22.3%）** |
| 独立 Windows 50K 结果 | 50,000/50,000 | **50,000/50,000、0 失败/0 读错误**；max 11.3–12.5 s；60 s 交付 328.1 MB |
| 4,000 观众高码率扇出 | 3.12 Gbps / RSS 148 MB | **3.14 Gbps / RSS 144 MB**（1K 781 Mbps、2K 1.61 Gbps），0 错误 |

- Windows dynamic port 范围切换到 55K 需较长生效时间（本轮约 90 s 时仍部分生效：30,828/50K；
  再等 1–2 min 后 50K 全量）——反复观察为 30–120 s 过渡期，已记录。

## 2. Agora / Zego 客户端适配层（`web/adapters/`）

- 新增 `adapter_common.js`、`zego/index.js`、`agora/index.js`、两个 `package.json` 与 Node 测试；
- 房间：`ws://host:port/room/{room}/{user}`；流事件：轮询 `/api/streams` diff（1.5 s）；
- 推流：`RTCPeerConnection` offer → `POST /webrtc/whip?app=live&stream=...`；
- 拉流：`POST /webrtc/whep?app=live&stream=...` → `MediaStream` / `AgoraTrack`；
- Zego：`loginRoom/logoutRoom/createZegoStream/startPublishingStream/stopPublishingStream/
  startPlayingStream/stopPlayingStream/enumDevices/useAudioDevice/useVideoDevice/sendBroadcastMessage/destroyEngine`
  + 状态/房间/流/广播事件；Agora：`createClient/join/leave/publish/unpublish/subscribe/unsubscribe` +
  本地/远端 Track 与静态设备方法；
- 测试：`node web/adapters/test/adapters.test.cjs` → **38 assertions passed**（mock WebRTC/WebSocket/getUserMedia/fetch）；
- 边界：未做真实摄像头/麦克风浏览器 E2E；质量事件/细粒度错误码/`setVolume` 实际增益未实现；文档 `docs/ADAPTERS.md`。

## 3. 独立 IDR 列表 / 自动 Opus→AAC（评估记录）

- IDR 列表：`for_each_recent` 无分配扫描 256 槽已足够（每观众加入不 clone GOP），30K 峰值由 live 队列解释；
  不引入独立 ArcSwap IDR 列表（收益不足）；
- 自动 Opus→AAC：需要 Opus 解码/AAC 编码依赖与转码管线（延迟、同步、重采样），当前依赖树不含编解码库；
  记录为独立转码插件/外接 ffmpeg 的后续工作，不伪称已实现。

## 4. 验证与文档

- 全量测试 **376 passed, 0 failed**；fmt/clippy `-D warnings` 通过；
- 客户端适配层 Node 测试 38 assertions；`release_check.ps1 -Version 1.16.0` → READY；
- 新增 `docs/OPTIMIZATION_1_16_0_2026-12-17.md`、`docs/ADAPTERS.md`、`docs/DELIVERY_1_16_0.md`、`web/adapters/*`；
- 测试后 Windows 动态端口恢复 49152/16384；WSL 别名/sysctl/进程/临时文件清理。

## 5. 已知限制

- 100K 全量需 ≥2 台独立压测机（独立 Windows 50K 全量；共置 ~65K 连接）；
- Agora/Zego 适配层未在真实浏览器/摄像头 E2E；自动 Opus→AAC、独立 IDR 列表未实现；
- 评分/质量事件、错误码细粒度、Web Audio 增益控制等完整 SDK 能力未覆盖；
- 其余同前：`tcpdump` 501、无 JT1078/官方 Admin/三级上报、GB28181/ONVIF 未真机联调。
