#!/usr/bin/env bash
# 独立压测机（Windows 主机）场景：Kiri 服务端 + 100 路推流；在 eth0 上添加多个目标 IP
# (172.30.144.59..)，供 Windows 侧 flv_pull_load.exe 分目标地址连接。
set -u
cd /mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs
BIN=/root/m7s-target/release/m7s-rs
PUSH=/root/m7s-target/release/examples/rtmp_push_load
NUM=${EXTREME_DESTS:-7}
BASE_IP=${BASE_IP:-172.30.144.59}
sysctl -w net.core.somaxconn=65535 >/dev/null 2>&1 || true
sysctl -w net.ipv4.tcp_max_syn_backlog=65535 >/dev/null 2>&1 || true
sysctl -w net.ipv4.tcp_tw_reuse=1 >/dev/null 2>&1 || true
sysctl -w net.ipv4.ip_local_port_range='15000 65000' >/dev/null 2>&1 || true
pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
pkill -f rtmp_push_load 2>/dev/null || true
pkill -f flv_pull_load 2>/dev/null || true
sleep 2
# aliases .60 ... for destinations 2..NUM (base IP already on eth0)
ip link set eth0 up 2>/dev/null || true
for i in $(seq 1 $((NUM - 1))); do
  last=$((i + 59))
  ip addr add "172.30.144.$last/20" dev eth0 2>/dev/null || true
done
ip -4 addr show dev eth0 | grep 'inet ' > /root/indep_ips.txt
setsid env M7S_HTTP_BIND=0.0.0.0:18080 M7S_RTMP_BIND=0.0.0.0:11935 M7S_RECORD_ENABLED=0 \
  M7S_RTSP_ENABLED=0 M7S_SRT_ENABLED=0 M7S_GB28181_ENABLED=0 M7S_ONVIF_ENABLED=0 M7S_BACKLOG=65535 \
  bash -c 'ulimit -n 300000; exec "$0"' "$BIN" >/root/indep_server.log 2>&1 < /dev/null &
PID=$!
echo "$PID" > /root/indep_server.pid
for i in $(seq 1 20); do sleep 1; curl -sS --max-time 1 http://127.0.0.1:18080/api/summary >/dev/null 2>&1 && break; done
setsid "$PUSH" 'rtmp://127.0.0.1:11935/live/chain%d' 100 600 200 500 >/root/indep_push.log 2>&1 < /dev/null &
echo $! > /root/indep_push.pid
sleep 5
echo "SERVER_READY pid=$PID ips:"; cat /root/indep_ips.txt
