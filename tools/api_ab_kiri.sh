#!/usr/bin/env bash
# Controlled A/B for /api/streams serialization.
# Alternates baseline (A) and candidate (B) binaries in A-B-B-A order on the same
# 8000-stream RTMP load (no viewers), 12 sequential requests per endpoint/run.
# Results: /root/api_ab_results.tsv (api <tag> <url> <iter> <time_total> <size>).
set -u
cd /mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs
A=${AB_BIN_A:-/root/m7s-ab/v1.33-m7s-rs}
B=${AB_BIN_B:-/root/m7s-target/release/m7s-rs}
PUSH=/root/m7s-target/release/examples/rtmp_push_load
NGROUPS=${AB_GROUPS:-80}
ITERS=${AB_ITERS:-12}
OUT=/root/api_ab_results.tsv
: > "$OUT"
kill_all() {
  pkill -f rtmp_push_load 2>/dev/null || true
  pkill -f '^/root/m7s-target/release/m7s-rs' 2>/dev/null || true
  pkill -f '^/root/m7s-ab/v1.33-m7s-rs' 2>/dev/null || true
}
trap 'kill_all' EXIT
kill_all
sleep 3
run_one() {
  local tag=$1 bin=$2
  echo "=== run $tag binary=$bin ==="
  kill_all
  sleep 3
  env M7S_HTTP_BIND=127.0.0.1:18080 M7S_RTMP_BIND=127.0.0.1:11935 M7S_RECORD_ENABLED=0 \
    M7S_RTSP_ENABLED=0 M7S_SRT_ENABLED=0 M7S_GB28181_ENABLED=0 M7S_ONVIF_ENABLED=0 M7S_BACKLOG=65535 \
    bash -c 'ulimit -n 300000; exec "$0"' "$bin" >"/root/api_ab_server_${tag}.log" 2>&1 &
  local srv=$!
  for i in $(seq 1 20); do sleep 1; curl -sS --max-time 1 http://127.0.0.1:18080/api/summary >/dev/null 2>&1 && break; done
  local pids=()
  for i in $(seq 0 $((NGROUPS - 1))); do
    local p
    p=$(printf 'g%02d' "$i")
    "$PUSH" "rtmp://127.0.0.1:11935/live/${p}%d" 100 150 200 500 >"/root/api_ab_push_${tag}_$i.log" 2>&1 &
    pids+=("$!")
  done
  sleep 10
  local streams
  streams=$(curl -s --max-time 5 http://127.0.0.1:18080/api/summary | grep -o '"streams":[0-9]*' | head -1 | cut -d: -f2)
  local rss cpu
  rss=$(awk '/VmRSS/{print $2}' "/proc/$srv/status" 2>/dev/null || echo 0)
  cpu=$(awk '{print $14+$15}' "/proc/$srv/stat" 2>/dev/null || echo 0)
  printf 'meta\t%s\tbinary=%s\tstreams=%s\trss_kb=%s\tcpu_ticks=%s\tload=%s\n' \
    "$tag" "$bin" "${streams:-0}" "$rss" "$cpu" "$(cut -d' ' -f1 /proc/loadavg)" >> "$OUT"
  for i in $(seq 1 "$ITERS"); do
    for q in "/api/streams" "/api/streams?brief=1" "/api/summary"; do
      curl -s -o /dev/null -w "api\t${tag}\t${q}\t${i}\t%{time_total}\t%{size_download}\n" --max-time 15 \
        "http://127.0.0.1:18080${q}" >> "$OUT" 2>/dev/null || true
    done
  done
  local rss2 cpu2 errs
  rss2=$(awk '/VmRSS/{print $2}' "/proc/$srv/status" 2>/dev/null || echo 0)
  cpu2=$(awk '{print $14+$15}' "/proc/$srv/stat" 2>/dev/null || echo 0)
  errs=$(grep -acE 'ERROR|WARN|panic' "/root/api_ab_server_${tag}.log" 2>/dev/null || true)
  printf 'post\t%s\trss_kb=%s\tcpu_ticks=%s\tserver_log_errors=%s\n' "$tag" "${rss2:-0}" "${cpu2:-0}" "${errs:-0}" >> "$OUT"
  echo "  streams=$streams rss=$rss cpu=$cpu errs=$errs"
  for p in "${pids[@]}"; do kill "$p" 2>/dev/null || true; done
  kill "$srv" 2>/dev/null || true
  sleep 2
  kill_all
  sleep 1
}
# Counterbalanced order: A B B A (first and last baseline) to reduce drift bias.
for spec in A:1 B:1 B:2 A:2; do
  tag=${spec%%:*}
  idx=${spec##*:}
  if [ "$tag" = "A" ]; then bin=$A; else bin=$B; fi
  run_one "${tag}${idx}" "$bin"
done
echo "A/B done -> $OUT"
