// Poll a headless Chromium page over CDP until the adapter E2E result is done.
const DEADLINE = Date.now() + 80000;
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
  if (msg.method === 'Runtime.exceptionThrown') {
    console.log('CDP_EXCEPTION', JSON.stringify(msg.params).slice(0, 800));
  }
  if (msg.id && pending.has(msg.id)) { pending.get(msg.id)(msg); pending.delete(msg.id); }
};
await new Promise((resolve, reject) => { ws.onopen = resolve; ws.onerror = reject; });
function send(method, params = {}) {
  const id = nextId++;
  ws.send(JSON.stringify({ id, method, params }));
  return new Promise((resolve) => pending.set(id, resolve));
}
await send('Runtime.enable');
await send('Page.enable');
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
// Diagnostic: raw WHEP (no AbortController) timing on the same stream/page.
try {
  const raw = await send('Runtime.evaluate', {
    expression: `(async () => {
      const pc = new RTCPeerConnection();
      pc.addTransceiver('video', { direction: 'recvonly' });
      pc.addTransceiver('audio', { direction: 'recvonly' });
      const offer = await pc.createOffer();
      await pc.setLocalDescription(offer);
      await new Promise((r) => { const t = setTimeout(r, 2500); pc.onicegatheringstatechange = () => { if (pc.iceGatheringState === 'complete') { clearTimeout(t); r(); } }; });
      const t0 = performance.now();
      let out = {};
      try {
        const res = await fetch('/webrtc/whep?app=live&stream=e2e', { method: 'POST', headers: { 'Content-Type': 'application/sdp' }, body: pc.localDescription.sdp });
        out.status = res.status;
        const text = await res.text();
        out.bytes = text.length;
        out.answerCandidates = (text.match(/a=candidate:.*/g) || []).map((s) => s.slice(0, 110));
        out.ms = Math.round(performance.now() - t0);
        if (res.ok) {
          await pc.setRemoteDescription({ type: 'answer', sdp: text });
          await new Promise((r) => { const t = setTimeout(r, 6000); pc.onconnectionstatechange = () => { if (pc.connectionState === 'connected' || pc.connectionState === 'failed') { clearTimeout(t); r(); } }; });
          out.state = pc.connectionState;
        }
      } catch (e) { out.error = String(e); out.ms = Math.round(performance.now() - t0); }
      pc.close();
      return out;
    })()`,
    awaitPromise: true,
    returnByValue: true,
  });
  console.log('RAW_WHEP ' + JSON.stringify(raw.result?.result?.value ?? raw.result));
} catch (e) { console.log('RAW_WHEP_ERROR ' + String(e)); }
process.exit(0);
