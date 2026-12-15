#!/usr/bin/env bash
set -u
cd /mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs
BIN=/root/m7s-target/release/m7s-rs
pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
pkill -f 'ffmpeg.*testsrc' 2>/dev/null || true
sleep 1
env M7S_HTTP_BIND=127.0.0.1:18080 M7S_RTMP_BIND=127.0.0.1:11935 M7S_RECORD_ENABLED=0 \
  M7S_GB28181_ENABLED=0 M7S_ONVIF_ENABLED=0 "$BIN" >/root/stress_api_server.log 2>&1 &
PID=$!
for i in $(seq 1 15); do sleep 1; curl -sS --max-time 1 http://127.0.0.1:18080/api/summary >/dev/null 2>&1 && break; done
echo "=== push 3 ==="
curl -sS --max-time 5 "http://127.0.0.1:18080/stress/api/push/rtmp/3?prefix=live/st_"; echo
sleep 2
echo "=== count ==="
curl -sS --max-time 3 http://127.0.0.1:18080/stress/api/count; echo
echo "=== push streams ==="
curl -sS --max-time 3 http://127.0.0.1:18080/api/streams | grep -o '"key":"[^"]*"'; echo
echo "=== pull 10 ==="
curl -sS --max-time 5 "http://127.0.0.1:18080/stress/api/pull/flv/10?stream=live/st_0"; echo
sleep 3
echo "=== status ==="
curl -sS --max-time 3 http://127.0.0.1:18080/stress/api/status; echo
echo "=== stop pull ==="
curl -sS --max-time 3 http://127.0.0.1:18080/stress/api/stop/pull; echo
echo "=== stop push ==="
curl -sS --max-time 3 http://127.0.0.1:18080/stress/api/stop/push; echo
sleep 1
echo "=== after stop ==="
curl -sS --max-time 3 http://127.0.0.1:18080/stress/api/count; echo
curl -sS --max-time 3 http://127.0.0.1:18080/api/summary; echo
echo "=== 501 check ==="
curl -sS --max-time 3 -o /dev/null -w 'tcpdump_status=%{http_code}\n' http://127.0.0.1:18080/debug/api/tcpdump
kill "$PID" 2>/dev/null || true
