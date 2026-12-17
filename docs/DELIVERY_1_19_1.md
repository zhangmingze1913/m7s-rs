# m7s-rs v1.19.1 交付说明（最终全场景复测与对标）

日期：2026-12-17  
版本：`1.19.1`  
Tag / Release：`v1.19.1`  
基线：[DELIVERY_1_19_0.md](DELIVERY_1_19_0.md)、[FINAL_BENCHMARK_1_19_0_2026-12-17.md](FINAL_BENCHMARK_1_19_0_2026-12-17.md)

- 本轮为文档补丁（无 Rust 代码变化）：对 v1.19.0 构建做全场景复测并形成最终对标报告。
- 关键结果：30K **403.4 MB**（30000/30000、0 错误）；扇出 4K **3.099 Gbps**（150 MB）；1K 流/1K 观众
  **91.9 MB / 340 ticks**；全链路 100 推+100 拉 **143.1 MB / 300 ticks**；并发 1K/5K/10K 全量、峰值 35.8 MB；
  v6 对标 m7s CPU **3.41×/4.67× 更少**、RSS **3.12×/3.77× 更少**；独立 Windows 50K
  **50,000/50,000、峰值 787.5 MB、0 错误**。
- 验证：Rust **376 passed**；Node 适配层 **40 assertions**；`release_check.ps1 -Version 1.19.1` → READY。
- 测试后 Windows 端口恢复 49152/16384；WSL 别名/sysctl 恢复；进程/日志/临时文件清理。
- 交付物：`main` @ `v1.19.1`、tag `v1.19.1`、GitHub Release、最终报告
  `docs/FINAL_BENCHMARK_1_19_0_2026-12-17.md`。
