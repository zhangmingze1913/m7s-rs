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
env M7S_HTTP_BIND=127.0.0.1:18080 M7S_RTMP_BIND=127.0.0.1:11935 M7S_RECORD_ENABLED=0 "$BIN" >/tmp/thread_server.log 2>&1 &
PID=$!
sleep 3
"$PUSH" 'rtmp://127.0.0.1:11935/live/chain%d' 100 18 4000 40 >/tmp/thread_push.txt 2>&1 &
PP=$!
sleep 3
python3 "$PULL" http://127.0.0.1:18080/flv/live/chain0.flv 100 10 >/tmp/thread_pull.txt 2>&1 &
sleep 4
echo "=== top threads during load ==="
ps -L -p "$PID" -o tid,comm,pcpu,time --sort=-pcpu | head -16
echo "=== system ==="
cat /proc/loadavg
wait "$PP" 2>/dev/null
kill "$PID" 2>/dev/null; wait "$PID" 2>/dev/null
