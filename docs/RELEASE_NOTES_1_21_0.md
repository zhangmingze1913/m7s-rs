# m7s-rs v1.21.0 Release Notes

发布日期：2026-12-17。WHEP track/transceiver 顺序实验（E2E 功能通过；15 s 仍未解决）。

## 1. 代码改动（`crates/m7s-plugin-webrtc/src/whep.rs`）

- 在 `set_remote_description(offer)` 之前先 `pc.add_track(video_track)`（`has_video` 时）与
  `pc.add_track(audio_track)`（有音频时），随后保留原 transceiver 方向设置；
- 假设：WHEP 在 remote description 之后才 `set_sender_track`+`set_direction(Sendonly)` 导致 ICE 延迟；
- 试验：`whip_first_probe_kiri.sh` → WHIP 1,104 ms connected；WHEP after WHIP **15,135 ms** → 假设不成立；
- 适配层 E2E：`prewarmMs=15307 / playMs=15157 / subscribeMs=15161 / RAW_WHEP ms=15006`；
  `errors:[]`；Zego/Agora 解码 320×240；Zego WHIP 发布成功；流事件/本地采集正常 → **功能无回归**；
- 改动保留（E2E/测试通过、功能等价），仅作为已排除实验，无性能收益；文档明确记录。

## 2. 结论：WHEP 方向 15 s 的已排除项

- 已排除：prewarm、WHEP NAT 1:1、多接口/候选数量、track/transceiver 设置顺序；
- 已确认：WHIP（浏览器 sendonly/服务端 recvonly）~1–2.5 s；WHEP（浏览器 recvonly/服务端 sendonly）
  ~15 s；answer SDP 仅方向不同；
- 下一步：全量 debug 日志/抓包看 WHEP 时 Pion/浏览器 STUN 时序；检查 Pion controlled agent 在
  sendonly answer 下是否等待/不主动 checks；尝试提前 RTCP/RTP、ICE 角色/lite 或浏览器侧策略。

## 3. 验证与文档

- 适配层 Node **44 assertions**；Rust 全量 **376 passed, 0 failed**；fmt/clippy `-D warnings`；
- `release_check.ps1 -Version 1.21.0` → READY；
- 新增 `docs/OPTIMIZATION_1_21_0_2026-12-17.md`、`docs/RELEASE_NOTES_1_21_0.md`、`docs/DELIVERY_1_21_0.md`；
  更新 ADAPTERS/WEBRTC/README/CHANGELOG/docs 索引；数据面未改，既有性能结果继续适用。

## 4. 已知限制

- WHEP 每次连接 ~15 s（WHIP ~1–2.5 s 含 gather）；适配层 30 s 超时；
- 100K 需 ≥2 台独立压测机；Opus→AAC 未实现；IDR 列表不引入；jemalloc 未切换；
- 适配层真实物理摄像头/多浏览器 E2E、细粒度错误码、Web Audio 增益未覆盖；`tcpdump` 501 等。
