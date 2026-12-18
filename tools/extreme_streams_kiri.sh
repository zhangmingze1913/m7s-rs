#!/usr/bin/env bash
# 高流数极限：NGROUPS × 100 路 RTMP 推流 + 同样数量的 HTTP-FLV 观众（每流 1 观众）。
set -u
cd /mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs
BIN=/root/m7s-target/release/m7s-rs
PUSH=/root/m7s-target/release/examples/rtmp_push_load
LOAD=/root/m7s-target/release/examples/flv_pull_load
ulimit -n 300000 2>/dev/null || true
NGROUPS=${EXTREME_GROUPS:-5}
PREFIXES=()
for i in $(seq 0 $((NGROUPS - 1))); do
  PREFIXES+=("$(printf 'g%02d' "$i")")
done
pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
pkill -f rtmp_push_load 2>/dev/null || true
pkill -f flv_pull_load 2>/dev/null || true
sleep 1
env M7S_HTTP_BIND=127.0.0.1:18080 M7S_RTMP_BIND=127.0.0.1:11935 M7S_RECORD_ENABLED=0 \
  M7S_RTSP_ENABLED=0 M7S_SRT_ENABLED=0 M7S_GB28181_ENABLED=0 M7S_ONVIF_ENABLED=0 M7S_BACKLOG=65535 \
  bash -c 'ulimit -n 300000; exec "$0"' "$BIN" >/root/ext_streams_server.log 2>&1 &
PID=$!
for i in $(seq 1 15); do sleep 1; curl -sS --max-time 1 http://127.0.0.1:18080/api/summary >/dev/null 2>&1 && break; done
PIDS=()
for i in $(seq 0 $((NGROUPS - 1))); do
  p="${PREFIXES[$i]}"
  "$PUSH" "rtmp://127.0.0.1:11935/live/${p}%d" 100 150 200 500 >"/root/ext_streams_push_$i.log" 2>&1 &
  PIDS+=("$!")
done
sleep 10
STREAMS_BEFORE=$(curl -sS http://127.0.0.1:18080/v6/api/system/summary | grep -o '"streamCount":[0-9]*' | cut -d: -f2)
RB=$(awk '/VmRSS/{print $2}' "/proc/$PID/status")
TB=$(awk '{print $14+$15}' "/proc/$PID/stat")
( max=$RB; while kill -0 "$PID" 2>/dev/null; do r=$(awk '/VmRSS/{print $2}' "/proc/$PID/status" 2>/dev/null || echo 0); [ "$r" -gt "$max" ] 2>/dev/null && max=$r; echo "$max" >/root/ext_streams_maxrss.txt; sleep 0.5; done ) &
SAMPLER=$!
PULLPIDS=()
for i in $(seq 0 $((NGROUPS - 1))); do
  p="${PREFIXES[$i]}"
  "$LOAD" "http://127.0.0.1:18080/flv/live/${p}%d.flv" 100 20 >"/root/ext_streams_pull_$i.log" 2>&1 &
  PULLPIDS+=("$!")
done
for pp in "${PULLPIDS[@]}"; do wait "$pp" 2>/dev/null || true; done
sleep 3
RA=$(awk '/VmRSS/{print $2}' "/proc/$PID/status")
TA=$(awk '{print $14+$15}' "/proc/$PID/stat")
FDS=$(ls /proc/$PID/fd 2>/dev/null | wc -l)
S=$(curl -sS --max-time 3 http://127.0.0.1:18080/v6/api/system/summary 2>/dev/null || echo '{}')
API=$(curl -s -o /dev/null -w '%{time_total}' --max-time 5 http://127.0.0.1:18080/api/streams 2>/dev/null || echo 0)
echo "=== groups=$NGROUPS streams=$((NGROUPS*100)) viewers=$((NGROUPS*100)) ==="
echo "streams_before_push=$STREAMS_BEFORE summary_after=[$S]"
echo "pull_results:"
for i in $(seq 0 $((NGROUPS - 1))); do echo "  group$i: $(tail -1 "/root/ext_streams_pull_$i.log" 2>/dev/null)"; done
echo "server_rss_kb=$RB->$RA cpu_ticks_delta=$((TA-TB)) fds=$FDS api_s=$API load=$(cut -d' ' -f1 /proc/loadavg)"
echo "peak_rss_kb=$(cat /root/ext_streams_maxrss.txt 2>/dev/null || echo 0)"
echo "push_alive=$(for p in "${PIDS[@]}"; do kill -0 "$p" 2>/dev/null && echo -n 1 || echo -n 0; done)"
echo "server_log_errors=$(grep -acE 'ERROR|WARN|panic' /root/ext_streams_server.log || true)"
if [ -n "${EXTREME_API_BENCH:-}" ]; then
  # Compare full vs brief stream-table API while all streams are still alive.
  for q in "/api/streams" "/api/streams?brief=1" "/api/summary"; do
    for r in 1 2 3; do
      curl -s -o /tmp/ext_api_bench.out -w "api_bench url='${q}' run=${r} time=%{time_total} size=%{size_download}\n" --max-time 15 "http://127.0.0.1:18080${q}" 2>/dev/null || true
    done
  done
fi
kill "$SAMPLER" "${PIDS[@]}" "$PID" 2>/dev/null || true
sleep 2
pkill -f flv_pull_load 2>/dev/null || true
pkill -f rtmp_push_load 2>/dev/null || true
pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
