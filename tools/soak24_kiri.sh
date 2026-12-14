#!/usr/bin/env bash
set -u
cd /mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs
BIN=/root/m7s-target/release/m7s-rs
PUSH=/root/m7s-target/release/examples/rtmp_push_load
LOAD=/root/m7s-target/release/examples/flv_pull_load
ulimit -n 300000 2>/dev/null || true
LOG=/root/soak24.log
MINUTES=${SOAK_MINUTES:-1440}
: > "$LOG"

pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
pkill -f rtmp_push_load 2>/dev/null || true
pkill -f flv_pull_load 2>/dev/null || true
sleep 1

env M7S_HTTP_BIND=127.0.0.1:18080 M7S_RTMP_BIND=127.0.0.1:11935 M7S_RECORD_ENABLED=0 \
    M7S_RTSP_ENABLED=0 M7S_SRT_ENABLED=0 M7S_GB28181_ENABLED=0 M7S_ONVIF_ENABLED=0 \
    bash -c 'ulimit -n 300000; exec "$0"' "$BIN" >/root/soak_server.log 2>&1 &
PID=$!
sleep 3
if ! kill -0 "$PID" 2>/dev/null; then
  echo "server failed" >>"$LOG"; tail -20 /root/soak_server.log >>"$LOG"; exit 1
fi

"$PUSH" 'rtmp://127.0.0.1:11935/live/chain%d' 100 90000 200 500 >/root/soak_push.log 2>&1 &
PUSHPID=$!
sleep 6
"$LOAD" 'http://127.0.0.1:18080/flv/live/chain%d.flv' 1000 86400 >/root/soak_load.log 2>&1 &
LOADPID=$!
sleep 3

START=$(date +%s)
echo "SOAK_START $(date -u +%Y-%m-%dT%H:%M:%SZ) pid=$PID push=$PUSHPID load=$LOADPID" >>"$LOG"
for i in $(seq 1 "$MINUTES"); do
  sleep 60
  if ! kill -0 "$PID" 2>/dev/null; then
    echo "SOAK_SERVER_DIED t=${i}m $(date -u +%Y-%m-%dT%H:%M:%SZ)" >>"$LOG"
    break
  fi
  rss=$(awk '/VmRSS/{print $2}' "/proc/$PID/status" 2>/dev/null || echo 0)
  cpu=$(awk '{print $14+$15}' "/proc/$PID/stat" 2>/dev/null || echo 0)
  fds=$(ls /proc/$PID/fd 2>/dev/null | wc -l)
  streams=$(curl -sS --max-time 3 http://127.0.0.1:18080/api/summary 2>/dev/null | grep -o '"streams":[0-9]*' || echo 'streams=?')
  echo "SOAK t=${i}m rss_kb=$rss cpu_ticks=$cpu fds=$fds $streams" >>"$LOG"
done

END=$(date +%s)
echo "SOAK_END $(date -u +%Y-%m-%dT%H:%M:%SZ) elapsed_s=$((END-START))" >>"$LOG"
kill "$LOADPID" "$PUSHPID" "$PID" 2>/dev/null || true
wait "$PID" 2>/dev/null || true
tail -5 /root/soak_load.log >>"$LOG" 2>/dev/null || true
