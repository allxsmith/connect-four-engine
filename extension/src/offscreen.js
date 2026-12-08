// The extension's offscreen document. A service worker can't start web
// workers, and the engine needs several to search on every core, so the
// service worker (background.js) opens this hidden page and passes it the
// engine's commands: {type: 'engine-offscreen', cmd}. The page hands each to
// its engine worker (engine-worker.js) and answers with the engine's JSON.
// The extension's pages are cross-origin isolated (manifest.json), which
// shared memory between workers needs.
const worker = new Worker(new URL('./engine-worker.js', import.meta.url), {
  type: 'module',
});
const pending = new Map();
let nextId = 1;

worker.onmessage = ({ data }) => {
  const reply = pending.get(data.id);
  if (!reply) return;
  pending.delete(data.id);
  reply(data.error ? { ok: false, error: data.error } : data.result);
};
worker.onerror = (e) => {
  e.preventDefault?.();
  for (const reply of pending.values())
    reply({ ok: false, error: e.message || 'the engine stopped' });
  pending.clear();
};

chrome.runtime.onMessage.addListener((msg, _sender, sendResponse) => {
  if (!msg || msg.type !== 'engine-offscreen' || typeof msg.cmd !== 'string')
    return false;
  const id = nextId++;
  pending.set(id, sendResponse);
  worker.postMessage({ id, cmd: msg.cmd });
  return true; // answer later
});
