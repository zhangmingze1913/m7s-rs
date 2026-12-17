# m7s-rs v1.17.0 Release Notes

发布日期：2026-12-17。

本轮收尾 Agora/Zego 适配层：服务端内嵌同源适配脚本与 E2E 页面，真实 Chromium headless +
ffmpeg H.264/AAC 推流跑通浏览器 E2E；修正 WHEP 信令超时（服务器 ICE gather 约 15 s）；
评估 allocator/jemalloc 与余项（100K 需第二台压测机、Opus→AAC 未实现、IDR 列表不引入）。

## 1. 代码与工具

### 1.1 同源内嵌适配资源（`src/http.rs`）

- 新增路由：
  - `GET /adapters/adapter_common.js`
  - `GET /adapters/zego.js`
  - `GET /adapters/agora.js`
  - `GET /adapters/e2e.html`
- 通过 `include_str!` 打包进二进制（与 `/sdk.js` 一致）；浏览器页面同源加载，无需跨域预检；
  文档更新 `docs/ADAPTERS.md`。

### 1.2 浏览器 E2E（`tools/adapter_browser_e2e_kiri.sh`）

- m7s-rs（18080/11935）+ ffmpeg 真实 H.264/AAC 推流 `live/e2e` →
  Chromium headless（fake camera/mic、`--disable-features=WebRtcHideLocalIpsWithMdns`）打开
  `http://127.0.0.1:18080/adapters/e2e.html` → `cdp_adapter_e2e.mjs` 收集 `E2E_RESULT`；
- 页面覆盖：
  - Zego：`loginRoom` → `startPlayingStream("e2e")`（WHEP）→ `<video>` 解码 `videoWidth/videoHeight`；
    `roomStreamUpdate` 事件；若 Chromium 有 H264 编码器，尝试 `createZegoStream` →
    `startPublishingStream("zego-browser-pub")` → API 出现该流 → stop；
  - Agora：`createClient/join` → `subscribe({uid:"e2e"},"video")` → `track.play(video)` → 解码尺寸；
    `createMicrophoneAndCameraTracks` / `getCameras`；`user-published`、状态事件；
- 诊断：raw WHEP（无 AbortController）测得服务器响应耗时约 **15 s**（多接口 ICE gather/IPv6
  link-local 绑定重试），因此把适配层 WHEP/WHIP 信令超时从 10 s 提高到 **30 s**、
  `waitConnected` 默认 15 s；这是浏览器 E2E 首轮 AbortError 的根因；
- 注意：Chromium 需要 `--disable-features=WebRtcHideLocalIpsWithMdns`（与 `docs/WEBRTC.md` 一致）；
  否则 mDNS `.local` 候选会使 WHEP 连接失败。

### 1.3 jemalloc / allocator 评估（未切换）

- Kiri 发布二进制为 musl 动态链接（`/lib/ld-musl-x86_64.so.1`），未安装 `libjemalloc`，
  离线依赖缓存无 `tikv-jemallocator`；自适应 out 上限已把 30K/50K 峰值降到 410 MB / 789 MB；
- 切换 jemalloc 需新增 C 依赖（musl 工具链/编译时间/体积）且收益未证明；本轮仅评估、不改默认构建。

## 2. 浏览器 E2E 结果

- `bash tools/adapter_browser_e2e_kiri.sh`：**`errors:[]`**；
  - Zego：`loginRoom` errorCode=0；`startPlayingStream("e2e")` WHEP → `<video>` 解码 **320×240**
    （audio+video tracks）；`createZegoStream` + `startPublishingStream("zego-browser-pub")` **发布成功**；
  - Agora：`join` uid=`agora-browser`（CONNECTING→CONNECTED→DISCONNECTED）；
    `subscribe({uid:"e2e"},"video")` → `track.play` 解码 **320×240**；本地采集 audio+video、cameras=1；
  - `RAW_WHEP {"status":201,"bytes":3239,"ms":15006,"state":"connected"}`：WHEP 首答约 15 s 是首轮
    AbortError 根因；适配层信令超时 10→30 s、`waitConnected` 8→15 s 后通过；
  - 事件说明：`e2e` 在登录前已存在，`roomStreamUpdate`/`user-published` 不补发初始事件
    （数组为空），新流才会触发；
  - 服务端应用 0 ERROR/panic；WARN 为 webrtc-rs IPv6 link-local 绑定重试（环境已知）。

## 3. 验证与文档

- 全量测试 **376 passed, 0 failed**；fmt/clippy `-D warnings` 通过；适配层 Node 测试 38 assertions；
- `release_check.ps1 -Version 1.17.0` → READY；
- 新增 `docs/OPTIMIZATION_1_17_0_2026-12-17.md`、`docs/DELIVERY_1_17_0.md`；
  更新 `docs/ADAPTERS.md`、`README.md`、`CHANGELOG.md`、`docs/README.md`；
- 测试后清理进程/日志/临时 profile，sysctl/端口恢复默认。

## 4. 已知限制

- 100K 全量需 ≥2 台独立压测机（本环境仅一台 Windows 主机 + 一个 WSL；独立 Windows 50K 全量）；
- WHEP 首答在本机约 15 s（多接口 IPv6 link-local gather 重试），生产环境建议使用单栈 IPv4 /
  配置 `public_ip` 与 `port_range`；
- 适配层未覆盖质量上报/细粒度错误码/Web Audio 增益；自动 Opus→AAC 未实现；独立 IDR 列表不引入；
- 其余同前：`tcpdump` 501、无 JT1078/官方 Admin/三级上报、GB28181/ONVIF 未真机联调。
