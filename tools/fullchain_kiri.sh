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
env M7S_HTTP_BIND=127.0.0.1:18080 M7S_RTMP_BIND=127.0.0.1:11935 M7S_RECORD_ENABLED=0 \
  M7S_RTSP_ENABLED=0 M7S_SRT_ENABLED=0 M7S_GB28181_ENABLED=0 M7S_ONVIF_ENABLED=0 \
  "$BIN" >/root/fc_server.log 2>&1 &
PID=$!
for i in $(seq 1 15); do
  sleep 1
  if curl -sS --max-time 1 http://127.0.0.1:18080/api/summary >/dev/null 2>&1; then break; fi
done
kill -0 "$PID" 2>/dev/null || { echo server_failed; tail -20 /root/fc_server.log; exit 1; }
RB=$(awk '/VmRSS/{print $2}' "/proc/$PID/status")
TB=$(awk '{print $14+$15}' "/proc/$PID/stat")
( max=0; while kill -0 "$PID" 2>/dev/null; do r=$(awk '/VmRSS/{print $2}' "/proc/$PID/status" 2>/dev/null || echo 0); [ "$r" -gt "$max" ] 2>/dev/null && max=$r; echo "$max" >/root/fc_maxrss.txt; sleep 1; done ) &
SAMPLER=$!
"$PUSH" 'rtmp://127.0.0.1:11935/live/chain%d' 100 20 4000 40 >/root/fc_push.log 2>&1 &
PP=$!
sleep 4
API_B=$(curl -s -o /root/fc_before.json -w '%{time_total}' http://127.0.0.1:18080/api/streams)
PULL=$($LOAD 'http://127.0.0.1:18080/flv/live/chain%d.flv' 100 12 2>&1 | tail -1)
wait "$PP" 2>/dev/null
sleep 1
RA=$(awk '/VmRSS/{print $2}' "/proc/$PID/status")
TA=$(awk '{print $14+$15}' "/proc/$PID/stat")
MAX=$(cat /root/fc_maxrss.txt 2>/dev/null || echo "$RA")
API_A=$(curl -s -o /root/fc_after.json -w '%{time_total}' http://127.0.0.1:18080/api/streams)
kill "$SAMPLER" 2>/dev/null || true
kill "$PID" 2>/dev/null || true
echo "push=$(tail -1 /root/fc_push.log)"
echo "pull=$PULL"
echo "rss_before=$RB rss_after=$RA rss_peak=$MAX"
echo "cpu_ticks_delta=$((TA-TB))"
echo "api_before=${API_B}s api_after=${API_A}s"
