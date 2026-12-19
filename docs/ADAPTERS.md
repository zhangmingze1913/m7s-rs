# Agora / Zego 客户端适配层（`web/adapters/`）

本仓库提供两个**浏览器端**兼容适配包（与 Monibuca 官网 `@monibuca/adapter-agora` /
`@monibuca/adapter-zego` 对应），底层使用 Monibuca 服务器的 **WHIP/WHEP**（`/webrtc/whip`、
`/webrtc/whep`）与房间 WebSocket（`/room/{room}/{user}`），不依赖第三方云服务。

```text
web/adapters/
├── adapter_common.js      # server URL 解析、WHEP/WHEP 信令、ICE 等待、/api/streams 轮询
├── zego/                  # @monibuca/adapter-zego
│   ├── index.js           # ZegoExpressEngine 兼容类
│   └── package.json
├── agora/                 # @monibuca/adapter-agora
│   ├── index.js           # AgoraRTC 兼容对象（AgoraClient / AgoraTrack）
│   └── package.json
├── package.json           # 本地测试入口（npm test）
└── test/adapters.test.cjs # Node 单元测试（mock WebRTC/WebSocket/getUserMedia/fetch）
```

## 使用（浏览器）

```html
<script src="/web/adapters/adapter_common.js"></script>
<script src="/web/adapters/zego/index.js"></script>
<!-- 或 -->
<script src="/web/adapters/agora/index.js"></script>
<script>
  const zg = new ZegoExpressEngine(0, "ws://your-server:8180");
  zg.on("roomStreamUpdate", async (roomID, type, streams) => {
    if (type === "ADD") {
      const media = await zg.startPlayingStream(streams[0].streamID);
      document.querySelector("video").srcObject = media;
    }
  });
  await zg.loginRoom("room-1", "", { userID: "user-1", userName: "张三" });
</script>
```

Agora 侧：

```js
const client = AgoraRTC.createClient({ mode: "rtc", codec: "h264" });
client.on("user-published", async (user, mediaType) => {
  const track = await client.subscribe(user, mediaType);
  if (mediaType === "video") track.play("remote-video-container");
});
await client.join("ws://your-server:8180", "channel-1", null, "user-1");
const [audioTrack, videoTrack] = await AgoraRTC.createMicrophoneAndCameraTracks();
await client.publish([audioTrack, videoTrack]);
```

## 协议映射

| 能力 | 实现 |
|---|---|
| 房间登录/用户事件 | WebSocket `ws://host:port/room/{roomID}/{userID}`（`password` = room token）；处理 `joined` / `userjoin` / `userleave` / `msg` |
| 房间流更新事件 | 每 1.5 s（可配 `pollMs`）轮询 `/api/streams`，diff 后触发 `roomStreamUpdate(room, "ADD"/"DELETE", ...)` 或 Agora `user-published/user-unpublished` |
| 推流 | `RTCPeerConnection` 本地 offer（gather ICE）→ `POST /webrtc/whip?app=live&stream={streamID}`（`application/sdp`） |
| 拉流 | `RTCPeerConnection` recvonly offer → `POST /webrtc/whep?app=live&stream={streamID}` → 返回 `MediaStream` |
| 本地音视频 | `navigator.mediaDevices.getUserMedia`（屏幕共享 `getDisplayMedia`）；Track 包装提供 `play/stop/close/setEnabled/setVolume/setDevice/getMediaStreamTrack` |
| 设备枚举 | `navigator.mediaDevices.enumerateDevices` → `enumDevices()`（Zego）/`getCameras/getMicrophones/getPlaybackDevices()`（Agora） |
| 广播消息 | 房间 WebSocket 发送 `{event:"msg",data}`，接收端触发 `IMRecvBroadcastMessage` |

## 支持的 API 子集

### Zego（`ZegoExpressEngine`）

- `loginRoom(roomID, token, user, config?)` / `logoutRoom(roomID?)`
- `createZegoStream(source?)` / `createStream(source?)`（`{camera:{audio,video}}`）
- `startPublishingStream(streamID, localStream)` / `stopPublishingStream(streamID)`
- `startPlayingStream(streamID, option?)` → `Promise<MediaStream>` / `stopPlayingStream(streamID)`
- `enumDevices()`、`useAudioDevice(stream, deviceID)`、`useVideoDevice(stream, deviceID)`
- `sendBroadcastMessage(roomID, message)`、`destroyEngine()`
- 事件：`roomStateChanged`、`roomUserUpdate`、`roomStreamUpdate`、`publisherStateUpdate`、
  `playerStateUpdate`、`IMRecvBroadcastMessage`、`roomOnlineUserCountUpdate`；`on/off` 可链式调用
- 本地流：`enableCamera`、`enableMicrophone`、`replaceVideoTrack`、`replaceAudioTrack`、`destroy`

### Agora（`AgoraRTC`）

