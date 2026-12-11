// Poll a headless Chromium page over CDP until the E2E result is done.
const DEADLINE = Date.now() + 70000;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function getPage() {
  for (;;) {
    try {
      const targets = await (await fetch('http://127.0.0.1:9222/json')).json();
      const page = targets.find((t) => t.type === 'page');
      if (page) return page;
    } catch {}
    if (Date.now() > DEADLINE) throw new Error('no page');
    await sleep(300);
  }
}

const page = await getPage();
const ws = new WebSocket(page.webSocketDebuggerUrl);
let nextId = 1;
const pending = new Map();
ws.onmessage = (ev) => {
  const msg = JSON.parse(ev.data);
  if (msg.method && (msg.method.includes('webSocket') || msg.method === 'Network.loadingFailed' || msg.method === 'Runtime.exceptionThrown')) {
    console.log('CDP_EVENT', msg.method, JSON.stringify(msg.params).slice(0, 500));
  }
  if (msg.id && pending.has(msg.id)) {
    pending.get(msg.id)(msg);
    pending.delete(msg.id);
  }
};
await new Promise((resolve, reject) => {
  ws.onopen = resolve;
  ws.onerror = reject;
});
function send(method, params = {}) {
  const id = nextId++;
  ws.send(JSON.stringify({id, method, params}));
  return new Promise((resolve) => pending.set(id, resolve));
}
await send('Runtime.enable');
await send('Network.enable');
await send('Page.enable');
await send('Page.reload', {ignoreCache: true});
await sleep(1000);
let latest = '{}';
for (;;) {
  const r = await send('Runtime.evaluate', {
    expression: "document.getElementById('out').textContent",
    returnByValue: true,
  });
  if (r.result?.result?.value) latest = r.result.result.value;
  const body = latest.replace(/^E2E_RESULT /, '');
  if (body.includes('"done":true')) break;
  if (Date.now() > DEADLINE) break;
  await sleep(500);
}
console.log(latest);
process.exit(0);
