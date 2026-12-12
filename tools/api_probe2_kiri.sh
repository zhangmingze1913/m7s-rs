#!/usr/bin/env bash
set -u
cd /mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs
BIN=/root/m7s-target/release/m7s-rs
PUSH=/root/m7s-target/release/examples/rtmp_push_load
pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
pkill -f rtmp_push_load 2>/dev/null || true
sleep 1
env M7S_HTTP_BIND=127.0.0.1:18080 M7S_RTMP_BIND=127.0.0.1:11935 M7S_RECORD_ENABLED=0 \
  "$BIN" >/root/probe2_server.log 2>&1 &
PID=$!
for i in $(seq 1 15); do
  sleep 1
  if curl -sS --max-time 1 http://127.0.0.1:18080/api/summary >/dev/null 2>&1; then break; fi
  if ! kill -0 "$PID" 2>/dev/null; then echo "server died"; tail -20 /root/probe2_server.log; exit 1; fi
done
"$PUSH" 'rtmp://127.0.0.1:11935/live/probe0' 1 120 4000 40 >/root/probe2_push.log 2>&1 &
PUSHPID=$!
sleep 4
curl -sS --max-time 2 http://127.0.0.1:18080/api/summary | head -c 160; echo
node tools/api_probe2.mjs http://127.0.0.1:18080 docs/APIFOX_APIS_2026-12-13.csv /root/probe2.tsv
kill "$PUSHPID" 2>/dev/null || true
kill "$PID" 2>/dev/null || true
