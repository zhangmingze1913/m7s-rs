const url = process.argv[2];
const seconds = Number(process.argv[3] || 15);
const ac = new AbortController();
let tags = 0;
let firstVideo = null;
let key = 0;
let audio = 0;
let media = 0;
let res = null;
let sniffed = '';
const timer = setTimeout(() => ac.abort(), seconds * 1000);
try {
  res = await fetch(url, {signal: ac.signal});
  const reader = res.body.getReader();
  let buf = Buffer.alloc(0);
  let header = false;
  const start = Date.now();
  while (true) {
    const {value, done} = await reader.read();
    if (done) break;
    buf = Buffer.concat([buf, Buffer.from(value)]);
    if (!sniffed && buf.length) sniffed = buf.subarray(0, Math.min(20, buf.length)).toString('latin1');
    if (!header && buf.length >= 13) {
      header = buf.subarray(0, 3).toString() === 'FLV';
      buf = buf.subarray(13);
    }
    while (header && buf.length >= 11) {
      const type = buf[0];
      const size = buf.readUIntBE(1, 3);
      if (buf.length < 11 + size + 4) break;
      const data = buf.subarray(11, 11 + size);
      tags++;
      if (type === 9) {
        media++;
        const frameType = data.length ? data[0] >> 4 : -1;
        if (firstVideo === null) firstVideo = frameType;
        if (frameType === 1 && data.length > 1 && data[1] === 1) key++;
      } else if (type === 8) {
        audio++;
      }
      buf = buf.subarray(11 + size + 4);
    }
    if (Date.now() - start > seconds * 1000) break;
  }
} catch (e) {
  // Abort is expected at the deadline; stats below still matter.
} finally {
  clearTimeout(timer);
}
console.log(JSON.stringify({status: res ? res.status : null, sniffed, tags, video: media, audio, keyframes: key, firstVideoFrameType: firstVideo}));
