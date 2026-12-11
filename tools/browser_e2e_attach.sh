#!/usr/bin/env bash
set -u
cd /mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs
pkill -f 'chromium.*remote-debugging-port=9222' 2>/dev/null || true
pkill -f 'serve_tools.mjs' 2>/dev/null || true
sleep 1
node tools/serve_tools.mjs "$PWD/tools" 18081 >/root/e2e_attach_httpd.log 2>&1 &
HTTPD=$!
sleep 1
rm -rf /tmp/e2e-attach
chromium \
  --headless=new --no-sandbox --disable-gpu \
  --use-fake-device-for-media-stream --use-fake-ui-for-media-stream \
  --autoplay-policy=no-user-gesture-required \
  --allow-file-access-from-files --disable-web-security \
  --remote-debugging-port=9222 \
  --user-data-dir=/tmp/e2e-attach \
  "http://127.0.0.1:18081/browser_e2e.html" >/root/e2e_attach_chrome.log 2>&1 &
CHROME=$!
sleep 3
node tools/cdp_e2e.mjs > /root/e2e_attach_result.txt 2>/root/e2e_attach_node.log || true
cat /root/e2e_attach_result.txt
kill "$CHROME" "$HTTPD" 2>/dev/null || true
