/* eslint-env worker */
// Runs the engine (Rust compiled to WebAssembly) off the page's main thread,
// so the board stays responsive while it searches.
//
// Messages in: { id, cmd } with a text command (see web/src/lib.rs).
// Messages out: { id, result } with the parsed JSON answer, or { id, error }.
//
// Where the page is cross-origin isolated (the site sends the headers, see
// docs/static/_headers) the engine searches on every core, up to eight: this
// worker is its main thread and starts one pool worker per extra core
// (web/js/wasi-threads.js, copied next to the modules by
// docs/scripts/build-wasm.mjs). Anywhere else, or if that fails, it plays
// the single-threaded build as before.
import {
  loadThreadedEngine,
  poolWorker,
  threadCount,
  threadsSupported,
} from './wasm/wasi-threads.js';

// webpack emits the modules as hashed assets and gives back their addresses.
const wasmUrl = new URL('./wasm/c4web.wasm', import.meta.url);
const threadsWasmUrl = new URL('./wasm/c4web-threads.wasm', import.meta.url);

const imports = {
  // The engine's clock, for its time limit (engine/src/time.rs).
  env: { c4_now_ms: () => performance.now() },
};

async function compile(url) {
  try {
    return await WebAssembly.compileStreaming(fetch(url));
  } catch {
    // A server that does not send application/wasm: compile from bytes.
    const res = await fetch(url);
    if (!res.ok) throw new Error(`engine download failed: ${res.status}`);
    return WebAssembly.compile(await res.arrayBuffer());
  }
}

const encoder = new TextEncoder();
const decoder = new TextDecoder();

async function loadSingle() {
  const instance = await WebAssembly.instantiate(
    await compile(wasmUrl),
    imports
  );
  const x = instance.exports;
  return {
    threads: 1,
    run(cmd) {
      const bytes = encoder.encode(cmd);
      const ptr = x.c4_input(bytes.length);
      // Take a fresh view after every call: memory may have grown.
      new Uint8Array(x.memory.buffer, ptr, bytes.length).set(bytes);
      const len = x.c4_run(bytes.length);
      return JSON.parse(
        decoder.decode(new Uint8Array(x.memory.buffer, x.c4_output(), len))
      );
    },
  };
}

async function loadThreaded() {
  const n = threadCount();
  const engine = await loadThreadedEngine(
    await compile(threadsWasmUrl),
    n - 1,
    () =>
      // webpack bundles the pool worker with what it imports.
      poolWorker(new Worker(new URL('./wasm/pool.worker.js', import.meta.url)))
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
      return loadSingle();
    })();
    ready.catch(() => {
      ready = undefined;
    });
  }
  return ready;
}

self.onmessage = async (event) => {
  const { id, cmd } = event.data;
  try {
    const engine = await load();
    self.postMessage({ id, result: engine.run(cmd) });
  } catch (err) {
    self.postMessage({ id, error: String(err?.message || err) });
  }
};
