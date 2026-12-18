/* @monibuca/adapter-agora — AgoraRTC-compatible facade over the Monibuca
 * WHIP/WHEP + room WebSocket stack. Browser SDK surface with Node-testable
 * mocks for RTCPeerConnection / getUserMedia / WebSocket.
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

  class AgoraTrack {
    constructor(track, stream, kind) {
      this.track = track;
      this.kind = kind || track.kind;
      this._stream = stream || null;
      this._volume = 100;
      this.enabled = track.enabled !== false;
      this._audioCtx = null;
      this._gainNode = null;
      this._audioSrc = null;
      this._el = null;
    }
    /**
     * Lazily build a Web Audio gain graph for audio tracks so setVolume()
     * applies real gain (0..100 -> gain 0..1). Falls back to element volume
     * when AudioContext is unavailable (e.g. Node tests).
     */
    _ensureGain() {
      if (this.kind !== "audio") return false;
      if (this._gainNode) return true;
      const AC = root.AudioContext || root.webkitAudioContext;
      if (!AC || typeof root.MediaStream === "undefined") return false;
      try {
        const ctx = new AC();
        const src = ctx.createMediaStreamSource(new root.MediaStream([this.track]));
        const gain = ctx.createGain();
        gain.gain.value = this._volume / 100;
        src.connect(gain);
        gain.connect(ctx.destination);
        this._audioCtx = ctx;
        this._audioSrc = src;
        this._gainNode = gain;
        return true;
      } catch (_) { return false; }
    }
    getMediaStreamTrack() { return this.track; }
    async play(element) {
      let el = element;
      if (typeof element === "string" && typeof document !== "undefined") {
        el = document.getElementById(element);
      }
      if (!el && typeof document !== "undefined") {
        el = document.createElement(this.track.kind === "video" ? "video" : "audio");
      }
      if (el) {
        this._el = el;
        if (this.kind === "audio" && this._ensureGain()) {
          // Audio is routed through Web Audio (so gain applies); mute the
          // element to avoid double playback.
          el.muted = true;
        }
        el.srcObject = this._stream || (typeof root.MediaStream !== "undefined" ? new root.MediaStream([this.track]) : null);
        el.autoplay = true;
        try { if (typeof el.play === "function") await el.play(); } catch (_) {}
      }
      return el;
    }
    stop() { try { this.track.stop(); } catch (_) {} }
    close() {
      this.stop();
      try { if (this._audioSrc && this._audioSrc.disconnect) this._audioSrc.disconnect(); } catch (_) {}
      try { if (this._gainNode && this._gainNode.disconnect) this._gainNode.disconnect(); } catch (_) {}
      try { if (this._audioCtx && this._audioCtx.close) this._audioCtx.close(); } catch (_) {}
      this._audioCtx = null; this._gainNode = null; this._audioSrc = null;
    }
    setEnabled(enabled) { this.track.enabled = !!enabled; this.enabled = !!enabled; }
    setVolume(volume) {
      this._volume = Math.max(0, Math.min(100, Number(volume) || 0));
      if (this.kind === "audio") {
        this._ensureGain();
        if (this._gainNode) {
          try { this._gainNode.gain.value = this._volume / 100; } catch (_) {}
          if (this._el) { try { this._el.muted = true; } catch (_) {} }
        } else if (this._el) {
          try { this._el.volume = this._volume / 100; } catch (_) {}
        }
      }
      return this._volume;
    }
    async setDevice(deviceId) {
      if (this.track.applyConstraints) {
        const key = this.track.kind === "audio" ? "deviceId" : "deviceId";
        await this.track.applyConstraints({ [key]: { exact: deviceId } });
        return true;
      }
      return false;
    }
  }

  async function makeLocalTrack(kind, config) {
    const md = root.navigator && root.navigator.mediaDevices;
    if (!md) throw new Error("mediaDevices unavailable");
    const constraints = kind === "audio"
      ? { audio: config || true, video: false }
      : { audio: false, video: config || true };
    const stream = await md.getUserMedia(constraints);
    const track = kind === "audio" ? stream.getAudioTracks()[0] : stream.getVideoTracks()[0];
    if (!track) throw new Error("no " + kind + " track");
    return new AgoraTrack(track, stream, kind);
  }

  class AgoraClient extends Emitter {
    constructor(config) {
      super();
      this.config = Object.assign({ mode: "rtc", codec: "h264" }, config || {});
      this.uid = null;
      this.channel = null;
      this._srv = null;
      this._ws = null;
      this._pollTimer = null;
      this._known = new Map();
      this._remote = new Map();
      this._warm = new Map();
      this._local = [];
      this._publisher = null;
      this._state = "DISCONNECTED";
    }

    _setState(state) {
      this._state = state;
      this.emit("connection-state-change", state);
    }

    /** Normalize to a fine-grained code and emit Agora-style `exception`. */
    _emitException(e, context, extra) {
      const code = (e && e.code) || C.ERROR_CODES.WEBRTC;
      const info = Object.assign(
        { code, msg: String((e && e.message) || e), context, message: String((e && e.message) || e) },
        extra || {},
      );
      this.emit("exception", info);
      return e;
    }

    async join(appid, channel, token, uid) {
      this._srv = C.parseServer(appid);
      this.channel = String(channel);
      this.uid = uid || String(Math.floor(Math.random() * 1000000));
      this._setState("CONNECTING");
      const wsUrl = `${this._srv.wsBase}/room/${encodeURIComponent(this.channel)}/${encodeURIComponent(this.uid)}` +
        (token ? `?password=${encodeURIComponent(token)}` : "");
      await new Promise((resolve, reject) => {
        const ws = new root.WebSocket(wsUrl);
        this._ws = ws;
        let joined = false;
        const timer = setTimeout(() => { if (!joined) { try { ws.close(); } catch (_) {} reject(this._emitException(C.adapterError(C.ERROR_CODES.TIMEOUT, "room join timeout"), "join")); } }, 8000);
        ws.onerror = () => { if (!joined) { clearTimeout(timer); reject(this._emitException(C.adapterError(C.ERROR_CODES.ROOM, "room websocket error"), "join")); } };
        ws.onclose = () => { if (joined) this._setState("DISCONNECTED"); };
        ws.onmessage = (ev) => {
          const text = typeof ev.data === "string" ? ev.data : String(ev.data || "");
          let msg = null;
          try { msg = JSON.parse(text); } catch (_) {}
          if (!msg) return;
          if (msg.event === "joined") {
            joined = true;
            clearTimeout(timer);
            resolve();
          } else if (msg.event === "userjoin") {
            const id = msg.userId || (msg.data && msg.data.userId);
            if (id && id !== this.uid) this.emit("user-joined", { uid: id });
          } else if (msg.event === "userleave") {
            const id = msg.userId || (msg.data && msg.data.userId);
            if (id) this.emit("user-left", { uid: id });
          }
        };
      });
      this._setState("CONNECTED");
      this._startPolling();
      return this.uid;
    }

    _startPolling() {
      this._stopPolling();
      let known = new Set();
      const tick = async () => {
        if (!this.channel || this._state === "DISCONNECTED") return;
        try {
          const list = await C.listStreams(this._srv);
          const next = new Map();
          for (const s of list) {
            const app = s.app || "live";
            const name = s.name || s.stream || s.key;
            if (!name || app !== "live") continue;
            next.set(name, { uid: name, streamID: name, audio: !!s.audio_codec, video: s.video_codec !== undefined });
          }
          for (const [id, s] of next) {
            if (!known.has(id)) {
              this.emit("user-joined", { uid: id });
              if (s.video) this.emit("user-published", { uid: id }, "video");
              if (s.audio) this.emit("user-published", { uid: id }, "audio");
            }
          }
          for (const id of known) {
            if (!next.has(id)) {
              this.emit("user-unpublished", { uid: id }, "video");
              this.emit("user-left", { uid: id });
            }
          }
          known = new Set(next.keys());
        } catch (_) {}
      };
      tick();
      this._pollTimer = setInterval(tick, 1500);
    }

    _stopPolling() {
      if (this._pollTimer) { clearInterval(this._pollTimer); this._pollTimer = null; }
    }

    async publish(tracks) {
      tracks = (tracks || []).filter(Boolean);
      this._local = tracks;
      const mediaTracks = tracks.map((t) => (t.getMediaStreamTrack ? t.getMediaStreamTrack() : t));
      const streamID = (this.config && this.config.streamName) || `${this.channel}-${this.uid}`;
      try {
        this._publisher = await C.whipPublish(this._srv, streamID, mediaTracks, { app: "live", iceServers: this.config.iceServers || [] });
      } catch (e) { throw this._emitException(e, "publish", { streamID }); }
      return this._publisher;
    }

    async unpublish(_tracks) {
      if (this._publisher) { await this._publisher.close(); this._publisher = null; }
    }

    async subscribe(user, mediaType) {
      const userID = user && (user.uid || user.userID || user.id) || String(user);
      let session = this._remote.get(userID);
      if (!session) {
        try {
          session = await C.whepPlay(this._srv, userID, { app: "live", iceServers: this.config.iceServers || [] });
        } catch (e) { throw this._emitException(e, "subscribe", { streamID: userID }); }
        this._remote.set(userID, session);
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
      }
      const tracks = session.media.getTracks();
      let track;
      if (mediaType === "video") track = tracks.find((t) => t.kind === "video") || tracks[0];
      else if (mediaType === "audio") track = tracks.find((t) => t.kind === "audio") || tracks[0];
      else track = tracks[0];
      if (!track) throw this._emitException(C.adapterError(C.ERROR_CODES.NOT_FOUND, "no remote " + (mediaType || "media") + " track"), "subscribe", { streamID: userID });
      if (user && typeof user === "object") user._remoteStream = session.media;
      return new AgoraTrack(track, session.media, track.kind);
    }

    async unsubscribe(user, _mediaType) {
      const userID = user && (user.uid || user.userID || user.id) || String(user);
      const s = this._remote.get(userID);
      if (s) { s.close(); this._remote.delete(userID); }
    }

    async leave() {
      this._stopPolling();
      for (const s of this._warm.values()) { try { s.close(); } catch (_) {} }
      this._warm.clear();
      if (this._publisher) { await this._publisher.close().catch(() => {}); this._publisher = null; }
      for (const s of this._remote.values()) s.close();
      this._remote.clear();
      if (this._ws) { try { this._ws.close(); } catch (_) {} this._ws = null; }
      this.channel = null;
      this._setState("DISCONNECTED");
    }

    /**
     * Optional sequential warm-up: hold a hidden WHEP session so the browser's
     * first-connection ICE cold start (~15 s in headless Chromium) happens before
     * user playback. Subsequent subscribe() calls complete in ms.
     */
    async prewarm(streamID, options) {
      const id = String(streamID);
      if (this._warm.has(id)) return this._warm.get(id);
      let session;
      try {
        session = await C.prewarm(this._srv, id,
          Object.assign({ app: "live", iceServers: this.config.iceServers || [] }, options || {}));
      } catch (e) { throw this._emitException(e, "prewarm", { streamID: id }); }
      this._warm.set(id, session);
      return session;
    }
  }

  const AgoraRTC = {
    version: "1.15.0-monibuca",
    createClient(config) { return new AgoraClient(config); },
    async createMicrophoneAudioTrack(config) { return makeLocalTrack("audio", config); },
    async createCameraVideoTrack(config) { return makeLocalTrack("video", config); },
    async createScreenVideoTrack(config) {
      const md = root.navigator && root.navigator.mediaDevices;
      if (!md || typeof md.getDisplayMedia !== "function") throw new Error("getDisplayMedia unavailable");
      const stream = await md.getDisplayMedia(Object.assign({ video: true, audio: false }, config || {}));
      return new AgoraTrack(stream.getVideoTracks()[0], stream, "video");
    },
    async createMicrophoneAndCameraTracks(audioConfig, videoConfig) {
      const audio = await makeLocalTrack("audio", audioConfig);
      const video = await makeLocalTrack("video", videoConfig);
      return [audio, video];
    },
    async getCameras() {
      const list = await C.enumerateDevices();
      return list.filter((d) => d.kind === "videoinput").map((d) => ({ deviceId: d.deviceId, label: d.label }));
    },
    async getMicrophones() {
      const list = await C.enumerateDevices();
      return list.filter((d) => d.kind === "audioinput").map((d) => ({ deviceId: d.deviceId, label: d.label }));
    },
    async getPlaybackDevices() {
      const list = await C.enumerateDevices();
      return list.filter((d) => d.kind === "audiooutput").map((d) => ({ deviceId: d.deviceId, label: d.label }));
    },
    checkSystemRequirements() { return true; },
  };

  root.AgoraRTC = AgoraRTC;
  if (typeof module !== "undefined" && module.exports) module.exports = { AgoraRTC, AgoraClient, AgoraTrack };
})(typeof window !== "undefined" ? window : globalThis);
