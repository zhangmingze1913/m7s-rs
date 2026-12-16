#!/usr/bin/env bash
set -u
PID=$(cat /root/indep_server.pid 2>/dev/null || echo 0)
SECS=${1:-90}
max=0
for i in $(seq 1 $((SECS * 2))); do
  r=$(awk '/VmRSS/{print $2}' "/proc/$PID/status" 2>/dev/null || echo 0)
  [ "$r" -gt "$max" ] 2>/dev/null && max=$r
  echo "$max" > /root/indep_maxrss.txt
  sleep 0.5
done
echo "peak_rss_kb=$max"
