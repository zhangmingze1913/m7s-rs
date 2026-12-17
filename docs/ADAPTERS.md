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

**未在真实浏览器/摄像头环境执行 E2E**（当前环境无可用摄像头/麦克风与浏览器自动化）；
媒体面协议路径与服务器已验证的 WHIP/WHEP（ffmpeg/Chromium 历史 E2E）一致，但真实设备采集、
自动播放策略与跨浏览器兼容需在目标浏览器验证。

## 与官网完整 SDK 的差异

- 仅实现核心媒体/房间/设备/消息与状态事件；`publishQualityUpdate` / `playQualityUpdate`
  2 s 质量事件、`publishQualityUpdate` 的详细码率统计、`exception` 细粒度错误码未实现；
- 官网 Agora 适配层支持 `unpublish(tracks?)` 细粒度、`setVolume` 实际增益控制等；本实现 `setVolume`
  只保存值（Web Audio 增益未接入）；
- `roomStreamUpdate` 通过轮询 `/api/streams` 而非服务端推送房间流事件（延迟 ≤1.5 s）；
- 官网 `@monibuca/sdk` 的完整 RoomService/WHIPClient 类未纳入本仓库；本适配层直接使用
  fetch + RTCPeerConnection + WebSocket。
