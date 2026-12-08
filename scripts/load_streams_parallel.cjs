#!/usr/bin/env node
// Bulk-create N debug streams, then open N viewers with bounded concurrency.
// Usage: node scripts/load_streams_parallel.cjs <count> [host:port] [concurrency]
const http = require("http");
const net = require("net");

const count = Number(process.argv[2] || 1000);
const target = process.argv[3] || "127.0.0.1:8180";
const concurrency = Number(process.argv[4] || 500);
const localIps = (process.argv[5] || "127.0.0.1").split(",");
const [host, portText] = target.split(":");
const port = Number(portText || 8180);

function get(path) {
  return new Promise((resolve) => {
    const req = http.get({ host, port, path, agent: false }, (res) => {
      let body = "";
      res.on("data", (c) => (body += c));
      res.on("end", () => resolve(body));
    });
    req.on("error", () => resolve(""));
  });
}

let ok = 0;
let failed = 0;

function viewer(i) {
  return new Promise((resolve) => {
    const s = net.connect({ host, port, localAddress: localIps[i % localIps.length] });
    let buf = "";
    let counted = false;
    const finish = () => {
      if (!counted) failed += 1;
      s.destroy();
      resolve();
    };
    const timer = setTimeout(finish, 20000);
    s.on("connect", () => {
      s.write(`GET /flv/live/s${i}.flv HTTP/1.1\r\nHost: ${host}\r\nConnection: close\r\n\r\n`);
    });
    s.on("data", (c) => {
      buf += c.toString("latin1");
      if (!counted && buf.includes("200")) {
        counted = true;
        ok += 1;
        clearTimeout(timer);
        s.destroy();
        resolve();
      }
    });
    s.on("error", finish);
  });
}

(async () => {
  const start = Date.now();
  const body = await get(`/api/debug/streams?prefix=live/s&from=0&to=${count}`);
  const created = Date.now();
  let next = 0;
  async function worker() {
    while (next < count) {
      const i = next++;
      await viewer(i);
    }
  }
  await Promise.all(Array.from({ length: Math.min(concurrency, count) }, worker));
  console.log(
    `streams=${count} created_ms=${created - start} viewers_ok=${ok} failed=${failed} elapsed_s=${(
      (Date.now() - start) / 1000
    ).toFixed(2)} create=${body.trim()}`
  );
})();
