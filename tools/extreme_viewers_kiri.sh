#!/usr/bin/env bash
# 极限观众规模：100 路低码率流（200 B / 500 ms）+ 20K/30K/50K HTTP-FLV 观众。
set -u
cd /mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs
BIN=/root/m7s-target/release/m7s-rs
PUSH=/root/m7s-target/release/examples/rtmp_push_load
LOAD=/root/m7s-target/release/examples/flv_pull_load
ulimit -n 300000 2>/dev/null || true
pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
pkill -f rtmp_push_load 2>/dev/null || true
pkill -f flv_pull_load 2>/dev/null || true
sleep 1
env M7S_HTTP_BIND=127.0.0.1:18080 M7S_RTMP_BIND=127.0.0.1:11935 M7S_RECORD_ENABLED=0 \
  M7S_RTSP_ENABLED=0 M7S_SRT_ENABLED=0 M7S_GB28181_ENABLED=0 M7S_ONVIF_ENABLED=0 M7S_BACKLOG=65535 \
  bash -c 'ulimit -n 300000; exec "$0"' "$BIN" >/root/ext_viewers_server.log 2>&1 &
PID=$!
for i in $(seq 1 15); do sleep 1; curl -sS --max-time 1 http://127.0.0.1:18080/api/summary >/dev/null 2>&1 && break; done
"$PUSH" 'rtmp://127.0.0.1:11935/live/chain%d' 100 300 200 500 >/root/ext_viewers_push.log 2>&1 &
PUSHPID=$!
sleep 6
RB=$(awk '/VmRSS/{print $2}' "/proc/$PID/status")
TB=$(awk '{print $14+$15}' "/proc/$PID/stat")
( max=$RB; while kill -0 "$PID" 2>/dev/null; do r=$(awk '/VmRSS/{print $2}' "/proc/$PID/status" 2>/dev/null || echo 0); [ "$r" -gt "$max" ] 2>/dev/null && max=$r; echo "$max" >/root/ext_viewers_maxrss.txt; sleep 0.5; done ) &
SAMPLER=$!
SPECS=${EXTREME_VIEWERS:-"20000:30 30000:60 50000:90"}
for SPEC in $SPECS; do
  N="${SPEC%%:*}"
  SECS="${SPEC##*:}"
  echo "=== viewers=$N secs=$SECS ==="
  rb=$(awk '/VmRSS/{print $2}' "/proc/$PID/status"); tb=$(awk '{print $14+$15}' "/proc/$PID/stat")
  T0=$(date +%s)
  OUT=$(timeout $((SECS + 60)) "$LOAD" 'http://127.0.0.1:18080/flv/live/chain%d.flv' "$N" "$SECS" 2>&1 | tail -1)
  T1=$(date +%s)
  echo "load_wall_s=$((T1 - T0))"
  sleep 5
  ra=$(awk '/VmRSS/{print $2}' "/proc/$PID/status"); ta=$(awk '{print $14+$15}' "/proc/$PID/stat")
  fds=$(ls /proc/$PID/fd 2>/dev/null | wc -l)
  api=$(curl -s -o /dev/null -w '%{time_total}' --max-time 5 http://127.0.0.1:18080/api/streams 2>/dev/null || echo 0)
  echo "result=$OUT"
  echo "server_rss_kb=$rb->$ra cpu_ticks_delta=$((ta-tb)) fds=$fds api_s=$api load=$(cut -d' ' -f1 /proc/loadavg)"
  sleep 6
done
echo "peak_rss_kb=$(cat /root/ext_viewers_maxrss.txt 2>/dev/null || echo 0)"
echo "server_log_errors=$(grep -acE 'ERROR|WARN|panic' /root/ext_viewers_server.log || true)"
kill "$SAMPLER" "$PUSHPID" "$PID" 2>/dev/null || true
sleep 2
pkill -f flv_pull_load 2>/dev/null || true
pkill -f rtmp_push_load 2>/dev/null || true
pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
