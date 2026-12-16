#!/usr/bin/env bash
# 混合 100K 尝试：WSL 内 2 目标×PER 观众 + Windows 主机 4 目标×12500 观众。
# 服务端由 independent_viewers_kiri_server.sh 启动。
set -u
cd /mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs
LOAD=/root/m7s-target/release/examples/flv_pull_load
PER=${PER:-25000}
SECS=${SECS:-60}
PID=$(cat /root/indep_server.pid)
rm -f /root/hyb_maxrss.txt /root/hyb_*.log
( max=0; for i in $(seq 1 $((SECS * 2 + 40))); do r=$(awk '/VmRSS/{print $2}' "/proc/$PID/status" 2>/dev/null || echo 0); [ "$r" -gt "$max" ] 2>/dev/null && max=$r; echo "$max" > /root/hyb_maxrss.txt; sleep 0.5; done ) &
SAMPLER=$!
"$LOAD" 'http://127.0.0.1:18080/flv/live/chain%d.flv' "$PER" "$SECS" >/root/hyb_a.log 2>&1 &
A=$!
"$LOAD" 'http://127.0.0.2:18080/flv/live/chain%d.flv' "$PER" "$SECS" >/root/hyb_b.log 2>&1 &
B=$!
wait "$A" 2>/dev/null || true
wait "$B" 2>/dev/null || true
kill "$SAMPLER" 2>/dev/null || true
echo "wsl_a=[$(tail -1 /root/hyb_a.log 2>/dev/null)]"
echo "wsl_b=[$(tail -1 /root/hyb_b.log 2>/dev/null)]"
echo "wsl_sum=[$(cat /root/hyb_a.log /root/hyb_b.log 2>/dev/null | awk '{for(i=1;i<=NF;i++){split($i,kv,"="); if(kv[1]=="viewers")v+=kv[2]; if(kv[1]=="connected")c+=kv[2]; if(kv[1]=="failed")f+=kv[2]; if(kv[1]=="headers")h+=kv[2]; if(kv[1]=="bytes")b+=kv[2]; if(kv[1]=="read_errors")e+=kv[2];}} END{printf "viewers=%d connected=%d failed=%d headers=%d bytes=%.0f read_errors=%d",v,c,f,h,b,e}')]"
echo "peak_rss_kb=$(cat /root/hyb_maxrss.txt 2>/dev/null || echo 0)"
bash tools/independent_viewers_kiri_status.sh
