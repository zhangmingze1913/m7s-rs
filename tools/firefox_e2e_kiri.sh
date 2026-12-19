#!/usr/bin/env bash
# Multi-browser E2E with headless Firefox (WHEP receive + audio-only WHIP publish).
# Firefox is the distribution package from Alpine (musl build); fake media via profile prefs.
set -u
cd /mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs
BIN=/root/m7s-target/release/m7s-rs
OPENH264_ZIP=${OPENH264_ZIP:-/tmp/openh264plugin.zip}
pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
pkill -f 'ffmpeg.*testsrc' 2>/dev/null || true
pkill -f '[s]erve_tools.mjs' 2>/dev/null || true
pkill -f '[r]esult_sink.mjs' 2>/dev/null || true
pkill -f 'firefox.*ff-profile' 2>/dev/null || true
sleep 1
env M7S_HTTP_BIND=127.0.0.1:18080 M7S_RTMP_BIND=127.0.0.1:11935 M7S_RECORD_ENABLED=0 \
  M7S_RTSP_ENABLED=0 M7S_SRT_ENABLED=0 M7S_GB28181_ENABLED=0 M7S_ONVIF_ENABLED=0 \
  "$BIN" >/root/ff_server.log 2>&1 &
PID=$!
for i in $(seq 1 20); do sleep 1; curl -sS --max-time 1 http://127.0.0.1:18080/api/summary >/dev/null 2>&1 && break; done
ffmpeg -hide_banner -loglevel warning -re -f lavfi -i testsrc=size=320x240:rate=25 \
  -f lavfi -i sine=frequency=440:sample_rate=48000 \
  -c:v libx264 -preset ultrafast -tune zerolatency -pix_fmt yuv420p -g 25 -b:v 400k \
  -c:a aac -b:a 64k -ac 2 -f flv rtmp://127.0.0.1:11935/live/e2e >/root/ff_push.log 2>&1 &
FPID=$!
for i in $(seq 1 25); do sleep 1; curl -sS --max-time 1 http://127.0.0.1:18080/api/streams 2>/dev/null | grep -q '"name":"e2e"' && break; done
ffmpeg -hide_banner -loglevel warning -re -f lavfi -i sine=frequency=660:sample_rate=48000 \
  -c:a aac -b:a 64k -ac 2 -f flv rtmp://127.0.0.1:11935/live/ffaudio >/root/ff_push_audio.log 2>&1 &
FPID2=$!
for i in $(seq 1 25); do sleep 1; curl -sS --max-time 1 http://127.0.0.1:18080/api/streams 2>/dev/null | grep -q '"name":"ffaudio"' && break; done
node tools/serve_tools.mjs "$PWD/tools" 18081 >/root/ff_httpd.log 2>&1 &
HTTPD=$!
rm -f /root/ff_result.txt
node tools/result_sink.mjs 18082 /root/ff_result.txt >/root/ff_sink.log 2>&1 &
SINK=$!
sleep 1
export XDG_RUNTIME_DIR=/tmp/xdg-root
mkdir -p "$XDG_RUNTIME_DIR"; chmod 700 "$XDG_RUNTIME_DIR"
mkprofile() {
  rm -rf "$1"; mkdir -p "$1"
  cat > "$1/user.js" <<'EOF'
user_pref("media.navigator.streams.fake", true);
user_pref("media.navigator.permission.disabled", true);
user_pref("media.autoplay.default", 0);
user_pref("media.autoplay.blocking_policy", 0);
user_pref("media.peerconnection.enabled", true);
user_pref("media.peerconnection.ice.loopback", true);
user_pref("media.peerconnection.ice.obfuscate_host_addresses", false);
user_pref("media.ffmpeg.allow-openh264", true);
user_pref("media.gmp-gmpopenh264.enabled", true);
user_pref("media.gmp-gmpopenh264.version", "2.6.0");
user_pref("media.gmp-gmpopenh264.lastUpdate", 1700000000);
user_pref("media.peerconnection.video.h264_enabled", true);
user_pref("network.dns.disableIPv6", true);
user_pref("browser.shell.checkDefaultBrowser", false);
user_pref("datareporting.policy.dataSubmissionEnabled", false);
user_pref("toolkit.telemetry.enabled", false);
user_pref("app.update.auto", false);
user_pref("gfx.webrender.software", true);
user_pref("layers.acceleration.disabled", true);
user_pref("dom.security.https_only_mode", false);
EOF
  # Optional Cisco OpenH264 GMP plugin (encode-video[h264]/decode-video[h264]).
  # Obtained from the URL listed in Firefox omni.ja; if absent the script still
  # runs the audio-only WHEP/WHIP checks.
  if [ -f "$OPENH264_ZIP" ]; then
    mkdir -p "$1/gmp-gmpopenh264/2.6.0"
    unzip -o -q "$OPENH264_ZIP" -d "$1/gmp-gmpopenh264/2.6.0" || true
  fi
}
PROF=/tmp/ff-profile-whep
mkprofile "$PROF"
# With the Cisco OpenH264 GMP plugin present Firefox supports H264 encode/decode:
# default to full A/V (WHEP H264+AAC stream + A/V WHIP publish). Without it,
# fall back to the audio-only checks (AAC -> Opus/PCMU, audio-only WHIP).
if [ -f "$OPENH264_ZIP" ]; then
  WHEP_STREAM=${WHEP_STREAM:-e2e}
  FF_WHIP_VIDEO=${FF_WHIP_VIDEO:-1}
