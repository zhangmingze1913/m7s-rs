#!/usr/bin/env bash
set -u
ROOT=/mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs
PUSH=/root/m7s-target/release/examples/rtmp_push_load
LOAD=/root/m7s-target/release/examples/flv_pull_load
M7S=/root/m7s-target/release/m7s-rs
V6=/root/monibuca-v6/monibuca_linux_amd64
# Best-effort: freeze k3s/containerd so both servers see the same quiet host.
ps -eo pid,comm | grep -E 'k3s|containerd|coredns|metrics|local-path|kube' | grep -v grep | cut -d' ' -f1 | xargs -r kill -STOP 2>/dev/null || true
sleep 20

rss() { awk '/VmRSS/{print $2}' "/proc/$1/status" 2>/dev/null || echo 0; }
ticks() { awk '{print $14+$15}' "/proc/$1/stat" 2>/dev/null || echo 0; }

start_v6() {
  cd /root/monibuca-v6
  PORT=8180
  PUSH_PORT=1935
  env M7S_ADMIN_DEV_MODE=1 "$V6" >/root/h2h_v6.log 2>&1 &
  PID=$!
  for i in $(seq 1 25); do sleep 1; curl -sS --max-time 1 http://127.0.0.1:8180/api/summary >/dev/null 2>&1 && break; done
}

start_m7s() {
  cd "$ROOT"
  PORT=18080
  PUSH_PORT=11935
  env M7S_HTTP_BIND=127.0.0.1:18080 M7S_RTMP_BIND=127.0.0.1:11935 M7S_RECORD_ENABLED=0 \
    M7S_GB28181_ENABLED=0 M7S_ONVIF_ENABLED=0 M7S_IDLE_TIMEOUT=30 \
    "$M7S" --config config/server.toml >/root/h2h_m7s.log 2>&1 &
  PID=$!
  for i in $(seq 1 20); do sleep 1; curl -sS --max-time 1 http://127.0.0.1:18080/api/summary >/dev/null 2>&1 && break; done
}

run_case() {
  label=$1; viewers=$2; push_secs=$3
  if [ "$label" = "v6" ]; then start_v6; else start_m7s; fi
  RB=$(rss "$PID"); TB=$(ticks "$PID")
  maxrss_file=/root/h2h_max_$$.txt; echo "$RB" >"$maxrss_file"
  ( max=$RB; while kill -0 "$PID" 2>/dev/null; do r=$(rss "$PID"); [ "$r" -gt "$max" ] 2>/dev/null && max=$r; echo "$max" >"$maxrss_file"; sleep 0.5; done ) &
  SAMPLER=$!
  "$PUSH" "rtmp://127.0.0.1:$PUSH_PORT/live/chain%d" 100 "$push_secs" 4000 40 >/root/h2h_push.log 2>&1 &
  PP=$!
  sleep 4
  OUT=$(timeout 60 "$LOAD" "http://127.0.0.1:$PORT/flv/live/chain%d.flv" "$viewers" 12 2>&1 | tail -1)
  wait "$PP" 2>/dev/null
  sleep 1
  RA=$(rss "$PID"); TA=$(ticks "$PID"); MAX=$(cat "$maxrss_file" 2>/dev/null || echo "$RA")
  kill "$SAMPLER" 2>/dev/null || true
  kill "$PID" 2>/dev/null || true
  wait "$PID" 2>/dev/null || true
  pkill -f 'monibuca_linux_amd64' 2>/dev/null || true
  pkill -f "$M7S" 2>/dev/null || true
  pkill -f rtmp_push_load 2>/dev/null || true
  pkill -f flv_pull_load 2>/dev/null || true
  sleep 1
  echo "RESULT label=$label viewers=$viewers push_s=$push_secs cpu_ticks=$((TA-TB)) rss_peak_kb=$MAX rss_end_kb=$RA load=$(cut -d' ' -f1 /proc/loadavg) pull=[$OUT]"
}

echo "start load=$(cat /proc/loadavg)"
for round in 1 2 3; do
  run_case v6 100 20
  run_case m7s 100 20
done
for round in 1 2 3; do
  run_case v6 1000 30
  run_case m7s 1000 30
done
echo "end load=$(cat /proc/loadavg)"
