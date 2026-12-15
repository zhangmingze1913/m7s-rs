#!/usr/bin/env bash
set -u
for u in \
  'https://download.m7s.live/bin/monibuca_v6_linux_amd64.tar.gz' \
  'https://download.m7s.live/beta/monibuca_v6_linux_amd64.tar.gz' \
  'https://download.m7s.live/bin/monibuca_linux_amd64.tar.gz' \
  'https://download.m7s.live/bin/monibuca_v6_linux_arm64.tar.gz' \
  'https://download.m7s.live/bin/stress_v6_linux_amd64.tar.gz' \
  'https://download.m7s.live/beta/stress_v6_linux_amd64.tar.gz' \
  'https://download.m7s.live/bin/admin.zip'; do
  code=$(curl -sS -o /dev/null -w '%{http_code} %{size_download}' --max-time 25 -r 0-100 "$u" 2>&1 || true)
  echo "$code $u"
done
echo '--- install.sh ---'
curl -sS --max-time 20 https://monibuca.com/install.sh | head -40 || true
