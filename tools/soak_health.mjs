// Parse a soak log and report stability trends.
// Usage: node tools/soak_health.mjs /root/soak24.log
import fs from 'node:fs';

const file = process.argv[2] || '/root/soak24.log';
const text = fs.readFileSync(file, 'utf8');
const rows = [];
let start = '', end = '', died = false;
for (const line of text.split('\n')) {
  if (line.startsWith('SOAK_START')) start = line.replace('SOAK_START ', '');
  else if (line.startsWith('SOAK_END')) end = line.replace('SOAK_END ', '');
  else if (line.includes('SERVER_DIED')) died = true;
  else if (line.startsWith('SOAK t=')) {
    const m = line.match(/t=(\d+)m rss_kb=(\d+) cpu_ticks=(\d+) fds=(\d+) "streams":(\d+)/);
    if (m) rows.push({t: +m[1], rss: +m[2], cpu: +m[3], fds: +m[4], streams: +m[5]});
  }
}
if (rows.length < 2) {
  console.log(JSON.stringify({ok: false, error: 'not enough samples', samples: rows.length}));
  process.exit(0);
}
const first = rows[0];
const last = rows.at(-1);
const steady = rows.filter(r => r.fds > 500);
const base = steady[0] || first;
const rss = steady.map(r => r.rss);
const fds = steady.map(r => r.fds);
const streams = rows.map(r => r.streams);
const rssGrowthPct = base.rss ? ((last.rss - base.rss) / base.rss) * 100 : 0;
const fdGrowthPct = base.fds ? ((last.fds - base.fds) / base.fds) * 100 : 0;
const minStreams = Math.min(...streams);
const tail = steady.slice(-Math.max(5, Math.floor(steady.length / 4)));
const tailRange = Math.max(...tail.map(r => r.rss)) - Math.min(...tail.map(r => r.rss));
const plateau = last.rss > 0 && tailRange / last.rss < 0.1;
const inProgress = !end;
const ok = !died && (rssGrowthPct < 25 || plateau) && fdGrowthPct < 25 && minStreams > 0;
console.log(JSON.stringify({
  ok,
  samples: rows.length,
  hours: +(last.t / 60).toFixed(2),
  start,
  end: end || null,
  died,
  in_progress: inProgress,
  plateau,
  rss_mb: {first: Math.round(first.rss / 1024), last: Math.round(last.rss / 1024), max: Math.round(Math.max(...rss) / 1024), growth_pct: +rssGrowthPct.toFixed(2)},
  fds: {first: first.fds, last: last.fds, max: Math.max(...fds), growth_pct: +fdGrowthPct.toFixed(2)},
  streams: {first: first.streams, last: last.streams, min: minStreams},
  cpu_ticks: {first: first.cpu, last: last.cpu, delta: last.cpu - first.cpu},
}, null, 2));
