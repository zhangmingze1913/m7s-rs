#!/usr/bin/env bash
# Real-browser E2E for web/adapters (Zego/Agora facades) against embedded server
# assets: same-origin http://127.0.0.1:18080/adapters/e2e.html, real H264 RTMP
# push (ffmpeg) + WHEP playback in headless Chromium.
set -u
cd /mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs
BIN=/root/m7s-target/release/m7s-rs
pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
pkill -f 'rtmp_push_load' 2>/dev/null || true
pkill -f 'flv_pull_load' 2>/dev/null || true
pkill -f 'chromium.*remote-debugging-port=9222' 2>/dev/null || true
pkill -f 'ffmpeg.*testsrc' 2>/dev/null || true
sleep 1
WSL_IP=$(ip -4 addr show dev eth0 2>/dev/null | awk '/inet /{print $2}' | cut -d/ -f1 | head -1)
env M7S_HTTP_BIND=127.0.0.1:18080 M7S_RTMP_BIND=127.0.0.1:11935 M7S_RECORD_ENABLED=0 \
  M7S_RTSP_ENABLED=0 M7S_SRT_ENABLED=0 M7S_GB28181_ENABLED=0 M7S_ONVIF_ENABLED=0 \
  M7S_WEBRTC_PUBLIC_IP="$WSL_IP" \
  RUST_LOG="${M7S_E2E_RUST_LOG:-info}" \
  "$BIN" >/root/adapter_e2e_server.log 2>&1 &
PID=$!
for i in $(seq 1 20); do sleep 1; curl -sS --max-time 1 http://127.0.0.1:18080/api/summary >/dev/null 2>&1 && break; done
ffmpeg -hide_banner -loglevel warning -re -f lavfi -i testsrc=size=320x240:rate=25 \
  -f lavfi -i sine=frequency=440:sample_rate=48000 \
  -c:v libx264 -preset ultrafast -tune zerolatency -pix_fmt yuv420p -g 25 -b:v 400k \
  -c:a aac -b:a 64k -ac 2 -f flv rtmp://127.0.0.1:11935/live/e2e >/root/adapter_e2e_push.log 2>&1 &
FPID=$!
for i in $(seq 1 25); do sleep 1; curl -sS --max-time 1 http://127.0.0.1:18080/api/streams 2>/dev/null | grep -q '"name":"e2e"' && break; done
echo "e2e_push_ready=$(curl -sS --max-time 2 http://127.0.0.1:18080/api/streams 2>/dev/null | grep -c '\"name\":\"e2e\"')"
echo "push_log_head=$(head -3 /root/adapter_e2e_push.log 2>/dev/null | tr '\n' ' ')"
rm -rf /tmp/adapter-e2e-profile
chromium \
  --headless=new --no-sandbox --disable-gpu \
  --disable-features=WebRtcHideLocalIpsWithMdns \
  --use-fake-device-for-media-stream --use-fake-ui-for-media-stream \
  --autoplay-policy=no-user-gesture-required \
  --allow-file-access-from-files --disable-web-security \
  --remote-debugging-port=9222 \
  --user-data-dir=/tmp/adapter-e2e-profile \
  "http://127.0.0.1:18080/adapters/e2e.html" \
  >/root/adapter_e2e_chrome.log 2>&1 &
CHROME=$!
sleep 3
echo "=== adapter browser E2E ==="
node tools/cdp_adapter_e2e.mjs > /root/adapter_e2e_result.txt 2>/root/adapter_e2e_node.log || true
cat /root/adapter_e2e_result.txt
echo "=== server errors ==="
grep -acE 'ERROR|WARN|panic' /root/adapter_e2e_server.log || true
echo "=== chrome errors (tail) ==="
grep -E 'ERROR|FATAL' /root/adapter_e2e_chrome.log | tail -4 || true
kill "$CHROME" "$FPID" "$PID" 2>/dev/null || true
sleep 1
pkill -f 'ffmpeg.*testsrc' 2>/dev/null || true
pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
pkill -f 'chromium.*remote-debugging-port=9222' 2>/dev/null || true
