#!/usr/bin/env bash
set -u
cd /mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs
BIN=/root/m7s-target/release/m7s-rs
pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
pkill -f 'ffmpeg.*testsrc' 2>/dev/null || true
sleep 1
env M7S_HTTP_BIND=127.0.0.1:18080 M7S_RTMP_BIND=127.0.0.1:11935 M7S_RECORD_ENABLED=0 \
  M7S_GB28181_ENABLED=0 M7S_ONVIF_ENABLED=0 "$BIN" >/root/hls_dbg_server.log 2>&1 &
SPID=$!
sleep 3
ffmpeg -hide_banner -loglevel warning -re -f lavfi -i testsrc=size=320x240:rate=15 \
  -f lavfi -i sine=frequency=440:sample_rate=44100 \
  -c:v libx264 -preset ultrafast -tune zerolatency -pix_fmt yuv420p -g 30 -b:v 400k \
  -c:a aac -b:a 64k -f flv rtmp://127.0.0.1:11935/live/chain0 >/root/hls_dbg_push.log 2>&1 &
FPID=$!
sleep 10
echo '--- m3u8 ---'
M3U8=$(curl -sS --max-time 5 http://127.0.0.1:18080/hls/live/chain0/index.m3u8)
echo "$M3U8"
LAST=$(echo "$M3U8" | grep '^seg-' | tail -1)
echo "last=$LAST"
curl -sS --max-time 5 -o /tmp/last.ts -w 'seg code=%{http_code} size=%{size_download}\n' "http://127.0.0.1:18080/hls/live/chain0/$LAST"
echo '--- local file decode ---'
ffmpeg -hide_banner -loglevel info -i /tmp/last.ts -t 2 -f null - 2>&1 | grep -E 'Stream #|frame=|non-existing|Invalid' | tail -4
echo '--- live hls decode ---'
timeout 20 ffmpeg -hide_banner -loglevel info -i http://127.0.0.1:18080/hls/live/chain0/index.m3u8 -t 4 -f null - 2>&1 | grep -E 'Stream #|frame=|non-existing|Invalid' | tail -6
echo "live_exit=$?"
echo '--- server errors ---'
grep -E 'ERROR|WARN|hls' /root/hls_dbg_server.log | tail -5
kill "$FPID" "$SPID" 2>/dev/null || true
pkill -f 'ffmpeg.*testsrc' 2>/dev/null || true
