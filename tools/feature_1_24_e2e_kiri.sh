#!/usr/bin/env bash
# v1.24 feature E2E: /debug/api/tcpdump, independent IDR index, WHIP Opus->AAC.
set -u
cd /mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs
BIN=/root/m7s-target/release/m7s-rs
pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
pkill -f 'ffmpeg.*testsrc' 2>/dev/null || true
sleep 1
env M7S_HTTP_BIND=127.0.0.1:18080 M7S_RTMP_BIND=127.0.0.1:11935 M7S_RECORD_ENABLED=0 \
  M7S_RTSP_ENABLED=0 M7S_SRT_ENABLED=0 M7S_GB28181_ENABLED=0 M7S_ONVIF_ENABLED=0 \
  "$BIN" >/root/feat24_server.log 2>&1 &
PID=$!
for i in $(seq 1 20); do sleep 1; curl -sS --max-time 1 http://127.0.0.1:18080/api/summary >/dev/null 2>&1 && break; done

echo "=== 1) tcpdump endpoint ==="
( for i in $(seq 1 60); do curl -s --max-time 1 http://127.0.0.1:18080/api/summary >/dev/null 2>&1; sleep 0.05; done ) &
NOISE=$!
curl -sS --max-time 10 'http://127.0.0.1:18080/debug/api/tcpdump?iface=any&packets=8&duration=3&format=json' >/root/feat24_tcp.json 2>/dev/null || true
node -e "const fs=require('fs');const j=JSON.parse(fs.readFileSync('/root/feat24_tcp.json','utf8'));if(j.code!==0)throw new Error(JSON.stringify(j));const d=j.data;console.log('tcpdump_json packets='+d.packets+' bytes='+d.bytes+' iface='+d.interface+' dur='+d.duration_secs);fs.writeFileSync('/root/feat24_tcp.pcap',Buffer.from(d.base64,'base64'));" 2>&1 || cat /root/feat24_tcp.json | head -c 300
xxd -l 4 /root/feat24_tcp.pcap 2>/dev/null | head -1
curl -sS --max-time 10 -D /root/feat24_tcp.hdr -o /root/feat24_tcp_bin.pcap 'http://127.0.0.1:18080/debug/api/tcpdump?iface=any&packets=4&duration=2' 2>/dev/null || true
grep -aiE 'HTTP/|Content-Type|X-Pcap-Packets|Content-Disposition' /root/feat24_tcp.hdr | tr -d '\r'
ls -l /root/feat24_tcp_bin.pcap 2>/dev/null | awk '{print "binary_pcap_bytes="$5}'
wait $NOISE 2>/dev/null || true

echo "=== 2) IDR index (RTMP real H264) ==="
ffmpeg -hide_banner -loglevel error -re -f lavfi -i testsrc=size=320x240:rate=25 \
  -c:v libx264 -preset ultrafast -tune zerolatency -pix_fmt yuv420p -g 25 -b:v 300k \
  -f flv rtmp://127.0.0.1:11935/live/idr >/root/feat24_idr_push.log 2>&1 &
IPID=$!
sleep 4
curl -sS --max-time 3 'http://127.0.0.1:18080/api/streams' > /root/feat24_streams.json
node -e "const j=JSON.parse(require('fs').readFileSync('/root/feat24_streams.json','utf8'));const s=j.data.streams.find(x=>x.key==='live/idr');if(!s)throw new Error('no live/idr');console.log('idr_stream idr_count='+s.idr_count+' last_idr_ms='+s.last_idr_ms+' video='+s.video_codec);if(!(s.idr_count>0))throw new Error('idr_count not updated');" 2>&1
curl -sS --max-time 3 'http://127.0.0.1:18080/api/streams?brief=1' > /root/feat24_brief.json
node -e "const j=JSON.parse(require('fs').readFileSync('/root/feat24_brief.json','utf8'));const s=j.data.streams.find(x=>x.key==='live/idr');console.log('brief idr_count='+(s&&s.idr_count)+' fields='+Object.keys(s||{}).join(','));" 2>&1
kill $IPID 2>/dev/null || true

echo "=== 3) WHIP Opus -> AAC ==="
ffmpeg -hide_banner -loglevel warning -re -f lavfi -i testsrc=size=320x240:rate=25 \
  -f lavfi -i sine=frequency=440:sample_rate=48000 \
  -c:v libx264 -preset ultrafast -tune zerolatency -pix_fmt yuv420p -g 25 -b:v 300k \
  -c:a libopus -b:a 64k -ar 48000 -ac 2 -f whip 'http://127.0.0.1:18080/webrtc/whip?app=live&stream=opus-test' >/root/feat24_whip.log 2>&1 &
WPID=$!
sleep 8
curl -sS --max-time 3 'http://127.0.0.1:18080/api/streams' > /root/feat24_streams2.json
node -e "const j=JSON.parse(require('fs').readFileSync('/root/feat24_streams2.json','utf8'));const s=j.data.streams.find(x=>x.key==='live/opus-test');if(!s)throw new Error('no live/opus-test');console.log('opus_stream video='+s.video_codec+' audio='+s.audio_codec+' idr_count='+s.idr_count);" 2>&1
curl -sS --max-time 4 -o /root/feat24_opus.flv 'http://127.0.0.1:18080/flv/live/opus-test.flv' 2>/dev/null || true
ffmpeg -hide_banner -i /root/feat24_opus.flv -t 2 -f null - 2>&1 | grep -E 'Stream #|Audio:|Video:' | head -4
grep -aE 'WHIP Opus|WHIP audio|WARNING|ERROR' /root/feat24_server.log | tail -6
kill $WPID 2>/dev/null || true
sleep 1
echo "server_log_errors=$(grep -acE 'ERROR|WARN|panic' /root/feat24_server.log || true)"
kill $PID 2>/dev/null || true
sleep 1
pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
pkill -f 'ffmpeg.*testsrc' 2>/dev/null || true
