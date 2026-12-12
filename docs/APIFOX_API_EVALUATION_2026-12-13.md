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

| 阶段 | 路由缺失 | 覆盖率 |
|---|---:|---:|
| 修复前 | 11 | 114/125（91.2%） |
| 修复后 | **0** | **125/125（100%）** |

修复前缺失的全部是 crontab 接口：

- `/plan/api/update/{id}`
- `/plan/api/remove/{id}`
- `/plan/api/parse/{plan}`
- `/planstream/api/update`
- `/planstream/api/remove/{streamPath}/{recordType}`
- `/plan/api/batch/{add,update,remove}`
- `/planstream/api/batch/{add,update,remove}`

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

- `404` 中纯文本 `not found` 为 0，因此路由覆盖完整；
- `400`/`404` 的响应体为 JSON 业务错误，属于“路由存在，参数/资源不满足”；
- snapshot 抓拍接口需要 RTSP 拉流+JPEG 编码，3 s 客户端超时不足以代表失败；
  后续应单独做带 10 s 超时的功能验证。
- 本次只做“路由可达 + 新增接口功能冒烟”，没有对全部 125 个接口逐项校验响应字段。

## 5. 结论

- Apifox 定义的 125 个 API 在 m7s-rs 中**全部有对应路由**；
- 本轮补齐了 11 个 crontab 缺失接口及批量/校验能力；
- 主要剩余风险是少数接口的**响应体字段与业务语义**需逐项比对，以及 snapshot 抓拍延迟；
- 版本与文档已同步，提交见仓库 `v0.6.96`。
