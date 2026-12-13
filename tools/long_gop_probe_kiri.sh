#!/usr/bin/env bash
set -u
cd /mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs
BIN=/root/m7s-target/release/m7s-rs
PUSH=/root/m7s-target/release/examples/rtmp_push_load
GOP=${GOP:-12000}
pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
pkill -f rtmp_push_load 2>/dev/null || true
sleep 1
env M7S_HTTP_BIND=127.0.0.1:18080 M7S_RTMP_BIND=127.0.0.1:11935 M7S_RECORD_ENABLED=0 \
  M7S_RTSP_ENABLED=0 M7S_SRT_ENABLED=0 M7S_GB28181_ENABLED=0 M7S_ONVIF_ENABLED=0 \
  "$BIN" >/root/lg_server.log 2>&1 &
PID=$!
for i in $(seq 1 15); do sleep 1; curl -sS --max-time 1 http://127.0.0.1:18080/api/summary >/dev/null 2>&1 && break; done
"$PUSH" 'rtmp://127.0.0.1:11935/live/lg' 1 "${PUSH_SECS:-20}" 4000 40 "$GOP" >/root/lg_push.log 2>&1 &
PP=$!
sleep "${DELAY:-3}"
curl -s http://127.0.0.1:18080/api/stream/info/live/lg | head -c 300; echo
node tools/flv_probe.mjs http://127.0.0.1:18080/flv/live/lg.flv "${SECS:-8}"
wait "$PP" 2>/dev/null || true
kill "$PID" 2>/dev/null || true
