#!/usr/bin/env bash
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

# Raise the server's fd limit via a wrapper shell.
env M7S_HTTP_BIND=127.0.0.1:18080 M7S_RTMP_BIND=127.0.0.1:11935 M7S_RECORD_ENABLED=0 M7S_RTSP_ENABLED=0 M7S_SRT_ENABLED=0 M7S_GB28181_ENABLED=0 M7S_ONVIF_ENABLED=0 bash -c 'ulimit -n 300000; exec "$0"' "$BIN" >/root/conc_server.log 2>&1 &
PID=$!
sleep 3
if ! kill -0 "$PID" 2>/dev/null; then
  echo "server failed"; tail -20 /root/conc_server.log; exit 1
fi
echo "server_pid=$PID ulimit=$(awk '/Max open files/{print $4}' /proc/$PID/limits)"

# 100 low-bitrate streams (200 B / 500 ms), enough to exercise fan-out and I/O.
"$PUSH" 'rtmp://127.0.0.1:11935/live/chain%d' 100 150 200 500 >/root/conc_push.log 2>&1 &
PUSHPID=$!
sleep 6
echo "streams_before=$(curl -sS http://127.0.0.1:18080/api/summary | grep -o '"streams":[0-9]*')"

RB=$(awk '/VmRSS/{print $2}' "/proc/$PID/status")
TB=$(awk '{print $14+$15}' "/proc/$PID/stat")
( maxrss=$RB; while kill -0 "$PID" 2>/dev/null; do rss=$(awk '/VmRSS/{print $2}' "/proc/$PID/status" 2>/dev/null || echo 0); [ "$rss" -gt "$maxrss" ] 2>/dev/null && maxrss=$rss; echo "$maxrss" >/root/conc_maxrss.txt; sleep 1; done ) &
SAMPLER=$!

for N in 1000 5000 10000; do
  echo "=== viewers=$N ==="
  rb=$(awk '/VmRSS/{print $2}' "/proc/$PID/status")
  tb=$(awk '{print $14+$15}' "/proc/$PID/stat")
  OUT=$(timeout 120 "$LOAD" 'http://127.0.0.1:18080/flv/live/chain%d.flv' "$N" 20 2>&1 | tail -1)
  sleep 3
  ra=$(awk '/VmRSS/{print $2}' "/proc/$PID/status")
  ta=$(awk '{print $14+$15}' "/proc/$PID/stat")
  echo "result=$OUT"
  echo "server_rss_kb=$rb->$ra cpu_ticks_delta=$((ta-tb))"
  echo "summary=$(curl -sS http://127.0.0.1:18080/api/summary | head -c 220)"
  echo "fds=$(ls /proc/$PID/fd 2>/dev/null | wc -l) loadavg=$(cat /proc/loadavg)"
  sleep 5
done

echo "peak_rss_kb=$(cat /root/conc_maxrss.txt 2>/dev/null || echo 0)"
kill "$SAMPLER" 2>/dev/null || true
kill "$PUSHPID" 2>/dev/null || true
kill "$PID" 2>/dev/null || true
wait "$PID" 2>/dev/null || true
