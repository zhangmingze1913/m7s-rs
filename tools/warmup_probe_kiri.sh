#!/usr/bin/env bash
# Experiment: is the WHEP ~15 s cold start server-side or browser-side?
# Run adapter E2E in fresh Chromium A (warms server), then a second fresh
# Chromium B against the same running server; compare raw WHEP latency.
set -u
cd /mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs
BIN=/root/m7s-target/release/m7s-rs
pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
pkill -f 'ffmpeg.*testsrc' 2>/dev/null || true
pkill -f 'chromium.*remote-debugging-port=9222' 2>/dev/null || true
sleep 1
WSL_IP=$(ip -4 addr show dev eth0 2>/dev/null | awk '/inet /{print $2}' | cut -d/ -f1 | head -1)
env M7S_HTTP_BIND=127.0.0.1:18080 M7S_RTMP_BIND=127.0.0.1:11935 M7S_RECORD_ENABLED=0 \
  M7S_RTSP_ENABLED=0 M7S_SRT_ENABLED=0 M7S_GB28181_ENABLED=0 M7S_ONVIF_ENABLED=0 \
  M7S_WEBRTC_PUBLIC_IP="$WSL_IP" "$BIN" >/root/warmup_server.log 2>&1 &
PID=$!
for i in $(seq 1 20); do sleep 1; curl -sS --max-time 1 http://127.0.0.1:18080/api/summary >/dev/null 2>&1 && break; done
ffmpeg -hide_banner -loglevel warning -re -f lavfi -i testsrc=size=320x240:rate=25 \
  -f lavfi -i sine=frequency=440:sample_rate=48000 \
  -c:v libx264 -preset ultrafast -tune zerolatency -pix_fmt yuv420p -g 25 -b:v 400k \
  -c:a aac -b:a 64k -ac 2 -f flv rtmp://127.0.0.1:11935/live/e2e >/root/warmup_push.log 2>&1 &
FPID=$!
for i in $(seq 1 25); do sleep 1; curl -sS --max-time 1 http://127.0.0.1:18080/api/streams 2>/dev/null | grep -q '"name":"e2e"' && break; done
run_browser() {
  local tag="$1"
  rm -rf "/tmp/warmup-$tag"
  chromium --headless=new --no-sandbox --disable-gpu \
    --disable-features=WebRtcHideLocalIpsWithMdns \
    --use-fake-device-for-media-stream --use-fake-ui-for-media-stream \
    --autoplay-policy=no-user-gesture-required --disable-web-security \
    --remote-debugging-port=9222 --user-data-dir="/tmp/warmup-$tag" \
    "http://127.0.0.1:18080/adapters/e2e.html" >"/root/warmup_chrome_$tag.log" 2>&1 &
  local CH=$!
  sleep 3
  node tools/cdp_adapter_e2e.mjs > "/root/warmup_result_$tag.txt" 2>/dev/null || true
  kill "$CH" 2>/dev/null || true
  pkill -f 'chromium.*remote-debugging-port=9222' 2>/dev/null || true
  sleep 2
  echo "=== browser $tag ==="
  grep -oE 'RAW_WHEP .*' "/root/warmup_result_$tag.txt" || tail -c 400 "/root/warmup_result_$tag.txt"
}
run_browser A
run_browser B
run_browser C
kill "$FPID" "$PID" 2>/dev/null || true
sleep 1
pkill -f 'ffmpeg.*testsrc' 2>/dev/null || true
pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
pkill -f 'chromium.*remote-debugging-port=9222' 2>/dev/null || true
