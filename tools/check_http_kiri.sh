#!/usr/bin/env bash
set -u
cd /mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs
BIN=/root/m7s-target/release/m7s-rs
pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
sleep 1
env M7S_HTTP_BIND=127.0.0.1:18080 M7S_RTMP_BIND=127.0.0.1:11935 M7S_RECORD_ENABLED=0 \
  "$BIN" >/root/check_server.log 2>&1 &
PID=$!
for i in 1 2 3 4 5 6 7 8 9 10; do
  sleep 1
  if curl -sS --max-time 1 http://127.0.0.1:18080/api/summary >/tmp/sum.json 2>/dev/null; then
    echo "up_after=${i}s pid=$PID"; cat /tmp/sum.json; echo; break
  fi
  if ! kill -0 "$PID" 2>/dev/null; then echo "died"; break; fi
done
ss -ltnp 2>/dev/null | grep 18080 || true
grep -E 'HTTP|error|Error|panic' /root/check_server.log | head -10
kill "$PID" 2>/dev/null || true
