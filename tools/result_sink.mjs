// Tiny HTTP result sink for Firefox/headless E2E pages (POST body saved to file).
// Usage: node tools/result_sink.mjs 18082 /root/ff_result.txt
import http from 'http';
import fs from 'fs';
const port = Number(process.argv[2] || 18082);
const file = process.argv[3] || '/root/ff_result.txt';
http.createServer((req, res) => {
  res.setHeader('Access-Control-Allow-Origin', '*');
  res.setHeader('Access-Control-Allow-Headers', '*');
  res.setHeader('Access-Control-Allow-Methods', 'POST, GET, OPTIONS');
  if (req.method === 'OPTIONS') { res.writeHead(204); res.end(); return; }
  let body = '';
  req.on('data', (c) => { body += c; if (body.length > 1 << 20) req.destroy(); });
  req.on('end', () => {
    if (req.url.startsWith('/result') && body) {
      try { fs.writeFileSync(file, body); } catch (_) {}
    }
    res.writeHead(200, { 'Content-Type': 'text/plain' });
    res.end('ok');
  });
}).listen(port, '127.0.0.1', () => console.log('result sink on', port, '->', file));
