#!/usr/bin/env bash
set -u
PID=$(cat /root/indep_server.pid 2>/dev/null || echo 0)
if [ "$PID" = "0" ] || [ ! -d "/proc/$PID" ]; then echo "server_dead"; exit 0; fi
RSS=$(awk '/VmRSS/{print $2}' "/proc/$PID/status" 2>/dev/null || echo 0)
FDS=$(ls /proc/$PID/fd 2>/dev/null | wc -l)
API=$(curl -s -o /dev/null -w '%{time_total}' --max-time 5 http://127.0.0.1:18080/api/streams 2>/dev/null || echo 0)
echo "server_rss_kb=$RSS fds=$FDS api_s=$API server_log_errors=$(grep -acE 'ERROR|WARN|panic' /root/indep_server.log || true) wsl_load=$(cut -d' ' -f1 /proc/loadavg)"
