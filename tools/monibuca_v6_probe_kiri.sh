#!/usr/bin/env bash
set -u
cd /root/monibuca-v6
pkill -f 'monibuca_linux_amd64' 2>/dev/null || true
pkill -f 'ffmpeg.*testsrc' 2>/dev/null || true
sleep 1
env M7S_ADMIN_DEV_MODE=1 ./monibuca_linux_amd64 > /root/m7s6_serve.log 2>&1 &
PID=$!
for i in $(seq 1 25); do
  sleep 1
  curl -sS --max-time 1 http://127.0.0.1:8180/api/summary >/dev/null 2>&1 && break
done
echo "pid=$PID"
echo "=== /health ==="; curl -sS --max-time 3 -w '\nHTTP %{http_code}\n' http://127.0.0.1:8180/health
echo "=== /api/summary ==="; curl -sS --max-time 3 http://127.0.0.1:8180/api/summary; echo
echo "=== /v6/api/streams ==="; curl -sS --max-time 3 'http://127.0.0.1:8180/v6/api/streams?page=1&per_page=5' | head -c 600; echo
echo "=== /config/ ==="; curl -sS --max-time 3 http://127.0.0.1:8180/config/ | head -c 800; echo
echo "=== /api/plugins count ==="; curl -sS --max-time 3 http://127.0.0.1:8180/api/plugins | head -c 500; echo
echo "=== push rtmp live/test ==="
ffmpeg -hide_banner -loglevel warning -re -f lavfi -i testsrc=size=320x240:rate=15 \
  -f lavfi -i sine=frequency=440:sample_rate=44100 \
  -c:v libx264 -preset ultrafast -tune zerolatency -pix_fmt yuv420p -g 30 -b:v 400k \
  -c:a aac -b:a 64k -f flv rtmp://127.0.0.1:1935/live/test >/root/m7s6_push.log 2>&1 &
FPID=$!
sleep 6
echo "=== streams after push ==="; curl -sS --max-time 3 'http://127.0.0.1:8180/v6/api/streams?page=1&per_page=5' | head -c 900; echo
echo "=== probe FLV paths ==="
for u in /live/test.flv /flv/live/test.flv; do
  echo -n "$u -> "; curl -sS --max-time 3 -o /tmp/m7s6_probe.bin -w '%{http_code} %{size_download}\n' "http://127.0.0.1:8180$u" || true
done
echo "=== probe HLS ==="
curl -sS --max-time 3 -w '\nHTTP %{http_code}\n' http://127.0.0.1:8180/hls/live/test/index.m3u8 | head -8
echo "=== RTSP decode ==="
timeout 10 ffmpeg -hide_banner -loglevel info -rtsp_transport tcp -i rtsp://127.0.0.1:8554/live/test -t 2 -f null - 2>&1 | grep -E 'Stream #|frame=|Error|error' | tail -4
echo "=== server RSS/fds/cpu ==="
awk '/VmRSS/{print "rss_kb="$2}' /proc/$PID/status
ls /proc/$PID/fd 2>/dev/null | wc -l
awk '{print "cpu_ticks="$14+$15}' /proc/$PID/stat
kill "$FPID" "$PID" 2>/dev/null || true
pkill -f 'ffmpeg.*testsrc' 2>/dev/null || true
