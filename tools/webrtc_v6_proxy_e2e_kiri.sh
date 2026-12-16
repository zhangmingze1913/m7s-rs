#!/usr/bin/env bash
set -u
ROOT=/mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs
BIN=/root/m7s-target/release/m7s-rs
cd "$ROOT"
cp config/server.toml /tmp/webrtc_v6_config.toml
pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
pkill -f 'ffmpeg.*testsrc' 2>/dev/null || true
pkill -f 'chromium.*remote-debugging-port=9222' 2>/dev/null || true
pkill -f 'serve_tools.mjs' 2>/dev/null || true
sleep 1
rm -rf /tmp/whep-v6-chrome /tmp/webrtc_v6_*.log
env M7S_HTTP_BIND=127.0.0.1:18080 M7S_RTMP_BIND=127.0.0.1:11935 M7S_RECORD_ENABLED=0 \
  M7S_GB28181_ENABLED=0 M7S_ONVIF_ENABLED=0 "$BIN" --config /tmp/webrtc_v6_config.toml >/tmp/webrtc_v6_server.log 2>&1 &
PID=$!
for i in $(seq 1 15); do sleep 1; curl -sS --max-time 1 http://127.0.0.1:18080/api/summary >/dev/null 2>&1 && break; done
# 1) RTMP source for WHEP pull
ffmpeg -hide_banner -loglevel warning -re -f lavfi -i testsrc=size=320x240:rate=15 \
  -f lavfi -i sine=frequency=440:sample_rate=48000 \
  -c:v libx264 -preset ultrafast -tune zerolatency -pix_fmt yuv420p -g 15 -b:v 300k \
  -c:a aac -b:a 64k -ac 2 \
  -f flv rtmp://127.0.0.1:11935/live/src0 >/tmp/webrtc_v6_rtmp.log 2>&1 &
FPID=$!
# 2) WHIP push through the v6-style HTTP 8180 route (must proxy to WHIP 8082)
ffmpeg -hide_banner -loglevel warning -re -f lavfi -i testsrc=size=320x240:rate=15 \
  -c:v libx264 -preset ultrafast -tune zerolatency -pix_fmt yuv420p -g 15 -b:v 300k \
  -f whip 'http://127.0.0.1:18080/webrtc/whip?app=live&stream=v6whip' >/tmp/webrtc_v6_whip.log 2>&1 &
WPID=$!
WHIP_STREAM=""
for i in $(seq 1 20); do
  sleep 1
  BODY=$(curl -sS --max-time 2 http://127.0.0.1:18080/v6/api/streams/live/v6whip 2>/dev/null || true)
  if echo "$BODY" | grep -q '"path":"live/v6whip"'; then WHIP_STREAM="$BODY"; break; fi
done
echo "=== WHIP via 8180 ==="
if [ -n "$WHIP_STREAM" ]; then echo "whip_v6_stream=OK $WHIP_STREAM" | head -c 400; echo; else echo "whip_v6_stream=FAIL"; cat /tmp/webrtc_v6_whip.log | tail -5; fi
echo "=== WHEP via 8180 (Chromium) ==="
node tools/serve_tools.mjs "$PWD/tools" 18081 >/tmp/webrtc_v6_httpd.log 2>&1 &
HTTPD=$!
sleep 1
chromium --headless=new --no-sandbox --disable-gpu \
  --use-fake-device-for-media-stream --use-fake-ui-for-media-stream \
  --autoplay-policy=no-user-gesture-required --disable-web-security \
  --disable-features=WebRtcHideLocalIpsWithMdns \
  --remote-debugging-port=9222 --user-data-dir=/tmp/whep-v6-chrome \
  "http://127.0.0.1:18081/whep_v6_probe.html" >/tmp/webrtc_v6_chrome.log 2>&1 &
CHROME=$!
sleep 3
timeout 80 node tools/cdp_e2e.mjs > /tmp/webrtc_v6_whep_result.txt 2>/tmp/webrtc_v6_cdp.log || true
cat /tmp/webrtc_v6_whep_result.txt
kill "$CHROME" "$HTTPD" "$FPID" "$WPID" "$PID" 2>/dev/null || true
sleep 1
pkill -f 'chromium.*remote-debugging-port=9222' 2>/dev/null || true
pkill -f 'serve_tools.mjs' 2>/dev/null || true
pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
pkill -f 'ffmpeg.*testsrc' 2>/dev/null || true
rm -rf /tmp/whep-v6-chrome
