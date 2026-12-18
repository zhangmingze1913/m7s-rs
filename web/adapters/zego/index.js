/* @monibuca/adapter-zego — ZegoExpressEngine-compatible facade over the
 * Monibuca WHIP/WHEP + room WebSocket stack. Browser SDK surface; Node tests
 * inject mock WebSocket/RTCPeerConnection/getUserMedia.
 */
(function (root) {
  "use strict";
  const C = root.M7SAdapters || (typeof require === "function" ? require("../adapter_common.js") : null);

  class Emitter {
    constructor() { this._events = new Map(); }
    on(name, fn) {
      if (!this._events.has(name)) this._events.set(name, new Set());
      this._events.get(name).add(fn);
      return this;
    }
    off(name, fn) {
      if (!this._events.has(name)) return this;
      if (fn) this._events.get(name).delete(fn);
      else this._events.delete(name);
      return this;
    }
    emit(name, ...args) {
      const set = this._events.get(name);
      if (set) for (const fn of Array.from(set)) {
        try { fn(...args); } catch (e) { setTimeout(() => { throw e; }); }
      }
    }
  }

  function wrapTrack(track) {
    return {
      kind: track.kind,
      getMediaStreamTrack() { return track; },
    };
  }

  function localMediaContainer(stream, tracks) {
    return {
      stream,
      tracks,
      enableCamera(enable) {
        tracks.filter((t) => t.kind === "video").forEach((t) => { t.enabled = !!enable; });
      },
      enableMicrophone(enable) {
        tracks.filter((t) => t.kind === "audio").forEach((t) => { t.enabled = !!enable; });
      },
      replaceVideoTrack(next) {
        const old = tracks.find((t) => t.kind === "video");
        const nt = next && (next.getMediaStreamTrack ? next.getMediaStreamTrack() : next);
        if (!nt || nt.kind !== "video") return false;
        if (old) { try { old.stop(); } catch (_) {} stream.removeTrack(old); }
        stream.addTrack(nt);
        const i = tracks.indexOf(old);
        if (i >= 0) tracks[i] = nt;
        return true;
      },
      replaceAudioTrack(next) {
        const old = tracks.find((t) => t.kind === "audio");
        const nt = next && (next.getMediaStreamTrack ? next.getMediaStreamTrack() : next);
        if (!nt || nt.kind !== "audio") return false;
        if (old) { try { old.stop(); } catch (_) {} stream.removeTrack(old); }
        stream.addTrack(nt);
        const i = tracks.indexOf(old);
        if (i >= 0) tracks[i] = nt;
        return true;
      },
      destroy() {
        tracks.forEach((t) => { try { t.stop(); } catch (_) {} });
        stream.getTracks().forEach((t) => { try { stream.removeTrack(t); } catch (_) {} });
      },
    };
  }

  class ZegoExpressEngine extends Emitter {
    constructor(appID, server, options) {
      super();
      this.appID = appID;
      this.server = server || "ws://127.0.0.1:8180";
      this.options = Object.assign({ app: "live", pollMs: 1500 }, options || {});
      this._srv = C.parseServer(this.server);
      this._roomID = null;
      this._userID = null;
      this._ws = null;
      this._pollTimer = null;
      this._players = new Map();
      this._publishers = new Map();
      this._pubTimers = new Map();
      this._playTimers = new Map();
      this._warm = new Map();
      this._localStreams = new Set();
      this._remoteStreams = new Set();
      this._destroyed = false;
    }

    _streamList() {
      return C.listStreams(this._srv);
    }

    /** Normalize to a fine-grained code and emit Zego-style `error` event. */
    _emitError(e, action, extra) {
      const code = (e && e.code) || C.ERROR_CODES.WEBRTC;
      const info = Object.assign(
        { errorCode: code, code, message: String((e && e.message) || e), action },
        extra || {},
      );
      this.emit("error", info);
      return e;
    }

    async loginRoom(roomID, token, user, _config) {
      if (this._destroyed) return { errorCode: 1, state: "DESTROYED" };
      const userID = (user && (user.userID || user.userId || user.id)) || "user";
      this._roomID = String(roomID);
      this._userID = String(userID);
      this.emit("roomStateChanged", { roomID: this._roomID, state: "CONNECTING" });
      const wsUrl = `${this._srv.wsBase}/room/${encodeURIComponent(this._roomID)}/${encodeURIComponent(this._userID)}` +
        (token ? `?password=${encodeURIComponent(token)}` : "");
      await new Promise((resolve, reject) => {
        const ws = new root.WebSocket(wsUrl);
        this._ws = ws;
        let joined = false;
        const timer = setTimeout(() => { if (!joined) { try { ws.close(); } catch (_) {} reject(this._emitError(C.adapterError(C.ERROR_CODES.TIMEOUT, "room join timeout"), "loginRoom")); } }, 8000);
        ws.onopen = () => {};
        ws.onerror = () => { if (!joined) { clearTimeout(timer); reject(this._emitError(C.adapterError(C.ERROR_CODES.ROOM, "room websocket error"), "loginRoom")); } };
        ws.onclose = () => {
          if (!joined) { clearTimeout(timer); reject(this._emitError(C.adapterError(C.ERROR_CODES.ROOM, "room websocket closed"), "loginRoom")); }
          this.emit("roomStateChanged", { roomID: this._roomID, state: "DISCONNECTED" });
        };
        ws.onmessage = (ev) => {
          const text = typeof ev.data === "string" ? ev.data : String(ev.data || "");
          let msg = null;
          try { msg = JSON.parse(text); } catch (_) {}
          if (!msg) {
            this.emit("IMRecvBroadcastMessage", { fromUserID: "", message: text });
            return;
          }
          if (msg.event === "joined") {
            joined = true;
            clearTimeout(timer);
            const users = (msg.data && msg.data.userList) || [];
            this.emit("roomStateChanged", { roomID: this._roomID, state: "CONNECTED" });
            this.emit("roomOnlineUserCountUpdate", users.length);
            resolve({ errorCode: 0, token: msg.data && msg.data.token, users });
          } else if (msg.event === "userjoin") {
            const users = (msg.data && msg.data.userList) || [];
            this.emit("roomUserUpdate", this._roomID, "ADD", [msg.userId || (msg.data && msg.data.userId)]);
            this.emit("roomOnlineUserCountUpdate", users.length);
          } else if (msg.event === "userleave") {
            const users = (msg.data && msg.data.userList) || [];
            this.emit("roomUserUpdate", this._roomID, "DELETE", [msg.userId || (msg.data && msg.data.userId)]);
            this.emit("roomOnlineUserCountUpdate", users.length);
          } else if (msg.event === "msg") {
            this.emit("IMRecvBroadcastMessage", {
              fromUserID: msg.userId || "",
              message: msg.data !== undefined ? msg.data : msg.message,
            });
          } else {
            this.emit("IMRecvBroadcastMessage", { fromUserID: "", message: text });
          }
        };
      });
      this._startStreamPolling();
      return { errorCode: 0 };
    }

    _startStreamPolling() {
      this._stopStreamPolling();
      let known = new Set();
      const tick = async () => {
        if (!this._roomID || this._destroyed) return;
        try {
          const list = await this._streamList();
          const next = new Map();
          for (const s of list) {
            const app = s.app || this.options.app || "live";
            const name = s.name || s.stream || s.key;
            if (!name) continue;
            if (app !== (this.options.app || "live")) continue;
            next.set(name, {
              streamID: name,
              userID: s.user_id || s.userId || name,
              app,
              videoCodec: s.video_codec || "",
              audioCodec: s.audio_codec || "",
            });
          }
          const added = [...next.keys()].filter((k) => !known.has(k)).map((k) => next.get(k));
          const removed = [...known].filter((k) => !next.has(k)).map((k) => ({ streamID: k, userID: k }));
          known = new Set(next.keys());
          if (added.length) this.emit("roomStreamUpdate", this._roomID, "ADD", added);
          if (removed.length) this.emit("roomStreamUpdate", this._roomID, "DELETE", removed);
        } catch (_) {}
      };
      tick();
      this._pollTimer = setInterval(tick, this.options.pollMs || 1500);
    }

    _stopStreamPolling() {
      if (this._pollTimer) { clearInterval(this._pollTimer); this._pollTimer = null; }
    }

    async logoutRoom(_roomID) {
      this._stopStreamPolling();
      this._closeWarm();
      if (this._ws) { try { this._ws.close(); } catch (_) {} this._ws = null; }
      this.emit("roomStateChanged", { roomID: this._roomID, state: "DISCONNECTED" });
      this._roomID = null;
      return { errorCode: 0 };
    }

    async createZegoStream(source) {
      source = source || {};
      const camera = source.camera || {};
      const wantVideo = camera.video !== false && source.video !== false;
      const wantAudio = camera.audio !== false && source.audio !== false;
      const md = root.navigator && root.navigator.mediaDevices;
      if (!md || typeof md.getUserMedia !== "function") throw new Error("getUserMedia unavailable");
      const stream = await md.getUserMedia({ audio: wantAudio, video: wantVideo });
      const tracks = stream.getTracks ? stream.getTracks() : [];
      const local = localMediaContainer(stream, tracks);
      this._localStreams.add(local);
      return local;
    }

    async createStream(source) {
      const local = await this.createZegoStream(source);
      return local.stream;
    }

    async startPublishingStream(streamID, localStream, options) {
      const tracks = localStream && localStream.tracks ? localStream.tracks :
        localStream && localStream.stream ? localStream.stream.getTracks() : [];
      let session;
      try {
        session = await C.whipPublish(this._srv, String(streamID), tracks,
          Object.assign({ app: this.options.app, iceServers: this.options.iceServers }, options || {}));
      } catch (e) { throw this._emitError(e, "startPublishingStream", { streamID: String(streamID) }); }
      this._publishers.set(String(streamID), session);
      this._startQuality(String(streamID), session.pc, "pub");
      this.emit("publisherStateUpdate", { streamID: String(streamID), state: "PUBLISHING" });
      return session;
    }

    _startQuality(id, pc, kind) {
      const timers = kind === "pub" ? this._pubTimers : this._playTimers;
      this._stopQuality(id, kind);
      if (!pc || typeof pc.getStats !== "function") return;
      let lastBytes = 0, lastPackets = 0, lastAt = Date.now();
      const timer = setInterval(async () => {
        try {
          const stats = await pc.getStats();
          let bytes = 0, packets = 0;
          stats.forEach((r) => {
            if (kind === "pub" && r.type === "outbound-rtp") {
              bytes += r.bytesSent || 0; packets += r.packetsSent || 0;
            }
            if (kind === "play" && r.type === "inbound-rtp") {
              bytes += r.bytesReceived || 0; packets += r.packetsReceived || 0;
            }
          });
          const now = Date.now();
          const ms = Math.max(1, now - lastAt);
          const db = bytes >= lastBytes ? bytes - lastBytes : 0;
          const dp = packets >= lastPackets ? packets - lastPackets : 0;
          lastBytes = bytes; lastPackets = packets; lastAt = now;
          const info = {
            streamID: id, bytes: db, packets: dp,
            kbps: Math.round((db * 8) / ms), timestamp: now,
          };
          if (kind === "pub") this.emit("publishQualityUpdate", id, info);
          else this.emit("playQualityUpdate", id, info);
        } catch (_) {}
      }, this.options.qualityMs || 2000);
      timers.set(id, timer);
    }

    _stopQuality(id, kind) {
      const timers = kind === "pub" ? this._pubTimers : this._playTimers;
      const t = timers.get(id);
      if (t) { clearInterval(t); timers.delete(id); }
    }

    async stopPublishingStream(streamID) {
      const id = String(streamID);
      this._stopQuality(id, "pub");
      const s = this._publishers.get(id);
      if (s) { await s.close(); this._publishers.delete(id); }
      this.emit("publisherStateUpdate", { streamID: id, state: "NO_PUBLISH" });
    }

    async startPlayingStream(streamID, option) {
      const id = String(streamID);
      let session;
      try {
        session = await C.whepPlay(this._srv, id,
          Object.assign({ app: this.options.app, iceServers: this.options.iceServers }, option || {}));
      } catch (e) { throw this._emitError(e, "startPlayingStream", { streamID: id }); }
      this._players.set(id, session);
      this._remoteStreams.add(session.media);
      this._startQuality(id, session.pc, "play");
      this.emit("playerStateUpdate", { streamID: id, state: "PLAYING" });
      if (session.media.getTracks().length === 0) {
        await new Promise((resolve) => {
          const timer = setTimeout(resolve, 600);
          const wait = () => {
            if (session.media.getTracks().length > 0) { clearTimeout(timer); resolve(); }
            else setTimeout(wait, 20);
          };
          wait();
        });
      }
      return session.media;
    }

    /**
     * Optional sequential warm-up: hold a hidden WHEP session so the browser's
     * first-connection ICE cold start (~15 s in headless Chromium) happens before
     * user playback. Subsequent startPlayingStream calls complete in ms.
     */
    async prewarm(streamID, option) {
      const id = String(streamID);
      if (this._warm.has(id)) return this._warm.get(id);
      let session;
      try {
        session = await C.prewarm(this._srv, id,
          Object.assign({ app: this.options.app, iceServers: this.options.iceServers }, option || {}));
      } catch (e) { throw this._emitError(e, "prewarm", { streamID: id }); }
      this._warm.set(id, session);
      return session;
    }

    _closeWarm() {
      for (const s of this._warm.values()) { try { s.close(); } catch (_) {} }
      this._warm.clear();
    }

    async stopPlayingStream(streamID) {
      const id = String(streamID);
      this._stopQuality(id, "play");
      const s = this._players.get(id);
      if (s) { s.close(); this._players.delete(id); this._remoteStreams.delete(s.media); }
      this.emit("playerStateUpdate", { streamID: id, state: "NO_PLAY" });
    }

    async enumDevices() {
      const list = await C.enumerateDevices();
      return {
        cameras: list.filter((d) => d.kind === "videoinput").map((d) => ({ deviceID: d.deviceId, deviceName: d.label })),
        microphones: list.filter((d) => d.kind === "audioinput").map((d) => ({ deviceID: d.deviceId, deviceName: d.label })),
        speakers: list.filter((d) => d.kind === "audiooutput").map((d) => ({ deviceID: d.deviceId, deviceName: d.label })),
      };
    }

    async useAudioDevice(localStream, deviceID) {
      const tracks = localStream && localStream.tracks ? localStream.tracks : [];
      for (const t of tracks.filter((x) => x.kind === "audio" && x.applyConstraints)) {
        try { await t.applyConstraints({ deviceId: { exact: deviceID } }); return true; } catch (_) {}
      }
      return false;
    }

    async useVideoDevice(localStream, deviceID) {
      const tracks = localStream && localStream.tracks ? localStream.tracks : [];
      for (const t of tracks.filter((x) => x.kind === "video" && x.applyConstraints)) {
        try { await t.applyConstraints({ deviceId: { exact: deviceID } }); return true; } catch (_) {}
      }
      return false;
    }

    sendBroadcastMessage(roomID, message) {
      if (!this._ws) return false;
      try {
        this._ws.send(JSON.stringify({ event: "msg", userId: this._userID, data: message }));
        return true;
      } catch (_) { return false; }
    }

    async destroyEngine() {
      this._destroyed = true;
      this._stopStreamPolling();
      this._closeWarm();
      for (const id of Array.from(this._players.keys())) await this.stopPlayingStream(id).catch(() => {});
      for (const id of Array.from(this._publishers.keys())) await this.stopPublishingStream(id).catch(() => {});
      for (const s of this._localStreams) { try { s.destroy(); } catch (_) {} }
      this._localStreams.clear();
      if (this._ws) { try { this._ws.close(); } catch (_) {} this._ws = null; }
      this.emit("roomStateChanged", { roomID: this._roomID, state: "DISCONNECTED" });
      this._events.clear();
    }
  }

  root.ZegoExpressEngine = ZegoExpressEngine;
  if (typeof module !== "undefined" && module.exports) module.exports = { ZegoExpressEngine };
})(typeof window !== "undefined" ? window : globalThis);
