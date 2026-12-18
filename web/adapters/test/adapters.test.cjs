"use strict";
/* Node unit tests for the Agora/Zego browser adapter surfaces with mocked
 * WebRTC/WebSocket/getUserMedia/fetch. Run: node test/adapters.test.cjs
 */
const assert = require("assert");
let assertions = 0;
function ok(cond, msg) { assertions++; assert.ok(cond, msg); }
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

class MockTrack {
  constructor(kind) { this.kind = kind; this.enabled = true; this.stopped = false; }
  stop() { this.stopped = true; }
  async applyConstraints() {}
}
class MockMediaStream {
  constructor(tracks = []) { this._tracks = tracks.slice(); }
  addTrack(t) { this._tracks.push(t); }
  removeTrack(t) { this._tracks = this._tracks.filter((x) => x !== t); }
  getTracks() { return this._tracks.slice(); }
  getAudioTracks() { return this._tracks.filter((t) => t.kind === "audio"); }
  getVideoTracks() { return this._tracks.filter((t) => t.kind === "video"); }
}
let fetchCalls = [];
let streamList = [];
class MockPC {
  constructor(cfg) {
    this.cfg = cfg; this.iceGatheringState = "new"; this.connectionState = "new";
    this.localDescription = null; this.remoteDescription = null; this._listeners = {};
    this.transceivers = []; this.sentTracks = [];
    MockPC.last = this;
  }
  addEventListener(n, f) { (this._listeners[n] = this._listeners[n] || new Set()).add(f); }
  removeEventListener(n, f) { this._listeners[n] && this._listeners[n].delete(f); }
  _fire(n) { for (const f of Array.from(this._listeners[n] || [])) f(); }
  addTransceiver(kind) { this.transceivers.push(kind); }
  addTrack(t) { this.sentTracks.push(t); }
  async createOffer() { return { type: "offer", sdp: "v=0 offer" }; }
  async setLocalDescription(d) {
    this.localDescription = d; this.iceGatheringState = "complete"; this._fire("icegatheringstatechange");
  }
  async setRemoteDescription(d) {
    this.remoteDescription = d; this.connectionState = "connected"; this._fire("connectionstatechange");
    if (this._isWhep && this.ontrack) this.ontrack({ track: new MockTrack("video"), streams: [] });
  }
  async getStats() {
    const m = new Map();
    m.set("out", { type: "outbound-rtp", bytesSent: 1000, packetsSent: 10 });
    m.set("in", { type: "inbound-rtp", bytesReceived: 2000, packetsReceived: 20 });
    return m;
  }
  close() { this.connectionState = "closed"; this._fire("connectionstatechange"); }
}
class MockWS {
  constructor(url) {
    this.url = url; this.sent = []; this.closed = false; this.readyState = 1;
    MockWS.instances.push(this);
    setTimeout(() => { if (!this.closed && this.onopen) this.onopen(); }, 0);
  }
  send(d) { this.sent.push(d); }
  close() { this.closed = true; this.readyState = 3; if (this.onclose) this.onclose(); }
  emit(obj) { if (this.onmessage) this.onmessage({ data: typeof obj === "string" ? obj : JSON.stringify(obj) }); }
}
MockWS.instances = [];
class MockAudioContext {
  constructor() {
    this.destination = {};
    this.closed = false;
    this.gainNode = null;
    MockAudioContext.last = this;
  }
  createMediaStreamSource() { return { disconnected: false, connect() { return this; }, disconnect() { this.disconnected = true; } }; }
  createGain() {
    const g = { gain: { value: 1 }, disconnected: false, connect() { return this; }, disconnect() { this.disconnected = true; } };
    this.gainNode = g;
    return g;
  }
  close() { this.closed = true; }
}

