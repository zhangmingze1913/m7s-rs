// Probe every Apifox path against a running m7s-rs instance.
// Usage: node api_probe.mjs <base-url> <path-file>
import fs from 'node:fs';

const base = process.argv[2] || 'http://127.0.0.1:18080';
const file = process.argv[3] || 'docs/APIFOX_PATHS_2026-12-13.txt';
const paths = fs.readFileSync(file, 'utf8').split('\n').map((s) => s.trim()).filter(Boolean);

async function probe(method, path) {
  const sample = path.replace(/\{[^}]+\}/g, 'test');
  const ctrl = new AbortController();
  const timer = setTimeout(() => ctrl.abort(), 2500);
  const started = Date.now();
  try {
    const res = await fetch(base + sample, {
      method,
      headers: {'Content-Type': 'application/json'},
      body: method === 'POST' ? '{}' : undefined,
      signal: ctrl.signal,
    });
    const text = await res.text();
    return {status: res.status, ms: Date.now() - started, body: text.slice(0, 80).replace(/\s+/g, ' ')};
  } catch (e) {
    return {status: 'ERR', ms: Date.now() - started, body: String(e).slice(0, 60)};
  } finally {
    clearTimeout(timer);
  }
}

const rows = [];
for (const path of paths) {
  const get = await probe('GET', path);
  const post = await probe('POST', path);
  rows.push({path, get, post});
}
const missing = rows.filter((r) => r.get.status === 404 && r.post.status === 404);
for (const r of rows) {
  console.log(`${r.path}\tGET=${r.get.status}\tPOST=${r.post.status}\tGETms=${r.get.ms}\tGETbody=${r.get.body}`);
}
console.error(`TOTAL=${rows.length} BOTH_404=${missing.length}`);
