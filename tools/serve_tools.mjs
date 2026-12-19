import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';

const root = process.argv[2] || '.';
const port = Number(process.argv[3] || 18081);
http.createServer((req, res) => {
  // Same-origin reverse proxy for Firefox E2E: pages served here can call
  // /webrtc/*, /api/*, /flv/*, /adapters/* without CORS (Firefox enforces it).
  const rawPath = (req.url || '/').split('?')[0];
  if (/^\/(webrtc|api|flv|adapters|whip|whep)(\/|$)/.test(rawPath)) {
    const p = http.request({ host: '127.0.0.1', port: 18080, path: req.url, method: req.method, headers: { ...req.headers, host: '127.0.0.1:18080' } }, (pr) => {
      res.writeHead(pr.statusCode || 502, pr.headers);
      pr.pipe(res);
    });
    p.on('error', () => { try { res.writeHead(502).end('proxy error'); } catch (_) {} });
    req.pipe(p);
    return;
  }
  const urlPath = decodeURIComponent((req.url || '/').split('?')[0]);
  const file = path.join(root, urlPath === '/' ? 'browser_e2e.html' : urlPath);
  if (!file.startsWith(path.resolve(root))) {
    res.writeHead(403).end();
    return;
  }
  fs.readFile(file, (err, data) => {
    if (err) {
      res.writeHead(404).end('not found');
      return;
    }
    const type = file.endsWith('.html') ? 'text/html' : 'application/octet-stream';
    res.writeHead(200, {'Content-Type': type}).end(data);
  });
}).listen(port, '127.0.0.1', () => console.log('serving ' + root + ' on ' + port));
