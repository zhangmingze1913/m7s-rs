#!/usr/bin/env bash
set -u
cd /mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs
BIN=/home/administrator/m7s-target/release/m7s-rs
PUSH=/home/administrator/m7s-target/release/examples/rtmp_push_load
PULL=/mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs/tools/wsl_flv_pull.py
LOG=/tmp/fullchain_server.log
OUT=/tmp/fullchain_result.txt

# clean environment: no stale server/load
pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
pkill -f rtmp_push_load 2>/dev/null || true
pkill -f wsl_flv_pull 2>/dev/null || true
sleep 1

env M7S_HTTP_BIND=127.0.0.1:18080 M7S_RTMP_BIND=127.0.0.1:11935 M7S_RECORD_ENABLED=0 "$BIN" >"$LOG" 2>&1 &
PID=$!
sleep 4
if ! kill -0 "$PID" 2>/dev/null; then
  echo "server failed"; tail -20 "$LOG"; exit 1
fi

RB=$(awk '/VmRSS/{print $2}' "/proc/$PID/status")
TB=$(awk '{print $14+$15}' "/proc/$PID/stat")

# sampler: peak RSS and max CPU ticks while load runs
(
  maxrss=0
  while kill -0 "$PID" 2>/dev/null; do
    rss=$(awk '/VmRSS/{print $2}' "/proc/$PID/status" 2>/dev/null || echo 0)
    [ "$rss" -gt "$maxrss" ] 2>/dev/null && maxrss=$rss
    echo "$maxrss" > /tmp/fullchain_maxrss.txt
    sleep 1
  done
) &
SAMPLER=$!

"$PUSH" 'rtmp://127.0.0.1:11935/live/chain%d' 100 20 > /tmp/fullchain_push.txt 2>&1 &
PUSHPID=$!
sleep 3
curl -s http://127.0.0.1:18080/api/summary > /tmp/fullchain_summary_before.json
PULLOUT=$(python3 "$PULL" http://127.0.0.1:18080/flv/live/chain0.flv 100 15 2>&1 | tail -1)
wait "$PUSHPID" 2>/dev/null
sleep 2
RA=$(awk '/VmRSS/{print $2}' "/proc/$PID/status")
TA=$(awk '{print $14+$15}' "/proc/$PID/stat")
MAXRSS=$(cat /tmp/fullchain_maxrss.txt 2>/dev/null || echo "$RA")
kill "$SAMPLER" 2>/dev/null || true
curl -s http://127.0.0.1:18080/api/summary > /tmp/fullchain_summary_after.json
STREAMS=$(curl -s http://127.0.0.1:18080/api/streams | python3 -c 'import json,sys; d=json.load(sys.stdin); print(len(d["data"]["streams"]))' 2>/dev/null || echo 0)
kill "$PID" 2>/dev/null || true
wait "$PID" 2>/dev/null

{
 echo "push=$(cat /tmp/fullchain_push.txt | tail -1)"
 echo "pull=$PULLOUT"
 echo "streams=$STREAMS"
 echo "rss_before=$RB rss_after=$RA rss_peak=$MAXRSS"
 echo "cpu_ticks_delta=$((TA-TB))"
 echo "summary_before=$(cat /tmp/fullchain_summary_before.json | head -c 300)"
 echo "summary_after=$(cat /tmp/fullchain_summary_after.json | head -c 300)"
 echo "server_warn=$(grep -c WARN "$LOG" 2>/dev/null || echo 0)"
} | tee "$OUT"
