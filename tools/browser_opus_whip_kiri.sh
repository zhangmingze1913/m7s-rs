#!/usr/bin/env bash
# Browser WHIP publisher (fake camera+mic, real Opus audio) -> check automatic Opus->AAC.
set -u
cd /mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs
BIN=/root/m7s-target/release/m7s-rs
pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
pkill -f 'ffmpeg.*testsrc' 2>/dev/null || true
pkill -f 'chromium.*remote-debugging-port=9222' 2>/dev/null || true
pkill -f 'serve_tools.mjs' 2>/dev/null || true
sleep 1
env M7S_HTTP_BIND=127.0.0.1:18080 M7S_RTMP_BIND=127.0.0.1:11935 M7S_RECORD_ENABLED=0 \
  M7S_RTSP_ENABLED=0 M7S_SRT_ENABLED=0 M7S_GB28181_ENABLED=0 M7S_ONVIF_ENABLED=0 \
  "$BIN" >/root/bopus_server.log 2>&1 &
PID=$!
for i in $(seq 1 20); do sleep 1; curl -sS --max-time 1 http://127.0.0.1:18080/api/summary >/dev/null 2>&1 && break; done
node tools/serve_tools.mjs "$PWD/tools" 18081 >/root/bopus_httpd.log 2>&1 &
HTTPD=$!
sleep 1
rm -rf /tmp/bopus-profile
chromium --headless=new --no-sandbox --disable-gpu \
  --disable-features=WebRtcHideLocalIpsWithMdns \
  --use-fake-device-for-media-stream --use-fake-ui-for-media-stream \
  --autoplay-policy=no-user-gesture-required --disable-web-security \
  --remote-debugging-port=9222 --user-data-dir=/tmp/bopus-profile \
 "http://127.0.0.1:18081/browser_opus_whip.html?audio=${AUDIO:-opus}&h264=${H264:-1}" >/root/bopus_chrome.log 2>&1 &
CH=$!
sleep 10
if [ "${DEBUG:-0}" = "1" ]; then echo "=== page ==="; node tools/cdp_text.mjs 200 | head -c 2000; echo; fi
echo "=== streams (while publishing) ==="
curl -sS --max-time 3 'http://127.0.0.1:18080/api/streams' >/root/bopus_streams.json
node -e "const j=JSON.parse(require('fs').readFileSync('/root/bopus_streams.json','utf8'));const s=j.data.streams.find(x=>x.key==='live/browser-opus');console.log('browser-opus:',JSON.stringify(s&&{video:s.video_codec,audio:s.audio_codec,bytes:s.bytes,idr:s.idr_count,subs:s.subscribers}));" 2>&1
curl -sS --max-time 6 -o /root/bopus.flv 'http://127.0.0.1:18080/flv/live/browser-opus.flv' 2>/dev/null || true
echo "=== FLV decode ==="
ffmpeg -hide_banner -i /root/bopus.flv -t 2 -f null - 2>&1 | grep -E 'Stream #|Audio:|Video:' | head -4
echo "=== server log (Opus->AAC) ==="
grep -aE 'WHIP Opus|WHIP audio|WARNING|ERROR' /root/bopus_server.log | tail -8
echo "=== browser state ==="
grep -aoE 'E2E|step|state' /root/bopus_chrome.log | head -2 || true
kill "$CH" "$HTTPD" "$PID" 2>/dev/null || true
sleep 1
pkill -f 'chromium.*remote-debugging-port=9222' 2>/dev/null || true
pkill -f 'serve_tools.mjs' 2>/dev/null || true
pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