else
  WHEP_STREAM=${WHEP_STREAM:-ffaudio}
  FF_WHIP_VIDEO=${FF_WHIP_VIDEO:-0}
fi
WHEP_URL="http://127.0.0.1:18081/whep_v6_probe.html?whep=http%3A%2F%2F127.0.0.1%3A18081%2Fwebrtc%2Fwhep%3Fapp%3Dlive%26stream%3D${WHEP_STREAM}&report=http%3A%2F%2F127.0.0.1%3A18082%2Fresult"
MOZ_HEADLESS=1 MOZ_DISABLE_GMP_SANDBOX=1 MOZ_DISABLE_RDD_SANDBOX=1 timeout 35 firefox --headless --no-remote --profile "$PROF" "$WHEP_URL" >/root/ff_whep.log 2>&1 &
FF=$!
for i in $(seq 1 25); do sleep 1; [ -s /root/ff_result.txt ] && break; done
echo "=== Firefox WHEP ==="
cp /root/ff_result.txt /root/ff_whep_result.json 2>/dev/null || true
head -c 3200 /root/ff_result.txt 2>/dev/null; echo
kill "$FF" 2>/dev/null || true
pkill -f 'firefox.*ff-profile' 2>/dev/null || true
sleep 2
rm -f /root/ff_result.txt
PROF2=/tmp/ff-profile-whip
mkprofile "$PROF2"
WHIP_URL="http://127.0.0.1:18081/browser_opus_whip.html?audio=opus&video=${FF_WHIP_VIDEO:-0}&h264=1&base=http%3A%2F%2F127.0.0.1%3A18081&report=http%3A%2F%2F127.0.0.1%3A18082%2Fresult"
MOZ_HEADLESS=1 MOZ_DISABLE_GMP_SANDBOX=1 MOZ_DISABLE_RDD_SANDBOX=1 timeout 35 firefox --headless --no-remote --profile "$PROF2" "$WHIP_URL" >/root/ff_whip.log 2>&1 &
FF2=$!
for i in $(seq 1 25); do sleep 1; [ -s /root/ff_result.txt ] && break; done
sleep 2
echo "=== Firefox WHIP audio-only (page log) ==="
head -c 900 /root/ff_result.txt 2>/dev/null; echo
echo "=== streams ==="
curl -sS --max-time 3 'http://127.0.0.1:18080/api/streams' >/root/ff_streams.json
node -e "const j=JSON.parse(require('fs').readFileSync('/root/ff_streams.json','utf8'));const s=j.data.streams.find(x=>x.key==='live/browser-opus');console.log('browser-opus:',JSON.stringify(s&&{video:s.video_codec,audio:s.audio_codec,bytes:s.bytes,subs:s.subscribers}));" 2>&1
echo "=== FLV decode ==="
curl -sS --max-time 6 -o /root/ff_whip.flv 'http://127.0.0.1:18080/flv/live/browser-opus.flv' 2>/dev/null || true
ffmpeg -hide_banner -i /root/ff_whip.flv -t 2 -f null - 2>&1 | grep -E 'Stream #|Audio:|Video:' | head -4
echo "=== server audio log ==="
grep -aE 'WHIP Opus->AAC start|AAC frames|WHIP audio codec|WHEP' /root/ff_server.log | tail -6
kill "$FF2" "$SINK" "$HTTPD" "$FPID2" "$FPID" "$PID" 2>/dev/null || true
sleep 1
pkill -f 'firefox.*ff-profile' 2>/dev/null || true
pkill -f 'ffmpeg.*testsrc' 2>/dev/null || true
pkill -f 'm7s-target/release/m7s-rs' 2>/dev/null || true
pkill -f 'serve_tools.mjs' 2>/dev/null || true
pkill -f 'result_sink.mjs' 2>/dev/null || true
