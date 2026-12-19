#!/usr/bin/env bash
# WHEP timing probe with answer direction override (e.g. DIR=sendrecv) to test
# whether the 15 s delay is caused by the answer's a=sendonly direction.
set -u
cd /mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs
BIN=/root/m7s-target/release/m7s-rs
DIRMODE=${DIR:-sendrecv}
OFFERDIR=${OFFER:-recvonly}
ONLY=${ONLY:-}
SEND=${SEND:-0}
DUMMY=${DUMMY:-0}
pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
pkill -f 'ffmpeg.*testsrc' 2>/dev/null || true
pkill -f 'chromium.*remote-debugging-port=9222' 2>/dev/null || true
pkill -f 'serve_tools.mjs' 2>/dev/null || true
sleep 1
env M7S_HTTP_BIND=127.0.0.1:18080 M7S_RTMP_BIND=127.0.0.1:11935 M7S_RECORD_ENABLED=0 \
  M7S_RTSP_ENABLED=0 M7S_SRT_ENABLED=0 M7S_GB28181_ENABLED=0 M7S_ONVIF_ENABLED=0 \
  "$BIN" >/root/whepdir_server.log 2>&1 &
PID=$!
for i in $(seq 1 20); do sleep 1; curl -sS --max-time 1 http://127.0.0.1:18080/api/summary >/dev/null 2>&1 && break; done
ffmpeg -hide_banner -loglevel warning -re -f lavfi -i testsrc=size=320x240:rate=25 \
  -f lavfi -i sine=frequency=440:sample_rate=48000 \
  -c:v libx264 -preset ultrafast -tune zerolatency -pix_fmt yuv420p -g 25 -b:v 400k \
  -c:a aac -b:a 64k -ac 2 -f flv rtmp://127.0.0.1:11935/live/e2e >/root/whepdir_push.log 2>&1 &
FPID=$!
for i in $(seq 1 25); do sleep 1; curl -sS --max-time 1 http://127.0.0.1:18080/api/streams 2>/dev/null | grep -q '"name":"e2e"' && break; done
node tools/serve_tools.mjs "$PWD/tools" 18081 >/root/whepdir_httpd.log 2>&1 &
HTTPD=$!
sleep 1
rm -rf /tmp/whepdir-profile
URL="http://127.0.0.1:18081/whep_v6_probe.html?whep=http%3A%2F%2F127.0.0.1%3A18080%2Fwebrtc%2Fwhep%3Fapp%3Dlive%26stream%3De2e&dir=${DIRMODE}&offer=${OFFERDIR}&only=${ONLY}&send=${SEND}&dummy=${DUMMY}"
chromium --headless=new --no-sandbox --disable-gpu \
  --disable-features=WebRtcHideLocalIpsWithMdns \
  --use-fake-device-for-media-stream --use-fake-ui-for-media-stream \
  --autoplay-policy=no-user-gesture-required --disable-web-security \
  --remote-debugging-port=9222 --user-data-dir=/tmp/whepdir-profile \
  "$URL" >/root/whepdir_chrome.log 2>&1 &
CH=$!
sleep 3
timeout 45 node tools/cdp_e2e.mjs > /root/whepdir_result.txt 2>/dev/null || true
echo "DIR=${DIRMODE}"
grep -oE 'E2E_RESULT .*' /root/whepdir_result.txt | head -c 500
echo
kill "$CH" "$HTTPD" "$FPID" "$PID" 2>/dev/null || true
sleep 1
pkill -f 'ffmpeg.*testsrc' 2>/dev/null || true
pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
pkill -f 'chromium.*remote-debugging-port=9222' 2>/dev/null || true
pkill -f 'serve_tools.mjs' 2>/dev/null || true