- 静态：`createClient`、`createMicrophoneAudioTrack`、`createCameraVideoTrack`、
  `createScreenVideoTrack`、`createMicrophoneAndCameraTracks`、`getCameras`、`getMicrophones`、
  `getPlaybackDevices`、`checkSystemRequirements`
- Client：`join(appid, channel, token, uid?)`、`leave`、`publish(tracks)`、`unpublish`、
  `subscribe(user, mediaType)` → `AgoraTrack`、`unsubscribe(user, mediaType?)`、`on/off`
- 事件：`user-joined`、`user-left`、`user-published`、`user-unpublished`、
  `connection-state-change`、`exception`（预留）
- Track：`play(element?)`、`stop`、`close`、`setEnabled`、`setVolume`、`setDevice`、`getMediaStreamTrack`

## 验证

```bash
node web/adapters/test/adapters.test.cjs
# PASS common / PASS zego / PASS agora
# adapters: 38 assertions passed
```

测试使用 mock `RTCPeerConnection` / `WebSocket` / `getUserMedia` / `fetch`，验证：
- 房间 WebSocket URL/登录、`userjoin` → `roomUserUpdate`；`/api/streams` → `roomStreamUpdate`；
- WHIP 推流与 WHEP 拉流 URL 及 `MediaStream`/`MediaStreamTrack` 返回；
- 本地流开关、track 的 `play/setEnabled/setVolume`、设备枚举与切换；
- Agora 本地/远端 Track 方法、`user-published`、`subscribe/unsubscribe`、`publish/unpublish`、`leave`。

### 真实浏览器 E2E（`tools/adapter_browser_e2e_kiri.sh`，v1.17）

- 服务端内嵌同源资源 `/adapters/adapter_common.js`、`/adapters/zego.js`、`/adapters/agora.js`、
  `/adapters/e2e.html`；页面 `http://127.0.0.1:18080/adapters/e2e.html` 同源加载（无跨域预检）；
- ffmpeg 真实 H.264/AAC 推流 `live/e2e`；Chromium headless（fake camera/mic，
  `--disable-features=WebRtcHideLocalIpsWithMdns`）运行页面，CDP 采集结果：
  - **Zego**：`loginRoom` errorCode=0；`startPlayingStream("e2e")`（WHEP）→ `<video>` 解码
    **320×240**（`decodedFrames:true`，tracks audio+video）；`createZegoStream`（fake camera/mic）→
    `startPublishingStream("zego-browser-pub")` → **发布成功**（H264 编码器可用，tracks audio+video）；
    `stopPublishingStream/stopPlayingStream/logoutRoom/destroyEngine` 正常；
  - **Agora**：`join` uid=`agora-browser`（CONNECTING→CONNECTED→DISCONNECTED）；
    `subscribe({uid:"e2e"},"video")` → `track.play(video)` 解码 **320×240**（`decodedFrames:true`，
    kind video）；`createMicrophoneAndCameraTracks` audio+video、`getCameras`=1；`unsubscribe/leave` 正常；
- **WHEP 首答延迟**：本机 raw WHEP 实测 `status=201`、约 3.2 KB、**15.0 s** 才返回；
  v1.18 加了 ICE link-local 过滤（`M7S_WEBRTC_IPV6=1` 可关）后 fe80 WARN 消失、WARN 总数 42→16，
  但 **15 s 仍未下降**——日志显示 `checking → connected` 本身耗时 15 s（ICE 连通/重试），
  不是 gather 阻塞；适配层 WHEP/WHIP 信令超时保持 **30 s**、`waitConnected` 默认 **15 s**；
  生产环境建议单栈 IPv4/配置 `public_ip`、`port_range`，并继续分析 Pion ICE check 候选对；
  v1.19.2 实验：服务端已多次 WHEP 后，**全新 Chromium profile 首次仍 15 s**；全新浏览器内
  **并发**两个首次 WHEP 都 ~15 s（15,432/15,175 ms）；服务端/并发预热无效；
  v1.20 实验纠正：此前被当作“第二个 WHEP 7 ms”的快速连接实际是 **WHIP 发布**；本环境
  **每个 WHEP 连接约 15 s**（含 prewarm 后的 play/subscribe），WHIP 连接 5–7 ms；
  WHEP NAT 1:1 默认关闭、默认路由接口过滤（answer 仅 eth0 单端口）后仍 15 s；
  详见 `OPTIMIZATION_1_19_2_2026-12-17.md`、`OPTIMIZATION_1_20_0_2026-12-17.md`；
- Chromium 必须加 `--disable-features=WebRtcHideLocalIpsWithMdns`（与 `docs/WEBRTC.md` 一致），
  否则 mDNS `.local` 候选会导致 WHEP 失败；
