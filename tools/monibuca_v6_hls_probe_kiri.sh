#!/usr/bin/env bash
set -u
cd /root/monibuca-v6
pkill -f 'monibuca_linux_amd64' 2>/dev/null || true
pkill -f 'ffmpeg.*testsrc' 2>/dev/null || true
sleep 1
env M7S_ADMIN_DEV_MODE=1 ./monibuca_linux_amd64 > /root/m7s6_hls.log 2>&1 &
PID=$!
for i in $(seq 1 25); do sleep 1; curl -sS --max-time 1 http://127.0.0.1:8180/api/summary >/dev/null 2>&1 && break; done
ffmpeg -hide_banner -loglevel warning -re -f lavfi -i testsrc=size=320x240:rate=15 \
  -f lavfi -i sine=frequency=440:sample_rate=44100 \
  -c:v libx264 -preset ultrafast -tune zerolatency -pix_fmt yuv420p -g 15 -b:v 400k \
  -c:a aac -b:a 64k -f flv rtmp://127.0.0.1:1935/live/hlsprobe >/root/m7s6_hls_push.log 2>&1 &
FPID=$!
sleep 12
echo "=== headers/playlist (max 15s) ==="
curl -sS --max-time 15 -D /tmp/m7s6_hls.hdr -o /tmp/m7s6_hls.m3u8 "http://127.0.0.1:8180/hls/live/hlsprobe/index.m3u8" || echo "curl_exit=$?"
cat /tmp/m7s6_hls.hdr 2>/dev/null | head -10
cat /tmp/m7s6_hls.m3u8 2>/dev/null | head -12
echo "=== hls plugin log ==="
grep -aiE 'hls|segment|playlist|error|warn' /root/m7s6_hls.log | tail -15
kill "$FPID" "$PID" 2>/dev/null || true
pkill -f 'ffmpeg.*testsrc' 2>/dev/null || true
