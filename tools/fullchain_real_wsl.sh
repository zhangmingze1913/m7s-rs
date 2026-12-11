#!/usr/bin/env bash
set -u
cd /mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs
BIN=/home/administrator/m7s-target/release/m7s-rs
PUSH=/home/administrator/m7s-target/release/examples/rtmp_push_load
PULL=/mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs/tools/wsl_flv_pull.py

pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
pkill -f rtmp_push_load 2>/dev/null || true
pkill -f wsl_flv_pull 2>/dev/null || true
sleep 1

env M7S_HTTP_BIND=127.0.0.1:18080 M7S_RTMP_BIND=127.0.0.1:11935 M7S_RECORD_ENABLED=0 "$BIN" >/tmp/real_server.log 2>&1 &
PID=$!
sleep 3
kill -0 "$PID" 2>/dev/null || { echo server_failed; tail -20 /tmp/real_server.log; exit 1; }
RB=$(awk '/VmRSS/{print $2}' "/proc/$PID/status")
TB=$(awk '{print $14+$15}' "/proc/$PID/stat")

( maxrss=0; while kill -0 "$PID" 2>/dev/null; do rss=$(awk '/VmRSS/{print $2}' "/proc/$PID/status" 2>/dev/null || echo 0); [ "$rss" -gt "$maxrss" ] 2>/dev/null && maxrss=$rss; echo "$maxrss" >/tmp/real_maxrss.txt; sleep 1; done ) &
SAMPLER=$!

"$PUSH" 'rtmp://127.0.0.1:11935/live/chain%d' 100 20 4000 40 >/tmp/real_push.txt 2>&1 &
PUSHPID=$!
sleep 5
API_BEFORE=$(curl -s -o /tmp/real_streams_before.json -w '%{time_total}' http://127.0.0.1:18080/api/streams)
PULLOUT=$(python3 "$PULL" http://127.0.0.1:18080/flv/live/chain0.flv 100 12 2>&1 | tail -1)
wait "$PUSHPID" 2>/dev/null
sleep 1
API_AFTER=$(curl -s -o /tmp/real_streams_after.json -w '%{time_total}' http://127.0.0.1:18080/api/streams)
RA=$(awk '/VmRSS/{print $2}' "/proc/$PID/status")
TA=$(awk '{print $14+$15}' "/proc/$PID/stat")
MAXRSS=$(cat /tmp/real_maxrss.txt 2>/dev/null || echo "$RA")
kill "$SAMPLER" 2>/dev/null || true
STATS=$(python3 - <<'PY'
import json
d=json.load(open('/tmp/real_streams_after.json'))
s=[x for x in d['data']['streams'] if x['key']=='live/chain0']
if s:
    x=s[0]
    print(f"chain0_subscribers={x['subscribers']} chain0_bytes={x['bytes']} p99_us={x['latency_p99_us']} samples={x['latency_samples']}")
print("streams_total="+str(len(d['data']['streams'])))
PY
)
kill "$PID" 2>/dev/null; wait "$PID" 2>/dev/null
echo "push=$(tail -1 /tmp/real_push.txt)"
echo "pull=$PULLOUT"
echo "rss_before=$RB rss_after=$RA rss_peak=$MAXRSS"
echo "cpu_ticks_delta=$((TA-TB))"
echo "api_streams_before=${API_BEFORE}s api_streams_after=${API_AFTER}s"
echo "$STATS"
echo "warnings=$(grep -c WARN /tmp/real_server.log || true)"
