#!/usr/bin/env bash
set -u
cd /mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs
BIN=/root/m7s-target/release/m7s-rs
pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
pkill -f 'ffmpeg.*testsrc' 2>/dev/null || true
sleep 1
env M7S_HTTP_BIND=127.0.0.1:18080 M7S_RTMP_BIND=127.0.0.1:11935 M7S_RECORD_ENABLED=0 \
  M7S_GB28181_ENABLED=0 M7S_ONVIF_ENABLED=0 "$BIN" >/root/rtpps_server.log 2>&1 &
SPID=$!
for i in $(seq 1 15); do sleep 1; curl -sS --max-time 1 http://127.0.0.1:18080/api/summary >/dev/null 2>&1 && break; done
ffmpeg -hide_banner -loglevel warning -re -f lavfi -i testsrc=size=320x240:rate=15 \
  -f lavfi -i sine=frequency=440:sample_rate=44100 \
  -c:v libx264 -preset ultrafast -tune zerolatency -pix_fmt yuv420p -g 30 -b:v 400k \
  -c:a aac -b:a 64k -f flv rtmp://127.0.0.1:11935/live/src0 >/root/rtpps_push.log 2>&1 &
FPID=$!
sleep 6
echo "=== receive ==="
RECV=$(curl -sS --max-time 5 "http://127.0.0.1:18080/rtp/receive/ps?stream=live/psdst&listen=127.0.0.1:15000")
echo "$RECV"
echo "=== send ==="
SEND=$(curl -sS --max-time 5 "http://127.0.0.1:18080/rtp/send/ps?stream=live/src0&target=udp://127.0.0.1:15000&ssrc=305419896")
echo "$SEND"
sleep 6
echo "=== streams ==="
curl -sS --max-time 3 http://127.0.0.1:18080/api/streams | head -c 800
echo
echo "=== list ==="
curl -sS --max-time 3 http://127.0.0.1:18080/rtp/ps/list
echo
echo "=== decode FLV from PS/RTP receiver ==="
ffmpeg -hide_banner -loglevel info -i http://127.0.0.1:18080/flv/live/psdst.flv -t 3 -f null - 2>&1 | grep -E 'Stream #|frame=|Error|error' | tail -5
echo "=== compare direct src FLV ==="
timeout 5 curl -sS -o /tmp/rtpps_src.flv http://127.0.0.1:18080/flv/live/src0.flv || true
ffmpeg -hide_banner -loglevel info -i /tmp/rtpps_src.flv -t 3 -f null - 2>&1 | grep -E 'Stream #|frame=|Error|error|concealing' | tail -5
echo "=== flv probe src / psdst ==="
node tools/flv_probe.mjs http://127.0.0.1:18080/flv/live/src0.flv 3
node tools/flv_probe.mjs http://127.0.0.1:18080/flv/live/psdst.flv 3
echo "=== src video dump ==="
node tools/flv_video_dump.mjs http://127.0.0.1:18080/flv/live/src0.flv 2 | head -12
echo "=== psdst video dump ==="
node tools/flv_video_dump.mjs http://127.0.0.1:18080/flv/live/psdst.flv 2 | head -12
echo "=== stop ==="
for id in $(echo "$RECV" | grep -o '"id":[0-9]*' | head -1 | cut -d: -f2); do curl -sS --max-time 3 "http://127.0.0.1:18080/rtp/ps/stop?id=$id"; echo; done
for id in $(echo "$SEND" | grep -o '"id":[0-9]*' | head -1 | cut -d: -f2); do curl -sS --max-time 3 "http://127.0.0.1:18080/rtp/ps/stop?id=$id"; echo; done
kill "$FPID" "$SPID" 2>/dev/null || true
pkill -f 'ffmpeg.*testsrc' 2>/dev/null || true
