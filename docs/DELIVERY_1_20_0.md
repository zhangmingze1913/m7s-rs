# m7s-rs v1.20.0 交付说明（prewarm 实验、WHEP 默认候选修正、接口过滤）

日期：2026-12-17  
版本：`1.20.0`  
Tag / Release：`v1.20.0`  
基线：[DELIVERY_1_19_2.md](DELIVERY_1_19_2.md)、[FINAL_BENCHMARK_1_19_0_2026-12-17.md](FINAL_BENCHMARK_1_19_0_2026-12-17.md)

## 1. 改动

| 项 | 内容 |
|---|---|
| 适配层 prewarm | `M7SAdapters.prewarm`、Zego `engine.prewarm`、Agora `client.prewarm`（按流去重，logout/leave/destroy 关闭）；Node 测试 **44 assertions** |
| WHEP NAT 1:1 | 仅 `M7S_WEBRTC_PUBLIC_IP` 非空时启用；默认公布真实接口 IP（不再默认 127.0.0.1） |
| 接口过滤 | `apply_interface_filter`：默认仅 Linux 默认路由接口（eth0），`M7S_WEBRTC_INTERFACE` 可覆盖；WHEP answer 候选从 4→2 条（eth0 单端口） |
| E2E 页面 | 记录 `prewarmMs`、`playMs`、`agora.subscribeMs` |

## 2. 结果（v1.20 构建 E2E）

- `prewarmMs=15257`、`playMs=15155`、`subscribeMs=15147`、`RAW_WHEP ms=15005` → **prewarm 未降低 WHEP 延迟**；
- 关闭 NAT 1:1 默认 → 候选真实 IP，仍 15,005 ms；默认路由过滤 → 候选仅 eth0 单端口，仍 15,005 ms；
- 重新核对：v1.18 “第二个 WHEP 7 ms”实为 **WHIP 发布连接**；本环境 **每个 WHEP 约 15 s**、WHIP 5–7 ms；
- 功能：`errors:[]`；Zego/Agora 解码 320×240；Zego WHIP 发布成功；事件正常；0 应用 ERROR/panic；
- 验证：Node **44 assertions**；Rust **376 passed**；`release_check.ps1 -Version 1.20.0` → READY。

## 3. 交付物

- 源码：`main` @ `v1.20.0`、tag `v1.20.0`、GitHub Release；
- 文档：`docs/OPTIMIZATION_1_20_0_2026-12-17.md`、`docs/RELEASE_NOTES_1_20_0.md`、本文件；
- 代码：`crates/m7s-plugin-webrtc/src/{lib,whep,whip}.rs`、`web/adapters/{adapter_common.js,zego/index.js,agora/index.js,test/adapters.test.cjs}`、`tools/adapter_e2e.html`、`tools/warmup_*`。
