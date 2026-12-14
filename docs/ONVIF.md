# ONVIF

## 服务端

- 默认监听 `:8083`（随 ONVIF 插件启用）；
- WS-Discovery：UDP `239.255.255.250:3702`，`ProbeMatches` 返回 `NetworkVideoTransmitter`；
- Device Service：`/onvif/device_service`
  - `GetDeviceInformation`、`GetCapabilities`、`GetStreamUri`、`GetServices`、`GetServiceCapabilities`、`GetScopes`、`GetSystemDateAndTime`、`GetNetworkInterfaces`；
- Media/Media2：`GetProfiles`、`GetVideoEncoderConfigurations`、`GetVideoSources`、`GetVideoSourceConfigurations`、`GetAudioSources`、`GetAudioEncoderConfigurations`、`GetVideoEncoderConfigurationOptions`、`SetVideoEncoderConfiguration`；
- PTZ：`ContinuousMove`、`Stop`、`GetStatus`、`AbsoluteMove`、`RelativeMove`、`GetConfigurations`、`SetPreset`、`GetPresets`、`GotoPreset`、`RemovePreset`；
- Events：`GetEventProperties`、`CreatePullPointSubscription`、`PullMessages`；
- 鉴权：`M7S_ONVIF_USER` / `M7S_ONVIF_PASSWORD` 启用 WS-Security UsernameToken + PasswordDigest；
- `GetStreamUri` 返回本机 RTSP 地址（默认 `rtsp://127.0.0.1:8554/live/test`）。

## 客户端与自动拉流

- `m7s_plugin_onvif::client::OnvifClient`：Device/Media/PTZ、WS-Security、WS-Discovery；
- 自动拉流：

```text
GET /api/onvif/pull?endpoint=http://cam/onvif/device_service&profile=profile1&stream=live/cam
```

流程：`GetStreamUri` → `rtsp_pull::pull()`。

## 测试

```text
tests/onvif_client.rs              mock 设备 + discovery
tests/onvif_pull.rs                stream uri → RTSP pull
onvif_extended_surface            Media2/PTZ/Events
```

## 限制

- 真实 ONVIF 摄像头/厂商差异（WS-Discovery/WS-Security/Profile URI）未联调；
- 硬件 PTZ 未接入；
- `GetStreamUri` 目前为固定映射，真实设备需按 profile/stream 配置。
