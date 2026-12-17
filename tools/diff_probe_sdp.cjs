const fs = require('fs');
const raw = fs.readFileSync('/root/whipfirst_result.txt', 'utf8');
const m = raw.match(/E2E_RESULT (\{.*\})/s);
const j = JSON.parse(m[1]);
for (const s of j.steps) {
  console.log('=== ' + s.step + ' status=' + s.status + ' respMs=' + s.respMs + ' totalMs=' + s.totalMs + ' state=' + s.state + ' ===');
  if (!s.sdp) continue;
  const lines = s.sdp.split(/\r?\n/);
  const keep = lines.filter((l) => /^(m=|a=(setup|ice-|rtcp-mux|rtcp-rsize|bundle-only|mid|send|recv|inactive|rtpmap|fmtp|candidate|extmap|fingerprint|group|msid|ssrc|rtcp-fb|fmtp|sctp|max-message|ice-lite|end-of-candidates))/i.test(l) || l.startsWith('c='));
  console.log(keep.join('\n'));
}
