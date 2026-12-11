#!/usr/bin/env bash
set -u
cd /mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs
BIN=/home/administrator/m7s-target/release/m7s-rs
PUSH=/home/administrator/m7s-target/release/examples/rtmp_push_load
PULL=/mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs/tools/wsl_flv_pull.py

run_case() {
  name=$1; pushes=$2; pulls=$3; secs=$4
  LOG=/tmp/bench_${name}.log
  env M7S_HTTP_BIND=127.0.0.1:18080 M7S_RTMP_BIND=127.0.0.1:11935 M7S_RECORD_ENABLED=0 "$BIN" >"$LOG" 2>&1 &
  PID=$!
  sleep 3
  if ! kill -0 "$PID" 2>/dev/null; then echo "$name server_failed"; return; fi
  RB=$(awk '/VmRSS/{print $2}' "/proc/$PID/status")
  TB=$(awk '{print $14+$15}' "/proc/$PID/stat")
  "$PUSH" 'rtmp://127.0.0.1:11935/live/chain%d' "$pushes" "$secs" 4000 40 >/tmp/bench_push.txt 2>&1 &
  PP=$!
  sleep 3
  if [ "$pulls" -gt 0 ]; then
    PULLOUT=$(python3 "$PULL" http://127.0.0.1:18080/flv/live/chain0.flv "$pulls" "$((secs-5))" 2>&1 | tail -1)
  else
    PULLOUT="none"
  fi
  wait "$PP" 2>/dev/null
  sleep 1
  RA=$(awk '/VmRSS/{print $2}' "/proc/$PID/status")
  TA=$(awk '{print $14+$15}' "/proc/$PID/stat")
  kill "$PID" 2>/dev/null; wait "$PID" 2>/dev/null
  echo "$name pushes=$pushes pulls=$pulls secs=$secs cpu_ticks=$((TA-TB)) rss=${RB}->${RA} pull=[$PULLOUT] push=[$(tail -1 /tmp/bench_push.txt)]"
}

run_case push100_only 100 0 20
run_case push1_pull100 1 100 20
run_case push100_pull100 100 100 20
