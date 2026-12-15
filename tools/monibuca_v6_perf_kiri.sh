#!/usr/bin/env bash
set -u
cd /root/monibuca-v6
PUSH=/root/m7s-target/release/examples/rtmp_push_load
LOAD=/root/m7s-target/release/examples/flv_pull_load
pkill -f 'monibuca_linux_amd64' 2>/dev/null || true
pkill -f rtmp_push_load 2>/dev/null || true
pkill -f flv_pull_load 2>/dev/null || true
sleep 1
env M7S_ADMIN_DEV_MODE=1 ./monibuca_linux_amd64 > /root/m7s6_perf_server.log 2>&1 &
PID=$!
for i in $(seq 1 25); do sleep 1; curl -sS --max-time 1 http://127.0.0.1:8180/api/summary >/dev/null 2>&1 && break; done
kill -0 "$PID" 2>/dev/null || { echo server_failed; tail -20 /root/m7s6_perf_server.log; exit 1; }
rss() { awk '/VmRSS/{print $2}' "/proc/$PID/status" 2>/dev/null || echo 0; }
ticks() { awk '{print $14+$15}' "/proc/$PID/stat" 2>/dev/null || echo 0; }
fds() { ls /proc/$PID/fd 2>/dev/null | wc -l; }
echo "idle_rss_kb=$(rss) idle_fds=$(fds) idle_ticks=$(ticks)"
RB=$(rss); TB=$(ticks)
( max=0; while kill -0 "$PID" 2>/dev/null; do r=$(rss); [ "$r" -gt "$max" ] 2>/dev/null && max=$r; echo "$max" > /root/m7s6_maxrss.txt; sleep 1; done ) &
SAMPLER=$!
"$PUSH" 'rtmp://127.0.0.1:1935/live/chain%d' 100 20 4000 40 >/root/m7s6_fc_push.log 2>&1 &
PP=$!
sleep 4
PULL=$($LOAD 'http://127.0.0.1:8180/flv/live/chain%d.flv' 100 12 2>&1 | tail -1)
wait "$PP" 2>/dev/null
sleep 1
RA=$(rss); TA=$(ticks); FA=$(fds); MAX=$(cat /root/m7s6_maxrss.txt 2>/dev/null || echo "$RA")
echo "fullchain push=$(tail -1 /root/m7s6_fc_push.log)"
echo "fullchain pull=$PULL"
echo "fullchain rss_before=$RB rss_after=$RA rss_peak=$MAX fds_after=$FA cpu_ticks_delta=$((TA-TB))"
# Drop the first 100 streams by waiting for idle removal? Monibuca keeps them; stop/restart for clean 1K/5K test.
kill "$SAMPLER" "$PID" 2>/dev/null || true
sleep 2
pkill -f 'monibuca_linux_amd64' 2>/dev/null || true
env M7S_ADMIN_DEV_MODE=1 ./monibuca_linux_amd64 > /root/m7s6_perf_server2.log 2>&1 &
PID=$!
for i in $(seq 1 25); do sleep 1; curl -sS --max-time 1 http://127.0.0.1:8180/api/summary >/dev/null 2>&1 && break; done
"$PUSH" 'rtmp://127.0.0.1:1935/live/chain%d' 100 70 4000 40 >/root/m7s6_c_push.log 2>&1 &
PP=$!
sleep 5
TB=$(ticks); RB=$(rss)
for n in 1000 5000; do
  T0=$(ticks); R0=$(rss)
  RES=$(timeout 40 "$LOAD" 'http://127.0.0.1:8180/flv/live/chain%d.flv' "$n" 12 2>&1 | tail -1)
  T1=$(ticks); R1=$(rss)
  echo "viewers=$n $RES rss_kb=$R0->$R1 cpu_ticks_delta=$((T1-T0)) fds=$(fds)"
done
echo "=== HLS probe (official) ==="
curl -sS --max-time 8 -w '\nHTTP %{http_code}\n' http://127.0.0.1:8180/hls/live/chain0/index.m3u8 | head -10 || true
kill "$PP" "$PID" 2>/dev/null || true
pkill -f rtmp_push_load 2>/dev/null || true
pkill -f flv_pull_load 2>/dev/null || true
pkill -f 'monibuca_linux_amd64' 2>/dev/null || true