globalThis.MediaStream = MockMediaStream;
globalThis.RTCPeerConnection = MockPC;
globalThis.WebSocket = MockWS;
globalThis.AudioContext = MockAudioContext;
globalThis.navigator = {
  mediaDevices: {
    async getUserMedia(c) {
      const out = [];
      if (c.video) out.push(new MockTrack("video"));
      if (c.audio) out.push(new MockTrack("audio"));
      return new MockMediaStream(out);
    },
    async enumerateDevices() {
      return [
        { kind: "videoinput", deviceId: "cam1", label: "Camera 1" },
        { kind: "audioinput", deviceId: "mic1", label: "Mic 1" },
        { kind: "audiooutput", deviceId: "spk1", label: "Speaker 1" },
      ];
    },
  },
};
globalThis.fetch = async (url, init = {}) => {
  const u = String(url);
  fetchCalls.push({ url: u, method: init.method || "GET" });
  if (u.includes("/api/streams")) {
    return { ok: true, status: 200, text: async () => JSON.stringify({ code: 0, data: { streams: streamList } }), headers: { get: () => null } };
  }
  if (u.includes("/webrtc/whep")) {
    MockPC.last._isWhep = true;
    return { ok: true, status: 201, text: async () => "v=0 answer", headers: { get: () => null } };
  }
  if (u.includes("/webrtc/whip")) {
    return { ok: true, status: 201, text: async () => "v=0 answer", headers: { get: () => null } };
  }
  if ((init.method || "GET") === "DELETE") {
    return { ok: true, status: 204, text: async () => "", headers: { get: () => null } };
  }
  return { ok: true, status: 200, text: async () => "{}", headers: { get: () => null } };
};
const BASE_FETCH = globalThis.fetch;

const C = require("../adapter_common.js");
const { ZegoExpressEngine } = require("../zego/index.js");
const { AgoraRTC } = require("../agora/index.js");

async function testCommon() {
  const s = C.parseServer("ws://127.0.0.1:8180");
  ok(s.httpBase === "http://127.0.0.1:8180", "parse httpBase");
  ok(s.wsBase === "ws://127.0.0.1:8180", "parse wsBase");
  ok(C.adaptive === undefined, "common exports only helpers");
  const ps = await C.prewarm("ws://127.0.0.1:18180", "stream-1");
  ok(ps.media.getTracks().length === 1, "common prewarm WHEP session");
  ps.close();
  ok(C.classifyHttp(401) === C.ERROR_CODES.UNAUTHORIZED && C.classifyHttp(403) === C.ERROR_CODES.FORBIDDEN, "classifyHttp 401/403");
  ok(C.classifyHttp(404) === C.ERROR_CODES.NOT_FOUND && C.classifyHttp(500) === C.ERROR_CODES.SERVER, "classifyHttp 404/500");
  globalThis.fetch = async () => ({ ok: false, status: 404, text: async () => "not found", headers: { get: () => null } });
  try {
    await C.whepPlay("ws://127.0.0.1:18180", "missing");
    ok(false, "whep 404 should reject");
  } catch (e) {
    ok(e.code === C.ERROR_CODES.NOT_FOUND && e.status === 404, "whep 404 fine-grained code");
  }
  globalThis.fetch = BASE_FETCH;
}

