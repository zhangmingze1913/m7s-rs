#!/usr/bin/env bash
# WaitQueue（订阅先于发布）E2E：M7S_WAIT_TIMEOUT=15，先发起 FLV 请求，0.5 s 后推流。
set -u
cd /mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs
BIN=/root/m7s-target/release/m7s-rs
pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
pkill -f 'ffmpeg.*testsrc' 2>/dev/null || true
sleep 1
cp config/server.toml /tmp/waitq.toml
env M7S_HTTP_BIND=127.0.0.1:18080 M7S_RTMP_BIND=127.0.0.1:11935 M7S_RECORD_ENABLED=0 \
  M7S_RTSP_ENABLED=0 M7S_SRT_ENABLED=0 M7S_GB28181_ENABLED=0 M7S_ONVIF_ENABLED=0 \
  M7S_WAIT_TIMEOUT=15 "$BIN" --config /tmp/waitq.toml >/tmp/waitq_server.log 2>&1 &
PID=$!
for i in $(seq 1 15); do sleep 1; curl -sS --max-time 1 http://127.0.0.1:18080/api/summary >/dev/null 2>&1 && break; done
echo "=== subscribe before publish ==="
( curl -sS --max-time 20 -o /tmp/waitq.flv -w 'waitq_status=%{http_code} bytes=%{size_download} time=%{time_total}\n' \
    http://127.0.0.1:18080/flv/live/waitq.flv > /tmp/waitq_curl.txt 2>&1 ) &
CPID=$!
sleep 0.5
ffmpeg -hide_banner -loglevel warning -re -f lavfi -i testsrc=size=320x240:rate=25 \
  -c:v libx264 -preset ultrafast -tune zerolatency -pix_fmt yuv420p -g 25 -b:v 300k \
  -f flv rtmp://127.0.0.1:11935/live/waitq >/tmp/waitq_push.log 2>&1 &
FPID=$!
wait "$CPID" 2>/dev/null || true
cat /tmp/waitq_curl.txt
echo "flv_header=$(head -c 3 /tmp/waitq.flv | cat -v)"
sleep 1
echo "=== missing stream timeout ==="
curl -sS --max-time 20 -o /tmp/waitq_missing.txt -w 'missing_status=%{http_code} time=%{time_total}\n' \
  http://127.0.0.1:18080/flv/live/missing.flv || true
cat /tmp/waitq_missing.txt; echo
echo "=== HLS WaitQueue: subscribe before publish ==="
( curl -sS --max-time 14 -o /tmp/waitq_hls.m3u8 -w 'hls_status=%{http_code} bytes=%{size_download} time=%{time_total}\n' \
    http://127.0.0.1:18080/hls/live/waitqhls/index.m3u8 > /tmp/waitq_hls_curl.txt 2>&1 ) &
HPID=$!
sleep 0.5
ffmpeg -hide_banner -loglevel warning -re -f lavfi -i testsrc=size=320x240:rate=25 \
  -c:v libx264 -preset ultrafast -tune zerolatency -pix_fmt yuv420p -g 25 -b:v 300k \
  -f flv rtmp://127.0.0.1:11935/live/waitqhls >/tmp/waitq_hls_push.log 2>&1 &
HFPID=$!
wait "$HPID" 2>/dev/null || true
cat /tmp/waitq_hls_curl.txt
echo "hls_body=$(head -c 80 /tmp/waitq_hls.m3u8 | tr '\n' ' ')"
sleep 1
echo "=== HLS missing stream timeout ==="
curl -sS --max-time 20 -o /tmp/waitq_hls_missing.txt -w 'hls_missing_status=%{http_code} time=%{time_total}\n' \
  http://127.0.0.1:18080/hls/live/missinghls/index.m3u8 || true
cat /tmp/waitq_hls_missing.txt; echo
echo "server_errors=$(grep -acE 'ERROR|WARN|panic' /tmp/waitq_server.log || true)"
kill "$HFPID" "$FPID" "$PID" 2>/dev/null || true
sleep 1
pkill -f 'ffmpeg.*testsrc' 2>/dev/null || true
pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
rm -f /tmp/waitq.toml /tmp/waitq.flv /tmp/waitq_curl.txt /tmp/waitq_missing.txt /tmp/waitq_hls* 
