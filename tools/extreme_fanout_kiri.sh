#!/usr/bin/env bash
# 高码率扇出极限：100 路 RTMP 推流（4000 B / 40 ms ≈ 10 MB/s 入流）+ 1K/2K/4K HTTP-FLV 观众。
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
  bash -c 'ulimit -n 300000; exec "$0"' "$BIN" >/root/ext_fanout_server.log 2>&1 &
PID=$!
for i in $(seq 1 15); do sleep 1; curl -sS --max-time 1 http://127.0.0.1:18080/api/summary >/dev/null 2>&1 && break; done
"$PUSH" 'rtmp://127.0.0.1:11935/live/chain%d' 100 180 4000 40 >/root/ext_fanout_push.log 2>&1 &
PUSHPID=$!
sleep 6
RB=$(awk '/VmRSS/{print $2}' "/proc/$PID/status")
( max=$RB; while kill -0 "$PID" 2>/dev/null; do r=$(awk '/VmRSS/{print $2}' "/proc/$PID/status" 2>/dev/null || echo 0); [ "$r" -gt "$max" ] 2>/dev/null && max=$r; echo "$max" >/root/ext_fanout_maxrss.txt; sleep 0.5; done ) &
SAMPLER=$!
for N in ${EXTREME_FANOUT:-1000 2000 4000}; do
  echo "=== viewers=$N ==="
  rb=$(awk '/VmRSS/{print $2}' "/proc/$PID/status"); tb=$(awk '{print $14+$15}' "/proc/$PID/stat")
  OUT=$(timeout 150 "$LOAD" 'http://127.0.0.1:18080/flv/live/chain%d.flv' "$N" 20 2>&1 | tail -1)
  sleep 4
  ra=$(awk '/VmRSS/{print $2}' "/proc/$PID/status"); ta=$(awk '{print $14+$15}' "/proc/$PID/stat")
  fds=$(ls /proc/$PID/fd 2>/dev/null | wc -l)
  api=$(curl -s -o /dev/null -w '%{time_total}' --max-time 5 http://127.0.0.1:18080/api/streams 2>/dev/null || echo 0)
  echo "result=$OUT"
  echo "server_rss_kb=$rb->$ra cpu_ticks_delta=$((ta-tb)) fds=$fds api_s=$api load=$(cut -d' ' -f1 /proc/loadavg)"
  sleep 6
done
echo "peak_rss_kb=$(cat /root/ext_fanout_maxrss.txt 2>/dev/null || echo 0)"
echo "push=[$(tail -1 /root/ext_fanout_push.log)]"
echo "server_log_errors=$(grep -acE 'ERROR|WARN|panic' /root/ext_fanout_server.log || true)"
kill "$SAMPLER" "$PUSHPID" "$PID" 2>/dev/null || true
sleep 2
pkill -f flv_pull_load 2>/dev/null || true
pkill -f rtmp_push_load 2>/dev/null || true
pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
