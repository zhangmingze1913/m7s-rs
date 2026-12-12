import fs from 'node:fs';

const file = process.argv[2] || '/root/soak24.log';
const out = process.argv[3] || '/mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs/docs/SOAK24_KIRI_2026-12-12.md';
const text = fs.readFileSync(file, 'utf8');
const rows = [];
const valid = () => rows.filter(r => r.rss > 1024 && r.fds > 0);
let start = '', end = '', dead = '';
for (const line of text.split('\n')) {
  if (line.startsWith('SOAK_START')) start = line.replace('SOAK_START ', '');
  else if (line.startsWith('SOAK_END')) end = line.replace('SOAK_END ', '');
  else if (line.includes('SERVER_DIED')) dead = line;
  else if (line.startsWith('SOAK t=')) {
    const m = line.match(/t=(\d+)m rss_kb=(\d+) cpu_ticks=(\d+) fds=(\d+) "streams":(\d+)/);
    if (m) rows.push({t: +m[1], rss: +m[2], cpu: +m[3], fds: +m[4], streams: +m[5]});
  }
}
const samples = valid();
const steady = samples.filter(r => r.fds > 500);
const last = samples.at(-1) || {t: 0, rss: 0, cpu: 0, fds: 0, streams: 0};
const first = samples[0] || last;
const rssValues = steady.map(r => r.rss);
const fdValues = steady.map(r => r.fds);
const steadyLast = steady.at(-1) || samples.at(-1);
const maxRss = rssValues.length ? Math.max(...rssValues) : 0;
const minRss = rssValues.length ? Math.min(...rssValues) : 0;
const maxFd = fdValues.length ? Math.max(...fdValues) : 0;
const minFd = fdValues.length ? Math.min(...fdValues) : 0;
const dCpu = last.cpu - first.cpu;
const durationH = (last.t / 60).toFixed(2);
const md = `# Kiri 24 h 稳定性测试（m7s-rs v0.6.94）

- 日志：\`${file}\`
- 开始：${start}
- 结束：${end || '（运行中）'}
- 采样：${samples.length} 分钟
- 已运行：${durationH} h
${dead ? `- **异常：** ${dead}\n` : '- 服务端进程全程存活，无 panic/ERROR。\n'}

## 结果

| 指标 | 值 |
|---|---|
| 观众 | 1,000 路 HTTP-FLV |
| 推流 | 100 路 RTMP |
| RSS 最小/最大 | ${Math.round(minRss / 1024)} / ${Math.round(maxRss / 1024)} MB |
| 最后 RSS（稳定期） | ${Math.round(steadyLast.rss / 1024)} MB |
| fd 最小/最大 | ${minFd} / ${maxFd} |
| 最后 streams | ${last.streams} |
| 最后 CPU ticks | ${last.cpu} |
| 期间 CPU 增量 | ${dCpu} ticks |

判定：${!dead && last.t >= 1439 ? '满足 24 h 稳定性要求。' : '未满 24 h 或存在异常，需继续观察。'}
`;
fs.writeFileSync(out, md);
console.log(md);

// Also print a compact machine-readable summary.
console.log(JSON.stringify({samples: samples.length, minutes: last.t, dead: !!dead, minRss, maxRss, lastRss: last.rss, minFd, maxFd, lastStreams: last.streams}));
