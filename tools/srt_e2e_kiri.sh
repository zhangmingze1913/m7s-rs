#!/usr/bin/env bash
set -u
cd /mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs
BIN=/root/m7s-target/release/m7s-rs
pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
pkill -f 'ffmpeg.*srt://127.0.0.1:6000' 2>/dev/null || true
sleep 1
env M7S_HTTP_BIND=127.0.0.1:18080 M7S_RTMP_BIND=127.0.0.1:11935 M7S_RECORD_ENABLED=0 \
  M7S_GB28181_ENABLED=0 M7S_ONVIF_ENABLED=0 \
  "$BIN" >/root/srt_e2e_server.log 2>&1 &
PID=$!
for i in $(seq 1 15); do sleep 1; curl -sS --max-time 1 http://127.0.0.1:18080/api/summary >/dev/null 2>&1 && break; done
ffmpeg -hide_banner -loglevel warning -re \
  -f lavfi -i testsrc=size=320x240:rate=15 \
  -f lavfi -i sine=frequency=440:sample_rate=44100 \
  -c:v libx264 -preset ultrafast -tune zerolatency -pix_fmt yuv420p -g 30 -b:v 400k \
  -c:a aac -b:a 64k -f mpegts "srt://127.0.0.1:6000?streamid=live/srt0" \
  >/root/srt_e2e_push.log 2>&1 &
FPID=$!
sleep 6
echo "streams=$(curl -sS --max-time 3 http://127.0.0.1:18080/api/streams | head -c 400)"
echo "=== decode FLV from SRT ingest ==="
ffmpeg -hide_banner -loglevel info -i http://127.0.0.1:18080/flv/live/srt0.flv -t 3 -f null - 2>&1 | grep -E 'Stream #|frame=|Error|error' | tail -4
echo "=== srt server log ==="
grep -E 'SRT listening|SRT connect|SRT closed|stream_id' /root/srt_e2e_server.log | tail -5
kill "$FPID" "$PID" 2>/dev/null || true
pkill -f 'ffmpeg.*srt://127.0.0.1:6000' 2>/dev/null || true
