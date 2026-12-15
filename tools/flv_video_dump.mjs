// Dump first video FLV tags for debugging (timestamp, frame type, payload head).
// Usage: node tools/flv_video_dump.mjs http://127.0.0.1:18080/flv/live/x.flv 2
const url = process.argv[2];
const seconds = Number(process.argv[3] || 2);
const ac = new AbortController();
setTimeout(() => ac.abort(), seconds * 1000);
const res = await fetch(url, {signal: ac.signal});
const reader = res.body.getReader();
let buf = Buffer.alloc(0);
let header = false;
let n = 0;
while (n < 25) {
  const {value, done} = await reader.read();
  if (done) break;
  buf = Buffer.concat([buf, Buffer.from(value)]);
  if (!header && buf.length >= 13) {
    buf = buf.subarray(13);
    header = true;
  }
  while (header && buf.length >= 11) {
    const type = buf[0];
    const size = buf.readUIntBE(1, 3);
    if (buf.length < 11 + size + 4) break;
    const ts = buf.readUIntBE(4, 3) | (buf[7] << 24);
    const data = buf.subarray(11, 11 + size);
    if (type === 9) {
      const frameType = data[0] >> 4;
      const avc = data[1];
      let nals = [];
      if (avc === 1) {
        let p = 5;
        while (p + 4 <= data.length && nals.length < 8) {
          const len = data.readUInt32BE(p);
          p += 4;
          if (len === 0 || p + len > data.length) break;
          nals.push(`${data[p] & 0x1f}:${len}`);
          p += len;
        }
      }
      console.log(JSON.stringify({n, ts, size, frameType, avc, nals}));
      n++;
    }
    buf = buf.subarray(11 + size + 4);
  }
}
