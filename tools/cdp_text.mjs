// Print #out text from the current Chromium page (short CDP helper).
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let page;
for (let i = 0; i < 40; i++) {
  try {
    const t = await (await fetch('http://127.0.0.1:9222/json')).json();
    page = t.find((x) => x.type === 'page');
    if (page) break;
  } catch {}
  await sleep(250);
}
if (!page) { console.log('NO_PAGE'); process.exit(1); }
const ws = new WebSocket(page.webSocketDebuggerUrl);
let id = 1; const pending = new Map();
ws.onmessage = (e) => { const m = JSON.parse(e.data); if (m.id && pending.has(m.id)) { pending.get(m.id)(m); pending.delete(m.id); } };
await new Promise((res, rej) => { ws.onopen = res; ws.onerror = rej; });
const send = (method, params = {}) => { const i = id++; ws.send(JSON.stringify({ id: i, method, params })); return new Promise((r) => pending.set(i, r)); };
await sleep(Number(process.argv[2] || 500));
const r = await send('Runtime.evaluate', { expression: "(document.getElementById('out')||{}).textContent", returnByValue: true });
console.log(r.result?.result?.value);
process.exit(0);
