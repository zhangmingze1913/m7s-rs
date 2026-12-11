#!/usr/bin/env bash
set -u
cd /mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs
BIN=/home/administrator/m7s-target/release/m7s-rs
PUSH=/home/administrator/m7s-target/release/examples/rtmp_push_load
PULL=/mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs/tools/wsl_flv_pull.py
pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
pkill -f rtmp_push_load 2>/dev/null || true
pkill -f wsl_flv_pull 2>/dev/null || true
sleep 1
env M7S_HTTP_BIND=127.0.0.1:18080 M7S_RTMP_BIND=127.0.0.1:11935 M7S_RECORD_ENABLED=0 "$BIN" >/tmp/timeline_server.log 2>&1 &
PID=$!
sleep 3
"$PUSH" 'rtmp://127.0.0.1:11935/live/chain%d' 100 60 4000 40 >/tmp/timeline_push.txt 2>&1 &
PP=$!
sleep 2
python3 "$PULL" http://127.0.0.1:18080/flv/live/chain%d.flv 100 40 >/tmp/timeline_pull.txt 2>&1 &
sleep 1
prev_cpu=$(awk '{print $14+$15}' "/proc/$PID/stat")
for i in $(seq 1 12); do
  sleep 5
  rss=$(awk '/VmRSS/{print $2}' "/proc/$PID/status" 2>/dev/null || echo 0)
  cpu=$(awk '{print $14+$15}' "/proc/$PID/stat" 2>/dev/null || echo "$prev_cpu")
  echo "t=$((i*5))s rss_kb=$rss cpu_ticks_5s=$((cpu-prev_cpu))"
  prev_cpu=$cpu
done
kill "$PP" 2>/dev/null; wait "$PP" 2>/dev/null
kill "$PID" 2>/dev/null; wait "$PID" 2>/dev/null