- v1.18 修复 `listStreams` 解析：真实 `/api/streams` 响应是 `{code:0,data:{streams:[...]}}`，
  旧实现只读顶层/数组导致轮询事件从不触发；修复后 E2E 中
  `streamEvents=[{"room":"adapter-e2e-z","type":"ADD","ids":["e2e"]}]`、
  `published=[["e2e","video"],["e2e","audio"],["zego-browser-pub","video"]]`；
  Zego 推/拉质量事件 `publishQualityUpdate` / `playQualityUpdate` 每 2 s 触发（Node mock 测试 40 assertions）。

## 与官网完整 SDK 的差异

- 仅实现核心媒体/房间/设备/消息与状态事件；`publishQualityUpdate` / `playQualityUpdate`
  2 s 质量事件、`publishQualityUpdate` 的详细码率统计、`exception` 细粒度错误码未实现；
- 官网 Agora 适配层支持 `unpublish(tracks?)` 细粒度、`setVolume` 实际增益控制等；本实现 `setVolume`
  只保存值（Web Audio 增益未接入）；
- `roomStreamUpdate` 通过轮询 `/api/streams` 而非服务端推送房间流事件（延迟 ≤1.5 s）；
- 官网 `@monibuca/sdk` 的完整 RoomService/WHIPClient 类未纳入本仓库；本适配层直接使用
  fetch + RTCPeerConnection + WebSocket。

## 可选客户端预热 prewarm（v1.20）

- `M7SAdapters.prewarm(server, streamID, options)`：建立并保持隐藏 WHEP 会话（30 s 信令超时），返回会话（含 `media/pc/close()`）；
- Zego `engine.prewarm(streamID)`（按流去重，logoutRoom/destroyEngine 关闭）；Agora `client.prewarm(streamID)`（leave 关闭）；
- 使用：登录/发现流后调用 prewarm 并保持连接，用户播放前再 startPlayingStream/subscribe；
- **注意**：本机 headless Chromium 环境实测预热后 play/subscribe 仍 ~15 s（每个 WHEP 约 15 s），
  本 API 未在该环境证明收益；保留供真实浏览器/其他环境使用。

v1.20.1 correction: a fresh Chromium's first WHIP publish connects in ~2.3-2.5 s (incl. 2.5 s gather),
while WHEP pull in the same fresh browser still takes ~15 s, and the answer SDP differs only in
`a=recvonly` (WHIP) vs `a=sendonly` (WHEP). So the 15 s is **WHEP-direction specific**, not a
browser per-process cold start; see `OPTIMIZATION_1_20_1_2026-12-17.md`.

## 细粒度错误码与 Web Audio 增益（v1.24）

- `ERROR_CODES`: OK=0, NETWORK=1001, TIMEOUT=1002, UNAUTHORIZED=1003, FORBIDDEN=1004, NOT_FOUND=1005,
  CONFLICT=1006, BAD_REQUEST=1007, SERVER=1008, MEDIA=1009, ROOM=1010, WEBRTC=1011, INVALID_ARGUMENT=1012；
  `classifyHttp(status)`/`adapterError`；HTTP/超时/网络错误带 `code/status/url`；
- Zego 失败触发 `error` 事件 `{errorCode,code,message,action,streamID}`；Agora 触发 `exception` 事件
  `{code,msg,message,context,streamID}`（join/publish/subscribe/prewarm）；
- AgoraTrack `setVolume(0..100)` 使用真实 Web Audio：AudioContext→MediaStreamAudioSourceNode→GainNode
  （gain=volume/100）；音频 play 时静音 `<audio>` 元素避免双声；无 AudioContext 回退 `el.volume`；close 释放节点；
- Node 测试 55 assertions（新增错误码/HTTP 映射、Zego error、Agora exception、Web Audio 0.4/钳制/静音/清理）。

## v1.25.0 更新：WHEP 15 s 已修复、浏览器 WHIP H.264 偏好

- **WHEP 15 s 根因**：WHEP HTTP handler 写完 201 后仍等待 ICE Connected（≤20 s）才退出，/webrtc/whep 代理对 `Connection: close` 响应等 EOF 才转发；浏览器 ~15 s 后才收到 answer。已把连接后等待与音视频 feed 移入后台任务（whep.rs），2026-12-19 实测全新 WHEP 2,659 ms（fetch-done 146 ms）、WHIP-first 后 WHEP 152 ms；适配层 E2E：prewarm 165 / play 155 / subscribe 142 ms，`errors: []`；RAW_WHEP 9 ms。此前 v1.18–v1.23 的 15 s 分析属于历史记录，根因以 v1.25 为准。
- **浏览器 WHIP**：`whipPublish` 改用 `RTCRtpSender.getCapabilities("video")` + `setCodecPreferences(H264)`，Chromium fake camera 发布 H.264 视频 + Opus 音频（服务端自动 Opus→AAC）；实测 FLV 解码 H.264 640×480 20fps + AAC-LC 48000 Hz stereo。直接 POST SDP 仅协商 VP8 的视频仍不在 ingest 支持范围。
- 详见 `docs/OPTIMIZATION_1_25_0_2026-12-19.md` 与 `RELEASE_NOTES_1_25_0.md`。