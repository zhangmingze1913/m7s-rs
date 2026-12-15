#!/usr/bin/env bash
set -u
cd /mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs
BIN=/root/m7s-target/release/m7s-rs
cp config/server.toml /tmp/v6_api_config.toml
pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
pkill -f 'ffmpeg.*testsrc' 2>/dev/null || true
sleep 1
env M7S_HTTP_BIND=127.0.0.1:18080 M7S_RTMP_BIND=127.0.0.1:11935 M7S_RECORD_ENABLED=0 \
  M7S_GB28181_ENABLED=0 M7S_ONVIF_ENABLED=0 "$BIN" --config /tmp/v6_api_config.toml >/root/v6_api_server.log 2>&1 &
PID=$!
for i in $(seq 1 15); do sleep 1; curl -sS --max-time 1 http://127.0.0.1:18080/api/summary >/dev/null 2>&1 && break; done
ffmpeg -hide_banner -loglevel warning -re -f lavfi -i testsrc=size=320x240:rate=15 \
  -f lavfi -i sine=frequency=440:sample_rate=44100 \
  -c:v libx264 -preset ultrafast -tune zerolatency -pix_fmt yuv420p -g 30 -b:v 400k \
  -c:a aac -b:a 64k -f flv rtmp://127.0.0.1:11935/live/src0 >/root/v6_api_push.log 2>&1 &
FPID=$!
sleep 10
echo "=== streams ==="
curl -sS --max-time 3 'http://127.0.0.1:18080/v6/api/streams?page=1&per_page=5' | head -c 700; echo
echo "=== stream detail ==="
curl -sS --max-time 3 http://127.0.0.1:18080/v6/api/streams/live/src0 | head -c 500; echo
echo "=== tracks/video ==="
curl -sS --max-time 3 http://127.0.0.1:18080/v6/api/streams/live/src0/tracks/video; echo
echo "=== subscribers ==="
curl -sS --max-time 3 http://127.0.0.1:18080/v6/api/streams/live/src0/subscribers; echo
echo "=== system/info ==="
curl -sS --max-time 3 http://127.0.0.1:18080/v6/api/system/info; echo
echo "=== system/summary ==="
curl -sS --max-time 3 http://127.0.0.1:18080/v6/api/system/summary; echo
echo "=== system/health ==="
curl -sS --max-time 3 http://127.0.0.1:18080/v6/api/system/health; echo
echo "=== plugins ==="
curl -sS --max-time 3 http://127.0.0.1:18080/v6/api/plugins | head -c 300; echo
echo "=== secret ==="
curl -sS --max-time 3 'http://127.0.0.1:18080/v6/api/streams/secret?stream_path=live/src0&type=publish'; echo
echo "=== config/ ==="
curl -sS --max-time 3 http://127.0.0.1:18080/config/ | head -c 400; echo
echo "=== config/hls ==="
curl -sS --max-time 3 http://127.0.0.1:18080/config/hls | head -c 400; echo
echo "=== PUT config/hls ==="
curl -sS --max-time 3 -X PUT -H 'Content-Type: application/json' -d '{"segment_secs":2}' http://127.0.0.1:18080/config/hls | head -c 500; echo
echo "=== config/hls after ==="
curl -sS --max-time 3 http://127.0.0.1:18080/config/hls | head -c 300; echo
echo "=== temp config segment_secs ==="
grep -n 'segment_secs' /tmp/v6_api_config.toml | head -2
echo "=== alias PUT/GET ==="
curl -sS --max-time 3 -X PUT -H 'Content-Type: application/json' -d '{"alias":"live/a1","stream_path":"live/src0"}' http://127.0.0.1:18080/v6/api/aliases; echo
curl -sS --max-time 3 http://127.0.0.1:18080/v6/api/aliases; echo
echo "=== alias disable/enable ==="
curl -sS --max-time 3 -X POST "http://127.0.0.1:18080/v6/api/aliases/live%2Fa1/disable"; echo
curl -sS --max-time 3 http://127.0.0.1:18080/v6/api/aliases; echo
curl -sS --max-time 3 -X POST "http://127.0.0.1:18080/v6/api/aliases/live%2Fa1/enable"; echo
curl -sS --max-time 3 http://127.0.0.1:18080/v6/api/aliases; echo
echo "=== alias DELETE ==="
curl -sS --max-time 3 -X DELETE -w '\nstatus=%{http_code}\n' 'http://127.0.0.1:18080/v6/api/aliases/live%2Fa1'
echo "=== proxies push create/list/start ==="
curl -sS --max-time 3 -X POST -H 'Content-Type: application/json' -d '{"name":"p1","stream_path":"live/src0","push_url":"rtmp://127.0.0.1:1935/live/dest","push_on_start":false}' http://127.0.0.1:18080/v6/api/proxies/push; echo
curl -sS --max-time 3 http://127.0.0.1:18080/v6/api/proxies/push; echo
curl -sS --max-time 3 -X POST http://127.0.0.1:18080/v6/api/proxies/push/1/start; echo
echo "=== tasks tree/stop/restart ==="
curl -sS --max-time 3 http://127.0.0.1:18080/v6/api/tasks/tree | head -c 700; echo
curl -sS --max-time 3 -X POST http://127.0.0.1:18080/v6/api/tasks/push:1/stop; echo
curl -sS --max-time 3 -X POST http://127.0.0.1:18080/v6/api/tasks/push:1/restart; echo
curl -sS --max-time 3 -X DELETE -o /dev/null -w 'proxy_delete_status=%{http_code}\n' http://127.0.0.1:18080/v6/api/proxies/push/1
echo "=== config page ==="
curl -sS --max-time 3 -o /tmp/v6_cfg_page.html -w 'config_page_status=%{http_code} size=%{size_download}\n' http://127.0.0.1:18080/config/page/hls
grep -o 'segment_secs' /tmp/v6_cfg_page.html | head -1
echo "=== delete stream ==="
curl -sS --max-time 3 -X DELETE -o /dev/null -w 'status=%{http_code}\n' http://127.0.0.1:18080/v6/api/streams/live/src0
sleep 1
curl -sS --max-time 3 'http://127.0.0.1:18080/v6/api/streams?page=1&per_page=5' | head -c 200; echo
kill "$FPID" "$PID" 2>/dev/null || true
pkill -f 'ffmpeg.*testsrc' 2>/dev/null || true
