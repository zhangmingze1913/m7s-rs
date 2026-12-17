# m7s-rs v1.21.0 交付说明（WHEP track 顺序实验）

日期：2026-12-17  
版本：`1.21.0`  
Tag / Release：`v1.21.0`  
基线：[DELIVERY_1_20_1.md](DELIVERY_1_20_1.md)

- 改动：`whep.rs` 在 `set_remote_description` 前 `add_track(video/audio)`（保留后续方向设置）；
- 结果：WHIP first 1,104 ms；WHEP after WHIP **15,135 ms** → 假设不成立；适配层 E2E `errors:[]`、
  解码 320×240、WHIP 发布成功、事件正常；15 s 仍在；
- 结论：prewarm/NAT/接口/候选数量/track 顺序均已排除；WHEP 方向特定 15 s 待继续（debug 日志/抓包/Pion
  controlled agent 时序/ICE 角色）；
- 验证：Rust **376 passed**；Node **44 assertions**；`release_check.ps1 -Version 1.21.0` → READY；
- 交付物：`main` @ `v1.21.0`、tag `v1.21.0`、GitHub Release、文档 `OPTIMIZATION_1_21_0_2026-12-17.md`。
