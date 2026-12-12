#!/usr/bin/env bash
set -u
cd /mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs
BIN=/root/m7s-target/release/m7s-rs
pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
sleep 1
env M7S_HTTP_BIND=127.0.0.1:18080 M7S_RTMP_BIND=127.0.0.1:11935 M7S_RECORD_ENABLED=0 \
  M7S_CRONTAB_FILE=/tmp/apifox-crontab.json "$BIN" >/root/smoke_server.log 2>&1 &
PID=$!
for i in $(seq 1 15); do
  sleep 1
  if curl -sS --max-time 1 http://127.0.0.1:18080/api/summary >/dev/null 2>&1; then break; fi
done
node tools/crontab_api_smoke.mjs http://127.0.0.1:18080
kill "$PID" 2>/dev/null || true
rm -f /tmp/apifox-crontab.json
