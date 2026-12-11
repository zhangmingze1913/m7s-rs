#!/usr/bin/env bash
set -u
cd /mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs
BIN=/home/administrator/m7s-target/release/m7s-rs
LOAD=/home/administrator/m7s-target/release/examples/rtmp_push_load
LOG=/tmp/perf_server.log
env M7S_HTTP_BIND=127.0.0.1:18080 M7S_RTMP_BIND=127.0.0.1:11935 M7S_RECORD_ENABLED=0 "$BIN" >"$LOG" 2>&1 &
PID=$!
sleep 4
echo "before_streams=$(curl -s http://127.0.0.1:18080/api/streams | head -c 120)"
RB=$(awk '/VmRSS/{print $2}' "/proc/$PID/status")
TB=$(awk '{print $14+$15}' "/proc/$PID/stat")
/usr/bin/time -f 'elapsed=%e' "$LOAD" 'rtmp://127.0.0.1:11935/live/load%d' 100 5 2>&1 | tail -3
sleep 2
RA=$(awk '/VmRSS/{print $2}' "/proc/$PID/status")
TA=$(awk '{print $14+$15}' "/proc/$PID/stat")
echo "rss_before=$RB rss_after=$RA cpu_ticks_delta=$((TA-TB))"
echo "after_streams=$(curl -s http://127.0.0.1:18080/api/streams | head -c 200)"
kill "$PID"
wait "$PID" 2>/dev/null
tail -5 "$LOG"