async function testZego() {
  streamList = [{ app: "live", name: "stream-1", video_codec: "h264", audio_codec: "" }];
  const engine = new ZegoExpressEngine(0, "ws://127.0.0.1:18180");
  const events = { stream: [], user: [], pub: [], play: [], msg: [], pubq: [], playq: [] };
  engine.on("roomStreamUpdate", (room, type, list) => events.stream.push([room, type, list.map((x) => x.streamID)]));
  engine.on("roomUserUpdate", (room, type, list) => events.user.push([room, type, list]));
  engine.on("publisherStateUpdate", (e) => events.pub.push(e.state));
  engine.on("playerStateUpdate", (e) => events.play.push(e.state));
  engine.on("IMRecvBroadcastMessage", (e) => events.msg.push(e.message));
  engine.on("publishQualityUpdate", (id, info) => events.pubq.push([id, info]));
  engine.on("playQualityUpdate", (id, info) => events.playq.push([id, info]));
  const login = engine.loginRoom("room-1", "", { userID: "user-1", userName: "张三" });
  await sleep(20);
  const ws = MockWS.instances[MockWS.instances.length - 1];
  ok(ws.url === "ws://127.0.0.1:18180/room/room-1/user-1", "zego room ws url: " + ws.url);
  ws.emit({ event: "joined", data: { token: "room-1:user-1:1", userList: ["user-1"] } });
  const r = await login;
  ok(r.errorCode === 0, "zego login errorCode");
  ws.emit({ event: "userjoin", userId: "user-2", data: { userId: "user-2", userList: ["user-1", "user-2"] } });
  ok(events.user.length === 1 && events.user[0][1] === "ADD", "zego roomUserUpdate ADD");
  await sleep(60);
  ok(events.stream.some((e) => e[1] === "ADD" && e[2].includes("stream-1")), "zego roomStreamUpdate ADD from /api/streams");
  const warm = await engine.prewarm("stream-1");
  ok(warm.media.getTracks().length === 1, "zego prewarm session");
  ok((await engine.prewarm("stream-1")) === warm, "zego prewarm reuses session");

  const local = await engine.createZegoStream({ camera: { audio: true, video: true } });
  ok(local.stream.getTracks().length === 2, "zego createZegoStream 2 tracks");
  local.enableCamera(false);
  ok(local.stream.getVideoTracks()[0].enabled === false, "zego enableCamera(false)");
  local.enableMicrophone(false);
  ok(local.stream.getAudioTracks()[0].enabled === false, "zego enableMicrophone(false)");
  await engine.startPublishingStream("stream-1", local);
  ok(fetchCalls.some((c) => c.method === "POST" && c.url.includes("/webrtc/whip?app=live&stream=stream-1")), "zego WHIP publish");
  ok(events.pub.includes("PUBLISHING"), "zego publisherStateUpdate");
  await sleep(2150);
  ok(events.pubq.length >= 1 && events.pubq[0][0] === "stream-1" && events.pubq[0][1].bytes === 1000, "zego publishQualityUpdate");
  await engine.stopPublishingStream("stream-1");
  ok(events.pub.includes("NO_PUBLISH"), "zego stopPublishing NO_PUBLISH");

  const media = await engine.startPlayingStream("stream-1");
  ok(media instanceof MockMediaStream && media.getTracks().length === 1, "zego startPlayingStream media");
  ok(fetchCalls.some((c) => c.url.includes("/webrtc/whep?app=live&stream=stream-1")), "zego WHEP play");
  ok(events.play.includes("PLAYING"), "zego playerStateUpdate");
  await sleep(2150);
  ok(events.playq.length >= 1 && events.playq[0][0] === "stream-1" && events.playq[0][1].bytes === 2000, "zego playQualityUpdate");
  await engine.stopPlayingStream("stream-1");
  ws.emit({ event: "msg", userId: "user-2", data: "hello" });
  ok(events.msg.includes("hello"), "zego IMRecvBroadcastMessage");
  ok(engine.sendBroadcastMessage("room-1", "hi"), "zego sendBroadcastMessage");
  ok(ws.sent.some((s) => JSON.parse(s).event === "msg" && JSON.parse(s).data === "hi"), "zego broadcast frame");
  const devs = await engine.enumDevices();
  ok(devs.cameras.length === 1 && devs.microphones.length === 1 && devs.speakers.length === 1, "zego enumDevices");
  ok(await engine.useVideoDevice(local, "cam1"), "zego useVideoDevice");
  const zerrs = [];
  engine.on("error", (e) => zerrs.push(e));
  globalThis.fetch = async () => ({ ok: false, status: 403, text: async () => "forbidden", headers: { get: () => null } });
  try {
    await engine.startPlayingStream("bad-stream");
    ok(false, "zego 403 should reject");
  } catch (e) {
    ok(e.code === C.ERROR_CODES.FORBIDDEN && e.status === 403, "zego 403 fine-grained code");
  }
  ok(zerrs.length === 1 && zerrs[0].errorCode === C.ERROR_CODES.FORBIDDEN && zerrs[0].action === "startPlayingStream" && zerrs[0].streamID === "bad-stream", "zego error event with fine-grained code");
  globalThis.fetch = BASE_FETCH;
  await engine.destroyEngine();
  ok(ws.closed, "zego destroy closes ws");
}

