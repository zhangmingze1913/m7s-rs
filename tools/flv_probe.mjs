import fs from 'fs';
const b = fs.readFileSync(process.argv[2]);
let o = 9 + 4; let shown = 0; let total = 0;
while (o + 11 <= b.length) {
  const type = b[o]; const size = (b[o + 1] << 16) | (b[o + 2] << 8) | b[o + 3];
  const ts = ((b[o + 4] << 16) | (b[o + 5] << 8) | b[o + 6] | (b[o + 7] << 24)) >>> 0;
  const data = b.subarray(o + 11, o + 11 + size);
  if (type === 8 && shown < 12) { console.log('A ts=' + ts + ' size=' + size + ' head=' + Buffer.from(data.subarray(0, 6)).toString('hex')); shown++; }
  if (type === 9 && shown < 12) { console.log('V ts=' + ts + ' size=' + size + ' head=' + Buffer.from(data.subarray(0, 4)).toString('hex')); shown++; }
  total++; o += 11 + size + 4;
}
console.log('tags', total);
