#!/usr/bin/env bash
set -u
cd /mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs
BIN=/root/m7s-target/release/m7s-rs
PUSH=/root/m7s-target/release/examples/rtmp_push_load
ULIMIT=${ULIMIT:-200000}
ulimit -n "$ULIMIT" 2>/dev/null || true

pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
pkill -f rtmp_push_load 2>/dev/null || true
pkill -f flv_pull_load 2>/dev/null || true
pkill -f 'chromium.*remote-debugging-port=9222' 2>/dev/null || true
sleep 1

env M7S_HTTP_BIND=127.0.0.1:18080 \
    M7S_RTMP_BIND=127.0.0.1:11935 \
    M7S_RECORD_ENABLED=0 \
    M7S_RTSP_ENABLED=0 \
    M7S_SRT_ENABLED=0 \
    M7S_GB28181_ENABLED=0 \
    M7S_ONVIF_ENABLED=0 \
    "$BIN" >/root/e2e_server.log 2>&1 &
PID=$!
sleep 3
if ! kill -0 "$PID" 2>/dev/null; then
  echo "server failed"
  tail -20 /root/e2e_server.log
  exit 1
fi
echo "server pid=$PID"

"$PUSH" 'rtmp://127.0.0.1:11935/live/chain%d' 3 40 800 100 >/root/e2e_push.log 2>&1 &
PUSHPID=$!
sleep 3
echo "summary=$(curl -sS http://127.0.0.1:18080/api/summary | head -c 200)"

node /mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs/tools/serve_tools.mjs /mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs/tools 18081 >/root/e2e_httpd.log 2>&1 &
HTTPD=$!
sleep 1
rm -rf /tmp/e2e-profile
chromium \
  --headless=new --no-sandbox --disable-gpu \
  --use-fake-device-for-media-stream --use-fake-ui-for-media-stream \
  --autoplay-policy=no-user-gesture-required \
  --allow-file-access-from-files --disable-web-security \
  --remote-debugging-port=9222 \
  --user-data-dir=/tmp/e2e-profile \
  "http://127.0.0.1:18081/browser_e2e.html" \
  >/root/e2e_chrome.log 2>&1 &
CHROME=$!
sleep 3

echo "=== e2e result ==="
node /mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs/tools/cdp_e2e.mjs > /root/e2e_result.txt 2>/root/e2e_node.log || true
cat /root/e2e_result.txt
echo "=== chrome errors ==="
grep -E 'ERROR|FATAL' /root/e2e_chrome.log | tail -5

kill "$CHROME" "$HTTPD" 2>/dev/null || true
kill "$PUSHPID" 2>/dev/null || true
kill "$PID" 2>/dev/null || true
wait "$PID" 2>/dev/null || true
