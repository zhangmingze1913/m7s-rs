#!/usr/bin/env bash
# HTTP-FLV 真实流解码 + late-joiner（缓存 config/keyframe）正确性检查。
set -u
cd /mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs
BIN=/root/m7s-target/release/m7s-rs
pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
pkill -f 'ffmpeg.*testsrc' 2>/dev/null || true
sleep 1
cp config/server.toml /tmp/flv_check.toml
env M7S_HTTP_BIND=127.0.0.1:18080 M7S_RTMP_BIND=127.0.0.1:11935 M7S_RECORD_ENABLED=0 \
  M7S_RTSP_ENABLED=0 M7S_SRT_ENABLED=0 M7S_GB28181_ENABLED=0 M7S_ONVIF_ENABLED=0 \
  "$BIN" --config /tmp/flv_check.toml >/tmp/flv_check_server.log 2>&1 &
PID=$!
for i in $(seq 1 15); do sleep 1; curl -sS --max-time 1 http://127.0.0.1:18080/api/summary >/dev/null 2>&1 && break; done
ffmpeg -hide_banner -loglevel warning -re -f lavfi -i testsrc=size=320x240:rate=25 \
  -f lavfi -i sine=frequency=440:sample_rate=48000 \
  -c:v libx264 -preset ultrafast -tune zerolatency -pix_fmt yuv420p -g 25 -b:v 400k \
  -c:a aac -b:a 64k -ac 2 -f flv rtmp://127.0.0.1:11935/live/src0 >/tmp/flv_check_push.log 2>&1 &
FPID=$!
sleep 6
for i in $(seq 1 20); do
  sleep 1
  curl -sS --max-time 2 http://127.0.0.1:18080/api/streams 2>/dev/null | grep -q 'live/src0' && break
done
echo "=== late-joiner decode #1 ==="
ffmpeg -hide_banner -loglevel error -i http://127.0.0.1:18080/flv/live/src0.flv -t 6 -progress /tmp/flv_check_prog.txt -f null - 2>/tmp/flv_check_dec1.err
echo "decode1_exit=$? stderr_lines=$(wc -l < /tmp/flv_check_dec1.err)"
grep -E 'frame=|fps=' /tmp/flv_check_prog.txt | tail -2
echo "=== second late-joiner decode #2 ==="
ffmpeg -hide_banner -loglevel error -i http://127.0.0.1:18080/flv/live/src0.flv -t 5 -progress /tmp/flv_check_prog2.txt -f null - 2>/tmp/flv_check_dec2.err || true
echo "decode2_stderr_lines=$(wc -l < /tmp/flv_check_dec2.err)"
grep -E 'frame=|fps=' /tmp/flv_check_prog2.txt | tail -2
echo "=== server errors ==="
grep -acE 'ERROR|WARN|panic' /tmp/flv_check_server.log || true
kill "$FPID" "$PID" 2>/dev/null || true
sleep 1
pkill -f 'ffmpeg.*testsrc' 2>/dev/null || true
pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
rm -f /tmp/flv_check.toml
