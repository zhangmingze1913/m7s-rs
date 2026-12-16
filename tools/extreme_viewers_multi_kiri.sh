#!/usr/bin/env bash
# 多目标地址观众极限：两个 flv_pull_load 分别连接 127.0.0.1 与 127.0.0.2:18080，
# 各自使用独立临时端口池，合计 N=2*PER 观众（默认 50,000）。
set -u
cd /mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs
BIN=/root/m7s-target/release/m7s-rs
PUSH=/root/m7s-target/release/examples/rtmp_push_load
LOAD=/root/m7s-target/release/examples/flv_pull_load
PER=${EXTREME_PER:-25000}
SECS=${EXTREME_SECS:-90}
NUM=${EXTREME_DESTS:-2}
export M7S_CONNECT_TIMEOUT_MS=${M7S_CONNECT_TIMEOUT_MS:-5000}
export M7S_FLV_LOAD_BUF_KB=${M7S_FLV_LOAD_BUF_KB:-32}
ulimit -n 300000 2>/dev/null || true
pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
pkill -f rtmp_push_load 2>/dev/null || true
pkill -f flv_pull_load 2>/dev/null || true
sleep 1
env M7S_HTTP_BIND=0.0.0.0:18080 M7S_RTMP_BIND=127.0.0.1:11935 M7S_RECORD_ENABLED=0 \
  M7S_RTSP_ENABLED=0 M7S_SRT_ENABLED=0 M7S_GB28181_ENABLED=0 M7S_ONVIF_ENABLED=0 M7S_BACKLOG=65535 \
  bash -c 'ulimit -n 300000; exec "$0"' "$BIN" >/root/ext_multi_server.log 2>&1 &
PID=$!
for i in $(seq 1 15); do sleep 1; curl -sS --max-time 1 http://127.0.0.1:18080/api/summary >/dev/null 2>&1 && break; done
"$PUSH" 'rtmp://127.0.0.1:11935/live/chain%d' 100 300 200 500 >/root/ext_multi_push.log 2>&1 &
PUSHPID=$!
sleep 6
RB=$(awk '/VmRSS/{print $2}' "/proc/$PID/status")
( max=$RB; while kill -0 "$PID" 2>/dev/null; do r=$(awk '/VmRSS/{print $2}' "/proc/$PID/status" 2>/dev/null || echo 0); [ "$r" -gt "$max" ] 2>/dev/null && max=$r; echo "$max" >/root/ext_multi_maxrss.txt; sleep 0.5; done ) &
SAMPLER=$!
LOADPIDS=()
for i in $(seq 0 $((NUM - 1))); do
  ip="127.0.0.$((i + 1))"
  "$LOAD" "http://$ip:18080/flv/live/chain%d.flv" "$PER" "$SECS" >"/root/ext_multi_$i.log" 2>&1 &
  LOADPIDS+=("$!")
done
for p in "${LOADPIDS[@]}"; do wait "$p" 2>/dev/null || true; done
sleep 5
RA=$(awk '/VmRSS/{print $2}' "/proc/$PID/status" 2>/dev/null || echo 0)
FDS=$(ls /proc/$PID/fd 2>/dev/null | wc -l)
API=$(curl -s -o /dev/null -w '%{time_total}' --max-time 5 http://127.0.0.1:18080/api/streams 2>/dev/null || echo 0)
cat /root/ext_multi_*.log > /root/ext_multi_all.log 2>/dev/null || true
SUM=$(awk '
  { for (i=1;i<=NF;i++) { split($i,kv,"="); if (kv[1]=="connected") c+=kv[2]; if (kv[1]=="failed") f+=kv[2]; if (kv[1]=="headers") h+=kv[2]; if (kv[1]=="bytes") b+=kv[2]; if (kv[1]=="read_errors") e+=kv[2]; if (kv[1]=="viewers") v+=kv[2]; } }
  END { printf "viewers=%d connected=%d failed=%d headers=%d bytes=%.0f read_errors=%d", v, c, f, h, b, e }' /root/ext_multi_all.log)
echo "=== total=$(($PER * NUM)) viewers ($NUM destinations x $PER) ==="
for i in $(seq 0 $((NUM - 1))); do echo "dest$i=[$(tail -1 "/root/ext_multi_$i.log" 2>/dev/null)]"; done
echo "sum=[$SUM]"
echo "server_rss_kb=$RB->$RA peak_rss_kb=$(cat /root/ext_multi_maxrss.txt 2>/dev/null || echo 0) fds=$FDS api_s=$API load=$(cut -d' ' -f1 /proc/loadavg)"
echo "server_log_errors=$(grep -acE 'ERROR|WARN|panic' /root/ext_multi_server.log || true)"
kill "$SAMPLER" "$PUSHPID" "$PID" 2>/dev/null || true
sleep 2
pkill -f flv_pull_load 2>/dev/null || true
pkill -f rtmp_push_load 2>/dev/null || true
pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
