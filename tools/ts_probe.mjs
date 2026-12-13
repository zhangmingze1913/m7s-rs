// Minimal MPEG-TS probe for an HLS segment: verifies TS sync, PAT/PMT and PES.
// Usage: node tools/ts_probe.mjs http://127.0.0.1:18080/hls/live/chain0/index.m3u8
const playlistUrl = process.argv[2] || 'http://127.0.0.1:18080/hls/live/chain0/index.m3u8';
const res = await fetch(playlistUrl);
if (!res.ok) {
  console.log(JSON.stringify({ok: false, status: res.status, error: 'playlist'}));
  process.exit(0);
}
const text = await res.text();
const segment = text.split('\n').map(s => s.trim()).find(s => s && !s.startsWith('#'));
if (!segment) {
  console.log(JSON.stringify({ok: false, error: 'no segment', playlistBytes: text.length}));
  process.exit(0);
}
const segUrl = new URL(segment, playlistUrl).toString();
const seg = await fetch(segUrl);
const buf = Buffer.from(await seg.arrayBuffer());
let sync = 0, bad = 0, pat = 0, pmt = 0, pes = 0, video = 0, audio = 0;
let videoPid = -1, audioPid = -1;
const startCodes = [];
for (let i = 0; i + 188 <= buf.length; i += 188) {
  if (buf[i] !== 0x47) { bad++; continue; }
  sync++;
  const pusi = (buf[i + 1] & 0x40) !== 0;
  const pid = ((buf[i + 1] & 0x1f) << 8) | buf[i + 2];
  if (pid === 0x0000) pat++;
  if (pid === 0x1000 || pid === 0x0010) pmt++;
  if (pusi) {
    const payload = i + 4 + ((buf[i + 3] & 0x20) ? 1 + buf[i + 4] : 0);
    if (payload + 4 <= i + 188 && buf[payload] === 0 && buf[payload + 1] === 0 && buf[payload + 2] === 1) {
      pes++;
      if (videoPid < 0) videoPid = pid;
      if (pid === videoPid) video++;
      else audio++, audioPid = pid;
    }
  }
}
// Scan the whole segment (not just PES headers) for Annex-B NAL start codes.
for (let i = 0; i + 4 < buf.length; i++) {
  if (buf[i] === 0 && buf[i + 1] === 0 && buf[i + 2] === 1) {
    startCodes.push(buf[i + 3]);
    if (startCodes.length >= 8) break;
  }
}
console.log(JSON.stringify({
  ok: sync > 0 && bad === 0 && pmt > 0 && pes > 0 && video > 0,
  status: seg.status,
  bytes: buf.length,
  tsPackets: sync,
  syncErrors: bad,
  pat,
  pmt,
  pes,
  videoPes: video,
  audioPes: audio,
  nalTypes: startCodes.slice(0, 8),
  segment,
}));
