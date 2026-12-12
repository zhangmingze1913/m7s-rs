// Probe Apifox APIs using method + placeholder substitution.
// Usage: node api_probe2.mjs <base> <csv> <output-tsv>
import fs from 'node:fs';

const base = process.argv[2] || 'http://127.0.0.1:18080';
const csv = process.argv[3] || 'docs/APIFOX_APIS_2026-12-13.csv';
const outFile = process.argv[4] || '/root/probe2.tsv';

const map = {
  '{streamPath}': 'live/probe0',
  '{streampath}': 'live/probe0',
  '{app}/{name}': 'live/probe0',
  '{app}': 'live',
  '{name}': 'probe0',
  '{id}': '1',
  '{type}': 'mp4',
  '{recordType}': 'mp4',
  '{protocol}': 'rtmp',
  '{pullCount}': '1',
  '{pushCount}': '1',
  '{cmdType}': 'start',
  '{deviceId}': '34020000001320000001',
  '{channelId}': '34020000001320000001',
  '{serverGBId}': '34020000002000000001',
  '{groupId}': '1',
  '{pid}': '1',
  '{sessionId}': '1',
  '{plan}': '0'.repeat(168),
};

function fill(path) {
  let out = path;
  for (const [k, v] of Object.entries(map)) out = out.split(k).join(v);
  return out.replace(/\{[^}]+\}/g, '1');
}

async function probe(method, path) {
  const ctrl = new AbortController();
  const timer = setTimeout(() => ctrl.abort(), 3000);
  try {
    const res = await fetch(base + path, {
      method,
      headers: {'Content-Type': 'application/json'},
      body: method === 'GET' ? undefined : '{}',
      signal: ctrl.signal,
    });
    const text = await res.text();
    return {status: res.status, body: text.replace(/\s+/g, ' ').slice(0, 120)};
  } catch (e) {
    return {status: 'ERR', body: String(e).slice(0, 100)};
  } finally {
    clearTimeout(timer);
  }
}

const lines = fs.readFileSync(csv, 'utf8').split('\n').map((l) => l.replace(/\r$/, '')).slice(1).filter(Boolean);
const rows = [];
for (const line of lines) {
  const m = line.match(/^(\d+),"(.*)",([^,]*),(.*)$/);
  if (!m) continue;
  const [id, name, method, path] = [m[1], m[2], m[3], m[4]];
  const urlPath = fill(path);
  const methods = method ? [method] : ['GET', 'POST'];
  const results = [];
  for (const mm of methods) {
    const r = await probe(mm, urlPath);
    r.method = mm;
    results.push(r);
  }
  const missing = results.every((r) => r.status === 404 && (/^not found\b/i.test(r.body.trim()) || /"message":"not found"/.test(r.body)));
  rows.push({id, name, path, urlPath, results, missing});
}
const tsv = ['id\tname\tmethod\tpath\tprobe_path\tstatuses\tbodies\tmissing'];
for (const r of rows) {
  tsv.push([
    r.id,
    r.name,
    r.results.map((x) => x.method).join('|'),
    r.path,
    r.urlPath,
    r.results.map((x) => x.status).join('|'),
    r.results.map((x) => x.body).join(' | '),
    r.missing,
  ].join('\t'));
}
fs.writeFileSync(outFile, tsv.join('\n') + '\n');
const missing = rows.filter((r) => r.missing);
console.log(`TOTAL=${rows.length} MISSING=${missing.length}`);
for (const r of missing) console.log(`MISSING ${r.results[0].method} ${r.path} (${r.name})`);
