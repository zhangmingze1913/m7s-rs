#!/usr/bin/env bash
set -u
cd /mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs
BIN=/root/m7s-target/release/m7s-rs
PUSH=/root/m7s-target/release/examples/rtmp_push_load
pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
pkill -f rtmp_push_load 2>/dev/null || true
sleep 1
env M7S_HTTP_BIND=127.0.0.1:18080 M7S_RTMP_BIND=127.0.0.1:11935 M7S_RECORD_ENABLED=0 \
  M7S_RTSP_ENABLED=0 M7S_SRT_ENABLED=0 M7S_GB28181_ENABLED=0 M7S_ONVIF_ENABLED=0 \
  "$BIN" >/root/tp_server.log 2>&1 &
PID=$!
for i in $(seq 1 15); do sleep 1; curl -sS --max-time 1 http://127.0.0.1:18080/api/summary >/dev/null 2>&1 && break; done
"$PUSH" 'rtmp://127.0.0.1:11935/live/chain%d' 100 24 4000 40 >/root/tp_push.log 2>&1 &
PP=$!
sleep 8
echo "=== threads at t=8s (threads=$(grep Threads /proc/$PID/status | awk '{print $2}')) ==="
for d in /proc/$PID/task/*; do
  awk '{print $14+$15, $2}' "$d/stat" 2>/dev/null
done | sort -nr | head -15
sleep 6
echo "=== threads at t=14s ==="
for d in /proc/$PID/task/*; do
  awk '{print $14+$15, $2}' "$d/stat" 2>/dev/null
done | sort -nr | head -15
wait "$PP"
TA=$(awk '{print $14+$15}' /proc/$PID/stat)
echo "total_cpu_ticks=$TA"
kill "$PID" 2>/dev/null || true
