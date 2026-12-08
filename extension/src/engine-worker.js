/* eslint-env worker */
// The engine's worker in the offscreen document (offscreen.js): the main
// thread of the engine's build for several threads, which starts one pool
// worker per extra core, up to eight (wasi-threads.js and pool.worker.js,
// copied from web/js/ by scripts/build.mjs). Where shared memory isn't
// available, or that fails, it runs the single-threaded build instead.
//
// Messages in: {id, cmd}. Messages out: {id, result} or {id, error}.
import {
  loadThreadedEngine,
  poolWorker,
  threadCount,
  threadsSupported,
} from './wasi-threads.js';
import { loadEngine } from './engine.js';

const wasmUrl = new URL('../engine/c4web.wasm', import.meta.url);
const threadsWasmUrl = new URL('../engine/c4web-threads.wasm', import.meta.url);

async function bytes(url) {
  const res = await fetch(url);
  if (!res.ok)
    throw new Error(
      `engine missing (${res.status}): build the extension first`
    );
  return res.arrayBuffer();
}

async function loadThreaded() {
  const n = threadCount();
  const module = await WebAssembly.compile(await bytes(threadsWasmUrl));
  const engine = await loadThreadedEngine(module, n - 1, () =>
    poolWorker(
      new Worker(new URL('./pool.worker.js', import.meta.url), {
        type: 'module',
      })
    )
  );
  engine.run(`threads ${n}`);
  return engine;
}

let ready;
function load() {
  if (!ready) {
    ready = (async () => {
      if (threadsSupported() && threadCount() > 1) {
        try {
          return await loadThreaded();
        } catch (err) {
          console.warn('engine: searching on one thread:', err?.message || err);
        }
      }
      return loadEngine(await bytes(wasmUrl));
    })();
    ready.catch(() => {
      ready = undefined;
    });
  }
  return ready;
}

self.onmessage = async ({ data }) => {
  const { id, cmd } = data;
  try {
    const engine = await load();
    self.postMessage({ id, result: engine.run(cmd) });
  } catch (err) {
    self.postMessage({ id, error: String(err?.message || err) });
  }
};
