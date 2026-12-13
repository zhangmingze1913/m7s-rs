// Summarize dependency licenses from `cargo metadata` output.
// Usage:
//   cargo metadata --offline --format-version 1 > metadata.json
//   node tools/license_audit.mjs metadata.json
import fs from 'node:fs';

const file = process.argv[2] || 'metadata.json';
const data = JSON.parse(fs.readFileSync(file, 'utf8'));
const counts = new Map();
let total = 0;
const missing = [];
const copyleft = [];
for (const pkg of data.packages) {
  if (!pkg.source || !pkg.source.includes('crates.io')) continue;
  total++;
  const lic = pkg.license || 'UNKNOWN';
  counts.set(lic, (counts.get(lic) || 0) + 1);
  if (!pkg.license) missing.push(`${pkg.name}@${pkg.version}`);
  if (/\b(AGPL|GPL|SSPL)\b/.test(lic)) copyleft.push(`${pkg.name}: ${lic}`);
}
const rows = [...counts.entries()].sort((a, b) => b[1] - a[1]);
console.log(`crates.io packages: ${total}`);
for (const [lic, n] of rows) console.log(`${n}\t${lic}`);
console.log(`missing license: ${missing.length}`);
if (missing.length) console.log(missing.join('\n'));
console.log(`copyleft-only candidates: ${copyleft.length}`);
if (copyleft.length) console.log(copyleft.join('\n'));
