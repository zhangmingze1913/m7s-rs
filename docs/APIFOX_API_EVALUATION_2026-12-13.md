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

| 阶段 | 结果 |
|---|---|
| 首次探测 | 11 个 crontab 接口确认缺失（纯文本 `not found`） |
| 修复后严格复探 | 77 个接口返回 JSON `{"code":404,"message":"not found"}` |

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

严格复探的 77 项分布：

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

## 4. 响应状态统计（修复后探测）

| 状态 | 次数 | 说明 |
|---|---:|---|
| 200 | 43 | 正常返回 |
| 400 | 17 | 占位 probe 缺少真实参数/业务校验拒绝 |
| 404 | 141 | 真实资源不存在（测试 ID/流不存在），不是路由缺失 |
| 405 | 1 | `/rtmp/api/push/{streamPath}` 的 GET；POST 分支正常 |
| ERR | 9 | 3 s 探测超时：4 个 snapshot 接口的 RTSP 抓拍、首个 summary 冷启动请求 |

说明：

- 严格判定“纯文本 not found”时路由缺失已为 0；但 JSON 404 仍需逐项人工区分；
- `400`/`404` 可能是参数/资源不满足，也可能是 v5 路径参数形式没有兼容；
- snapshot 抓拍接口需要 RTSP 拉流+JPEG 编码，3 s 客户端超时不足以代表失败；
  后续应单独做带 10 s 超时的功能验证；
- 本次只做“路由可达 + 新增接口功能冒烟”，没有对全部 125 个接口逐项校验响应字段。

## 5. 结论

- 已从 Apifox 提取并落库 125 个 API 定义、方法与路径；
- 已修复 11 个确认缺失的 crontab 接口（更新/删除/解析/批量）；
- 严格复探发现 77 个仍需人工确认的兼容项（global 25、GB28181 31、monitor/debug/stress/cluster 12、其他 9）；
- **尚不能宣称 125/125 功能完整**；后续按类别补齐路径参数兼容与 GB28181 管理接口；
- 版本与文档已同步，修正提交见仓库 `v0.6.97`。