async function testAgora() {
  streamList = [{ app: "live", name: "remote-1", video_codec: "h264", audio_codec: "" }];
  ok(AgoraRTC.checkSystemRequirements() === true, "agora checkSystemRequirements");
  const [audio, video] = await AgoraRTC.createMicrophoneAndCameraTracks();
  ok(audio.kind === "audio" && video.kind === "video", "agora local tracks");
  const el = { srcObject: null, play: async () => {} };
  await video.play(el);
  ok(el.srcObject && el.srcObject.getVideoTracks().length === 1, "agora track.play attaches stream");
  video.setEnabled(false);
  ok(video.getMediaStreamTrack().enabled === false, "agora track.setEnabled");
  video.setVolume(50);
  ok(video._volume === 50, "agora track.setVolume");
  const cams = await AgoraRTC.getCameras();
  ok(cams.length === 1 && cams[0].deviceId === "cam1", "agora getCameras");

  const client = AgoraRTC.createClient({ mode: "rtc", codec: "h264" });
  const events = { state: [], published: [], joined: [] };
  client.on("connection-state-change", (s) => events.state.push(s));
  client.on("user-published", (u, t) => events.published.push([u.uid, t]));
  client.on("user-joined", (u) => events.joined.push(u.uid));
  const join = client.join("ws://127.0.0.1:18180", "channel-1", null, "user-1");
  await sleep(20);
  const ws = MockWS.instances[MockWS.instances.length - 1];
  ok(ws.url === "ws://127.0.0.1:18180/room/channel-1/user-1", "agora room ws url: " + ws.url);
  ws.emit({ event: "joined", data: { token: "t", userList: ["user-1"] } });
  const uid = await join;
  ok(uid === "user-1", "agora join returns uid");
  ok(events.state.includes("CONNECTED"), "agora connection-state-change CONNECTED");
  await sleep(60);
  ok(events.published.some((e) => e[0] === "remote-1" && e[1] === "video"), "agora user-published remote");

  await client.publish([audio, video]);
  ok(fetchCalls.some((c) => c.url.includes("/webrtc/whip?app=live&stream=channel-1-user-1")), "agora publish WHIP");
  const remoteUser = { uid: "remote-1" };
  const track = await client.subscribe(remoteUser, "video");
  ok(track.kind === "video", "agora subscribe video track");
  ok(fetchCalls.some((c) => c.url.includes("/webrtc/whep?app=live&stream=remote-1")), "agora subscribe WHEP");
  const aw = await client.prewarm("remote-1");
  ok(aw.media.getTracks().length === 1, "agora prewarm session");
  ok(remoteUser._remoteStream && remoteUser._remoteStream.getVideoTracks().length === 1, "agora remote MediaStream attached");
  const el2 = { srcObject: null, play: async () => {} };
  await track.play(el2);
  ok(el2.srcObject === remoteUser._remoteStream, "agora remote track.play");
  // Web Audio gain: setVolume maps 0..100 to gain 0..1 and mutes the element to avoid double playback.
  const ael = { srcObject: null, muted: false, volume: 1, play: async () => {} };
  await audio.play(ael);
  ok(audio._gainNode && audio._audioCtx && MockAudioContext.last.closed === false, "agora audio play creates Web Audio graph");
  audio.setVolume(40);
  ok(Math.abs(audio._gainNode.gain.value - 0.4) < 1e-9 && ael.muted === true, "agora Web Audio gain 0.4 + element muted");
  ok(audio.setVolume(150) === 100 && Math.abs(audio._gainNode.gain.value - 1) < 1e-9, "agora setVolume clamps to 100");
  const aCtx = audio._audioCtx;
  audio.close();
  ok(aCtx.closed === true && audio._gainNode === null && audio._audioCtx === null, "agora audio close tears down Web Audio graph");
  const aexc = [];
  client.on("exception", (e) => aexc.push(e));
  globalThis.fetch = async () => ({ ok: false, status: 403, text: async () => "forbidden", headers: { get: () => null } });
  try {
    await client.subscribe({ uid: "forbidden-stream" }, "video");
    ok(false, "agora 403 should reject");
  } catch (e) {
    ok(e.code === C.ERROR_CODES.FORBIDDEN, "agora 403 fine-grained code");
  }
  ok(aexc.length === 1 && aexc[0].code === C.ERROR_CODES.FORBIDDEN && aexc[0].context === "subscribe", "agora exception event with fine-grained code");
  globalThis.fetch = BASE_FETCH;
  await client.unsubscribe(remoteUser);
  await client.unpublish();
  await client.leave();
  ok(events.state.includes("DISCONNECTED"), "agora leave state");
}

(async () => {
  try {
    await testCommon();
    console.log("PASS common");
    await testZego();
    console.log("PASS zego");
    await testAgora();
    console.log("PASS agora");
    console.log(`adapters: ${assertions} assertions passed`);
    process.exit(0);
  } catch (e) {
    console.error("FAIL", e);
    process.exit(1);
  }
})();
