#!/usr/bin/env bash
# 全链路载压 soak：100 路 RTMP 推流（4 KB / 40 ms）+ 1,000 路 HTTP-FLV 拉流，
# 持续 N 分钟，采样 RSS / fd / CPU / 流数 / 订阅数 / API 延迟。
set -u
cd /mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs
BIN=/root/m7s-target/release/m7s-rs
PUSH=/root/m7s-target/release/examples/rtmp_push_load
LOAD=/root/m7s-target/release/examples/flv_pull_load
ulimit -n 300000 2>/dev/null || true
MINUTES=${SOAK_MINUTES:-15}
VIEWERS=${SOAK_VIEWERS:-1000}
LOG=/root/fullchain_soak.log
: > "$LOG"

pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
pkill -f rtmp_push_load 2>/dev/null || true
pkill -f flv_pull_load 2>/dev/null || true
sleep 1

env M7S_HTTP_BIND=127.0.0.1:18080 M7S_RTMP_BIND=127.0.0.1:11935 M7S_RECORD_ENABLED=0 \
  M7S_RTSP_ENABLED=0 M7S_SRT_ENABLED=0 M7S_GB28181_ENABLED=0 M7S_ONVIF_ENABLED=0 \
  "$BIN" >/root/fcsoak_server.log 2>&1 &
PID=$!
for i in $(seq 1 15); do
  sleep 1
  if curl -sS --max-time 1 http://127.0.0.1:18080/api/summary >/dev/null 2>&1; then break; fi
done
if ! kill -0 "$PID" 2>/dev/null; then
  echo "SOAK_RESULT server_failed"
  tail -20 /root/fcsoak_server.log
  exit 1
fi
RB=$(awk '/VmRSS/{print $2}' "/proc/$PID/status")
TB=$(awk '{print $14+$15}' "/proc/$PID/stat")
RUN=$((MINUTES * 60 + 12))
"$PUSH" 'rtmp://127.0.0.1:11935/live/chain%d' 100 "$RUN" 4000 40 >/root/fcsoak_push.log 2>&1 &
PUSHPID=$!
sleep 6
"$LOAD" 'http://127.0.0.1:18080/flv/live/chain%d.flv' "$VIEWERS" "$RUN" >/root/fcsoak_load.log 2>&1 &
LOADPID=$!
sleep 4

MAXRSS=$RB
MAXFD=0
START=$(date +%s)
echo "SOAK_START $(date -u +%Y-%m-%dT%H:%M:%SZ) minutes=$MINUTES viewers=$VIEWERS pid=$PID" | tee -a "$LOG"
for i in $(seq 1 $((MINUTES * 2))); do
  sleep 30
  ALIVE=ok
  kill -0 "$PID" 2>/dev/null || ALIVE=server_dead
  kill -0 "$PUSHPID" 2>/dev/null || ALIVE="${ALIVE},push_dead"
  kill -0 "$LOADPID" 2>/dev/null || ALIVE="${ALIVE},load_dead"
  RSS=$(awk '/VmRSS/{print $2}' "/proc/$PID/status" 2>/dev/null || echo 0)
  CPU=$(awk '{print $14+$15}' "/proc/$PID/stat" 2>/dev/null || echo 0)
  FDS=$(ls /proc/$PID/fd 2>/dev/null | wc -l)
  [ "$RSS" -gt "$MAXRSS" ] 2>/dev/null && MAXRSS=$RSS
  [ "$FDS" -gt "$MAXFD" ] 2>/dev/null && MAXFD=$FDS
  S=$(curl -sS --max-time 3 http://127.0.0.1:18080/v6/api/system/summary 2>/dev/null || echo '{}')
  STREAMS=$(echo "$S" | grep -o '"streamCount":[0-9]*' | head -1 | cut -d: -f2)
  SUBS=$(echo "$S" | grep -o '"subscribeCount":[0-9]*' | head -1 | cut -d: -f2)
  API=$(curl -s -o /dev/null -w '%{time_total}' --max-time 3 http://127.0.0.1:18080/api/streams 2>/dev/null || echo 0)
  ELAPSED=$(( $(date +%s) - START ))
  echo "SOAK t=${ELAPSED}s rss_kb=$RSS max_rss_kb=$MAXRSS fds=$FDS streams=${STREAMS:-?} subscribers=${SUBS:-?} api_s=$API status=$ALIVE" | tee -a "$LOG"
done

sleep 1
RA=$(awk '/VmRSS/{print $2}' "/proc/$PID/status" 2>/dev/null || echo 0)
TA=$(awk '{print $14+$15}' "/proc/$PID/stat" 2>/dev/null || echo 0)
FDS_END=$(ls /proc/$PID/fd 2>/dev/null | wc -l)
S_END=$(curl -sS --max-time 3 http://127.0.0.1:18080/v6/api/system/summary 2>/dev/null || echo '{}')
kill "$LOADPID" "$PUSHPID" "$PID" 2>/dev/null || true
sleep 2
pkill -f flv_pull_load 2>/dev/null || true
pkill -f rtmp_push_load 2>/dev/null || true
pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
echo "SOAK_RESULT minutes=$MINUTES viewers=$VIEWERS rss_before_kb=$RB rss_peak_kb=$MAXRSS rss_end_kb=$RA fds_peak=$MAXFD fds_end=$FDS_END cpu_ticks=$((TA-TB)) summary_end=[$S_END] push=[$(tail -1 /root/fcsoak_push.log 2>/dev/null)] load=[$(tail -1 /root/fcsoak_load.log 2>/dev/null)]" | tee -a "$LOG"
