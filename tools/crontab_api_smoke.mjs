const base = process.argv[2] || 'http://127.0.0.1:18080';
const plan = '1'.repeat(168);
async function post(path, body) {
  const r = await fetch(base + path, {
    method: 'POST',
    headers: {'Content-Type': 'application/json'},
    body: JSON.stringify(body),
  });
  const text = await r.text();
  return {status: r.status, text};
}
const add = await post('/plan/api/add', {name: `apifox-smoke-${Date.now()}`, plan});
const id = (JSON.parse(add.text).data || {}).id;
console.log('add', add.status, add.text.slice(0, 100));
const upd = await post(`/plan/api/update/${id}`, {name: `apifox-smoke-u-${Date.now()}`});
console.log('update_path', upd.status, upd.text.slice(0, 100));
const parsed = await fetch(base + '/plan/api/parse/' + plan);
console.log('parse', parsed.status, (await parsed.text()).slice(0, 120));
const batch = await post('/plan/api/batch/add', {plans: [{name: `apifox-batch-${Date.now()}`, plan}]});
console.log('batch_add', batch.status, batch.text.slice(0, 120));
const stream = await post('/planstream/api/batch/add', {
  streams: [{planId: id, streamPath: 'live/smoke', recordType: 'mp4', filePath: '', enable: true}],
});
console.log('stream_batch_add', stream.status, stream.text.slice(0, 120));
const remove = await post(`/plan/api/remove/${id}`, {});
console.log('remove_path', remove.status, remove.text.slice(0, 100));
