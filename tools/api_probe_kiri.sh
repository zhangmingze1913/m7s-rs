#!/usr/bin/env bash
set -u
cd /mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs
BIN=/root/m7s-target/release/m7s-rs
pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
sleep 1
env M7S_HTTP_BIND=127.0.0.1:18080 \
    M7S_RTMP_BIND=127.0.0.1:11935 \
    M7S_RECORD_ENABLED=0 \
    "$BIN" >/root/probe_server.log 2>&1 &
PID=$!
for i in $(seq 1 15); do
  sleep 1
  if curl -sS --max-time 1 http://127.0.0.1:18080/api/summary >/tmp/probe_sum.json 2>/dev/null; then break; fi
  if ! kill -0 "$PID" 2>/dev/null; then echo "server failed"; tail -20 /root/probe_server.log; exit 1; fi
done
cat /tmp/probe_sum.json; echo
node tools/api_probe.mjs http://127.0.0.1:18080 docs/APIFOX_PATHS_2026-12-13.txt >/root/probe_result.tsv 2>/root/probe_summary.txt
cat /root/probe_summary.txt
kill "$PID" 2>/dev/null || true
