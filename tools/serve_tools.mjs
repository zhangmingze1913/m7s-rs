import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';

const root = process.argv[2] || '.';
const port = Number(process.argv[3] || 18081);
http.createServer((req, res) => {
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
