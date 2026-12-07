/* eslint-env worker */
// Runs the engine (Rust compiled to WebAssembly) off the page's main thread,
// so the board stays responsive while it searches.
//
// Messages in: { id, cmd } with a text command (see web/src/lib.rs).
// Messages out: { id, result } with the parsed JSON answer, or { id, error }.

// webpack emits the module as a hashed asset and gives back its address.
const wasmUrl = new URL('./wasm/c4web.wasm', import.meta.url);

const imports = {
  // The engine's clock, for its time limit (engine/src/time.rs).
  env: { c4_now_ms: () => performance.now() },
};

let ready;

function load() {
  if (!ready) {
    ready = (async () => {
      let instance;
      try {
        ({ instance } = await WebAssembly.instantiateStreaming(
          fetch(wasmUrl),
          imports
        ));
      } catch {
        // A server that does not send application/wasm: compile from bytes.
        const res = await fetch(wasmUrl);
        if (!res.ok) throw new Error(`engine download failed: ${res.status}`);
        ({ instance } = await WebAssembly.instantiate(
          await res.arrayBuffer(),
          imports
        ));
      }
      return instance.exports;
    })();
    ready.catch(() => {
      ready = undefined;
    });
  }
  return ready;
}

const encoder = new TextEncoder();
const decoder = new TextDecoder();

function call(x, cmd) {
  const bytes = encoder.encode(cmd);
  const ptr = x.c4_input(bytes.length);
  // Take a fresh view after every call: memory may have grown.
  new Uint8Array(x.memory.buffer, ptr, bytes.length).set(bytes);
  const len = x.c4_run(bytes.length);
  return decoder.decode(new Uint8Array(x.memory.buffer, x.c4_output(), len));
}

self.onmessage = async (event) => {
  const { id, cmd } = event.data;
  try {
    const x = await load();
    self.postMessage({ id, result: JSON.parse(call(x, cmd)) });
  } catch (err) {
    self.postMessage({ id, error: String(err?.message || err) });
  }
};
