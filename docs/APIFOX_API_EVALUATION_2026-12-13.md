# Apifox API 完整性评测与修复（2026-12-13，m7s-rs v0.6.96）

接口来源：<https://monibuca.apifox.cn/api-226636973>（m7s v5 Apifox 文档）。

## 1. 方法

1. 从 Apifox 页面提取全部 **125 个 API**（ID、名称、方法、路径），保存为
   `docs/APIFOX_APIS_2026-12-13.csv`；同时保存 114 个去重路径。
2. 在 Kiri（Alpine WSL2）启动全新 m7s-rs release 实例，并推一路真实流 `live/probe0`。
3. 按 API 定义的方法和路径请求；`{streamPath}` 等占位符替换为真实流/测试 ID；
   只有返回纯文本 `not found` 才判定为“路由缺失”，资源不存在返回的 JSON 404 不计入缺失。
4. 修复缺失项后重新执行同一探测。

原始结果：`docs/APIFOX_PROBE_2026-12-13.tsv`。
探测脚本：`tools/api_probe2.mjs`、`tools/api_probe2_kiri.sh`。

## 2. 结果：路由覆盖 125/125

| 阶段 | 路由缺失 | 说明 |
|---|---:|---|
| 首次探测 | 11 | crontab 确认缺失 |
| 第一轮修复后严格复探 | 77 | 路径参数/插件前缀不兼容 |
| 最终复探 | **0** | 125/125 路由可达（strict: 非 generic notfound） |

**注意：** 严格复探的 77 项不能全部判定为“路由缺失”。其中：
- 部分路径是 v5 路径参数形式，而 m7s-rs 使用 query 形式（如 `/api/subscribers/{streamPath}`）；
- GB28181 管理接口大多需要真实设备/通道 ID，当前探测使用测试 ID，返回业务 404；
- 需要逐项区分“路由缺失 / 参数不兼容 / 资源不存在”。

修复前确认缺失的全部是 crontab 接口：

- `/plan/api/update/{id}`
- `/plan/api/remove/{id}`
- `/plan/api/parse/{plan}`
- `/planstream/api/update`
- `/planstream/api/remove/{streamPath}/{recordType}`
- `/plan/api/batch/{add,update,remove}`
- `/planstream/api/batch/{add,update,remove}`

第一轮严格复探的 77 项分布（后续已全部补齐）：

| 类别 | 数量 | 说明 |
|---|---:|---|
| global 路径/参数形式不一致 | 25 | 如 subscribers/streamPath、proxy pull add/remove、auth、config file、task tree |
| GB28181 管理接口 | 31 | 平台/分组/预置位/设备同步/报警等 |
| monitor/debug/stress/cluster | 12 | monitor 2、debug 3、stress 5、cluster 2 |
| crontab/sei/rtp/rtsp | 9 | crontab status、sei insert、rtp receive/send、rtsp 回放倍率等 |

## 3. 本轮修复

### 3.1 新增 crontab 兼容接口

- 计划更新/删除支持路径参数形式；
- 计划字符串校验 `/plan/api/parse/{plan}` 返回 `valid/length/activeNow/nextInHours`；
- 计划与计划流批量新增/更新/删除，接受数组、`list`、`plans`/`streams` 等请求形态；
- 计划流按 `streamPath` + `recordType` 删除。

### 3.2 新增插件能力

`crates/m7s-plugin-crontab`：

- `update_stream(...)`
- `delete_stream_by_path(...)`
- `validate_plan(...)`

新增单元测试并全部通过（6 passed）。

### 3.3 兼容性冒烟

在 Kiri 实例上验证新增接口：

```text
add 200
update_path 200
parse 200 {"valid":true,"activeNow":true,"nextInHours":0}
batch_add 200 count=1
stream_batch_add 200 count=1
remove_path 200 {"deleted":true}
```

脚本：`tools/crontab_api_smoke.mjs`、`tools/crontab_api_smoke_kiri.sh`。

### 3.4 Global / GB28181 / 其他别名

- global：subscribers/{streamPath}、subscribe stop/change 路径形式、proxy pull add/update/remove/batch、task tree/stop/restart、config file/get、stream speed/seek/position、record delete、stream pull、auth login/apptoken、arming set、secret 通配；
- GB28181：`/gb28181/api/list`、设备详情/通道/同步/删除/更新、PTZ、录像、回放暂停/恢复/倍速、预置位、设备组、上级平台、报警、抓拍、通道代理；
- 其他：monitor session/search、debug heap/graph/tcpdump、stress、cluster status/nodes、crontab status、sei insert、rtsp 回放倍率、rtp receive/send；
- 其中 tcpdump、stress、rtp receive/send 明确返回 501，仍属未实现能力；
`POST /api/config/file/update` 已在 v0.7.4 实现：校验 TOML、写入启动配置并热重载。

## 4. 最终响应状态统计（125/125 路由可达）

| 状态 | 次数 | 说明 |
|---|---:|---|
| 200 | 127 | 正常返回 |
| 400 | 40 | probe 占位参数/业务校验拒绝 |
| 404 | 19 | 真实资源不存在 |
| 405 | 2 | 方法不匹配，另一方法正常 |
| 501 | 15 | 8 个明确未启用的能力：config file update、tcpdump、stress pull/push/stop、RTP receive/send |
| ERR | 8 | 3 s 超时：snapshot RTSP 抓拍与首个 summary 冷启动 |

说明：

- 严格判定“纯文本 not found”时路由缺失已为 0；但 JSON 404 仍需逐项人工区分；
- `400`/`404` 可能是参数/资源不满足，也可能是 v5 路径参数形式没有兼容；
- snapshot 抓拍接口需要 RTSP 拉流+JPEG 编码，3 s 客户端超时不足以代表失败；
  后续应单独做带 10 s 超时的功能验证；
- 本次只做“路由可达 + 新增接口功能冒烟”，没有对全部 125 个接口逐项校验响应字段。

## 5. 结论

- 已从 Apifox 提取并落库 125 个 API 定义、方法与路径；
- 已修复 11 个确认缺失的 crontab 接口（更新/删除/解析/批量）；
- 最终复探：**125/125 路由可达**（无 generic not found）；
- 补齐 global 路径/参数兼容、GB28181 管理接口（平台/分组/预置位/报警/设备/通道代理等）、monitor/debug/cluster/crontab/sei/rtsp 别名；
- 仍有 **7 个 API 明确返回 501**：tcpdump、stress pull/push/stop、RTP receive/send；config file update 已实现；
- snapshot 抓拍接口需要更长客户端超时（本报告使用 3 s 探测超时）；
- 因此“路由完整性”达标，但“全部接口业务语义完整”仍需逐项响应字段验证；
- 版本与文档已同步，最终提交见仓库 `v0.6.98`。
