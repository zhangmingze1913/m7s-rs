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
  "$BIN" >/root/po_server.log 2>&1 &
PID=$!
for i in $(seq 1 15); do sleep 1; curl -sS --max-time 1 http://127.0.0.1:18080/api/summary >/dev/null 2>&1 && break; done
TB=$(awk '{print $14+$15}' /proc/$PID/stat)
RB=$(awk '/VmRSS/{print $2}' /proc/$PID/status)
"$PUSH" 'rtmp://127.0.0.1:11935/live/chain%d' "${COUNT:-100}" 20 "${FRAME:-4000}" "${INTERVAL:-40}" >/root/po_push.log 2>&1 &
PP=$!
wait "$PP"
RA=$(awk '/VmRSS/{print $2}' /proc/$PID/status)
TA=$(awk '{print $14+$15}' /proc/$PID/stat)
echo "push=$(tail -1 /root/po_push.log)"
echo "rss=$RB->$RA cpu_ticks=$((TA-TB))"
curl -s -o /dev/null -w 'api_after=%{time_total}\n' http://127.0.0.1:18080/api/streams
kill "$PID" 2>/dev/null || true
