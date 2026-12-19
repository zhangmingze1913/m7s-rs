/* Shared helpers for the Monibuca-compatible Agora/Zego Web SDK adapters.
 * UMD: attaches to globalThis.M7SAdapters and CommonJS exports for Node tests.
 */
(function (root) {
  "use strict";

  function parseServer(server) {
    const raw = String(server || "ws://127.0.0.1:8180").trim();
    let u;
    try { u = new URL(raw); } catch (_) { u = new URL("ws://" + raw); }
    const host = u.hostname || "127.0.0.1";
    const port = u.port || (u.protocol === "https:" || u.protocol === "wss:" ? "443" : "8180");
    const secure = u.protocol === "https:" || u.protocol === "wss:";
    const httpProto = secure ? "https:" : "http:";
    const wsProto = secure ? "wss:" : "ws:";
    return {
      host,
      port,
      wsBase: `${wsProto}//${host}:${port}`,
      httpBase: `${httpProto}//${host}:${port}`,
      app: (u.searchParams && u.searchParams.get("app")) || "live",
    };
  }

  function waitIce(pc, timeoutMs) {
    timeoutMs = timeoutMs || 3000;
    if (!pc || !pc.iceGatheringState || pc.iceGatheringState === "complete") return Promise.resolve();
    return new Promise((resolve) => {
      let done = false;
      const finish = () => {
        if (done) return;
        done = true;
        try { pc.removeEventListener("icegatheringstatechange", onChange); } catch (_) {}
        clearTimeout(timer);
        resolve();
      };
      const onChange = () => { if (pc.iceGatheringState === "complete") finish(); };
      try { pc.addEventListener("icegatheringstatechange", onChange); } catch (_) {}
      const timer = setTimeout(finish, timeoutMs);
    });
  }

  async function waitConnected(pc, timeoutMs) {
    timeoutMs = timeoutMs || 8000;
    if (!pc || !pc.connectionState) return;
    if (pc.connectionState === "connected") return;
    await new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        cleanup();
        reject(adapterError(ERROR_CODES.WEBRTC, "webrtc connection timeout"));
      }, timeoutMs);
      const onChange = () => {
        if (pc.connectionState === "connected") {
          cleanup();
          resolve();
        } else if (pc.connectionState === "failed" || pc.connectionState === "closed") {
          cleanup();
          reject(adapterError(ERROR_CODES.WEBRTC, "webrtc " + pc.connectionState));
        }
      };
      const cleanup = () => {
        clearTimeout(timer);
        try { pc.removeEventListener("connectionstatechange", onChange); } catch (_) {}
      };
      try { pc.addEventListener("connectionstatechange", onChange); } catch (_) {}
      onChange();
    });
  }

  /** Fine-grained adapter error codes (shared by Agora/Zego facades). */
  const ERROR_CODES = {
    OK: 0,
    NETWORK: 1001,
    TIMEOUT: 1002,
    UNAUTHORIZED: 1003,
    FORBIDDEN: 1004,
    NOT_FOUND: 1005,
    CONFLICT: 1006,
    BAD_REQUEST: 1007,
    SERVER: 1008,
    MEDIA: 1009,
    ROOM: 1010,
    WEBRTC: 1011,
    INVALID_ARGUMENT: 1012,
  };

  function classifyHttp(status) {
    if (status === 401) return ERROR_CODES.UNAUTHORIZED;
    if (status === 403) return ERROR_CODES.FORBIDDEN;
    if (status === 404) return ERROR_CODES.NOT_FOUND;
    if (status === 409) return ERROR_CODES.CONFLICT;
    if (status === 400 || status === 422) return ERROR_CODES.BAD_REQUEST;
    if (status >= 500) return ERROR_CODES.SERVER;
    return ERROR_CODES.NETWORK;
  }

  function adapterError(code, message, extra) {
    const e = new Error(message || ("adapter error " + code));
    e.code = code;
    if (extra) Object.assign(e, extra);
    return e;
  }

  async function request(url, init, timeoutMs) {
    timeoutMs = timeoutMs || 10000;
    const fetchFn = root.fetch;
    if (typeof fetchFn !== "function") {
      throw adapterError(ERROR_CODES.NETWORK, "fetch is required for WebRTC signaling");
    }
    const ctrl = typeof AbortController !== "undefined" ? new AbortController() : null;
    const timer = ctrl ? setTimeout(() => ctrl.abort(), timeoutMs) : null;
    try {
      const res = await fetchFn(url, Object.assign({}, init, ctrl ? { signal: ctrl.signal } : {}));
      const text = await res.text();
      if (!res.ok && res.status !== 201 && res.status !== 204) {
        throw adapterError(
          classifyHttp(res.status),
          `HTTP ${res.status}: ${text.slice(0, 200)}`,
          { status: res.status, url: String(url) },
        );
      }
      return { res, text };
    } catch (e) {
      if (e && e.code) throw e;
      if (e && (e.name === "AbortError" || e.name === "TimeoutError")) {
        throw adapterError(ERROR_CODES.TIMEOUT, "signaling timeout", { url: String(url) });
      }
      throw adapterError(ERROR_CODES.NETWORK, String(e && e.message || e), { url: String(url) });
    } finally {
      if (timer) clearTimeout(timer);
    }
  }

  /** WHEP play: returns { pc, stream, location, close() }. */
  async function whepPlay(server, streamID, options) {
    options = options || {};
    const srv = typeof server === "string" ? parseServer(server) : server;
    const app = options.app || srv.app || "live";
    const cfg = Object.assign({ iceServers: options.iceServers || [] }, options.rtcConfig || {});
    const pc = new root.RTCPeerConnection(cfg);
    pc.addTransceiver("video", { direction: "recvonly" });
    pc.addTransceiver("audio", { direction: "recvonly" });
    const media = new root.MediaStream();
    const pending = [];
    pc.ontrack = (ev) => {
      if (ev.track) {
        try { media.addTrack(ev.track); } catch (_) {}
        pending.forEach((fn) => fn(ev.track));
      }
    };
    const offer = await pc.createOffer();
    await pc.setLocalDescription(offer);
    await waitIce(pc, options.iceTimeoutMs || 3000);
    const url = `${srv.httpBase}/webrtc/whep?app=${encodeURIComponent(app)}&stream=${encodeURIComponent(streamID)}`;
    // Server-side ICE gather can take ~15 s on multi-interface hosts (IPv6
    // link-local bind retries), so WHEP needs a longer signaling timeout.
    const { res, text } = await request(url, {
      method: "POST",
      headers: { "Content-Type": "application/sdp" },
      body: pc.localDescription.sdp,
    }, options.signalingTimeoutMs || 30000);
    await pc.setRemoteDescription({ type: "answer", sdp: text });
    const location = res.headers && res.headers.get ? res.headers.get("Location") || res.headers.get("location") : null;
    await waitConnected(pc, options.connectTimeoutMs || 15000);
    return {
      pc,
      media,
      app,
      streamID,
      location,
      server: srv,
      close() {
        try { pc.close(); } catch (_) {}
      },
    };
  }

  /** WHIP publish: returns { pc, location, server, close() }. */
  async function whipPublish(server, streamID, tracks, options) {
    options = options || {};
    const srv = typeof server === "string" ? parseServer(server) : server;
    const app = options.app || srv.app || "live";
    const cfg = Object.assign({ iceServers: options.iceServers || [] }, options.rtcConfig || {});
    const pc = new root.RTCPeerConnection(cfg);
    const stream = new root.MediaStream();
    (tracks || []).forEach((t) => {
      const track = t && t.kind ? t : t && t.track;
      if (!track) return;
      try { stream.addTrack(track); } catch (_) {}
      try { pc.addTrack(track, stream); } catch (_) {}
    });
    // Browser WHIP ingest only decodes H.264 video. Chromium would otherwise
    // negotiate VP8 first; restrict the video transceiver to H.264 so the
    // browser's H.264 encoder is used and FLV/HLS/RTMP subscribers get a
    // decodable stream (audio remains Opus -> server-side AAC).
    try {
      if (root.RTCRtpSender && typeof root.RTCRtpSender.getCapabilities === "function" && pc.getTransceivers) {
        const caps = root.RTCRtpSender.getCapabilities("video");
        const h264 = (caps && caps.codecs ? caps.codecs : []).filter((c) => c && /h264/i.test(c.mimeType || ""));
        if (h264.length) {
          for (const tr of pc.getTransceivers()) {
            if (tr && tr.sender && tr.sender.track && tr.sender.track.kind === "video" && typeof tr.setCodecPreferences === "function") {
              try { tr.setCodecPreferences(h264); } catch (_) {}
            }
          }
        }
      }
    } catch (_) {}
    const offer = await pc.createOffer();
    await pc.setLocalDescription(offer);
    await waitIce(pc, options.iceTimeoutMs || 3000);
    const url = `${srv.httpBase}/webrtc/whip?app=${encodeURIComponent(app)}&stream=${encodeURIComponent(streamID)}`;
    const { res, text } = await request(url, {
      method: "POST",
      headers: { "Content-Type": "application/sdp" },
      body: pc.localDescription.sdp,
    }, options.signalingTimeoutMs || 30000);
    await pc.setRemoteDescription({ type: "answer", sdp: text });
    const location = res.headers && res.headers.get ? res.headers.get("Location") || res.headers.get("location") : null;
    await waitConnected(pc, options.connectTimeoutMs || 15000);
    return {
      pc,
      stream,
      location,
      app,
      streamID,
      server: srv,
      async close() {
        try {
          if (location) {
            await request(new URL(location, srv.httpBase).toString(), { method: "DELETE" }, 3000).catch(() => {});
          }
        } catch (_) {}
        try { pc.close(); } catch (_) {}
      },
    };
  }

  /** Fetch current streams from the server (used for roomStreamUpdate parity). */
  async function listStreams(server) {
    const srv = typeof server === "string" ? parseServer(server) : server;
    const { text } = await request(`${srv.httpBase}/api/streams`, { method: "GET" }, 5000);
    let data;
    try { data = JSON.parse(text); } catch (_) { return []; }
    if (Array.isArray(data.streams)) return data.streams;
    if (data.data && Array.isArray(data.data.streams)) return data.data.streams;
    return Array.isArray(data.data) ? data.data : [];
  }

  function mediaStreamFromTracks(tracks) {
    const stream = new root.MediaStream();
    (tracks || []).forEach((t) => {
      const track = t && t.getMediaStreamTrack ? t.getMediaStreamTrack() : t;
      if (track) stream.addTrack(track);
    });
    return stream;
  }

  /**
   * Sequential browser warm-up: establish (and keep) one hidden WHEP session so
   * the browser's per-process first-connection ICE cold start (~15 s in headless
   * Chromium) is paid before user playback. Subsequent WHEPs in the same browser
   * complete in milliseconds. Call after room login / stream discovery, then
   * close the returned session on logout.
   */
  async function prewarm(server, streamID, options) {
    const srv = typeof server === "string" ? parseServer(server) : server;
    return await whepPlay(srv, String(streamID), Object.assign({ connectTimeoutMs: 30000 }, options || {}));
  }

  async function enumerateDevices() {
    const md = root.navigator && root.navigator.mediaDevices;
    if (!md || typeof md.enumerateDevices !== "function") return [];
    return await md.enumerateDevices();
  }

  const exported = {
    parseServer,
    waitIce,
    waitConnected,
    request,
    whepPlay,
    whipPublish,
    prewarm,
    listStreams,
    mediaStreamFromTracks,
    enumerateDevices,
    ERROR_CODES,
    classifyHttp,
    adapterError,
  };
  root.M7SAdapters = Object.assign(root.M7SAdapters || {}, exported);
  if (typeof module !== "undefined" && module.exports) module.exports = exported;
})(typeof window !== "undefined" ? window : globalThis);
