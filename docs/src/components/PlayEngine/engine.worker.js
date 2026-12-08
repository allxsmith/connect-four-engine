/* eslint-env worker */
// Runs the engine (Rust compiled to WebAssembly) off the page's main thread,
// so the board stays responsive while it searches.
//
// Messages in: { id, cmd } with a text command (see web/src/lib.rs).
// Messages out: { id, result } with the parsed JSON answer, or { id, error }.
//
// Pondering: { ponder: 'SIZE RULE ACTIONS...' } (no id, no answer) starts
// thinking on the player's time, in short `ponder` slices with the event
// loop free in between, until the next command or { ponder: null }. The
// engine's next `think` starts from what pondering found.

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

const SLICE_MS = 250;
const PONDER_CAP_MS = 5 * 60 * 1000;
let pondering = null; // { game, until }
let ponderLoop = null;

async function ponder() {
  while (pondering) {
    await new Promise((r) => setTimeout(r, 0)); // let commands in
    const p = pondering;
    if (!p || performance.now() > p.until) break;
    try {
      const x = await load();
      if (pondering !== p) continue;
      const [size, rule, ...actions] = p.game.split(' ');
      const res = JSON.parse(
        call(x, ['ponder', size, rule, SLICE_MS, ...actions].join(' '))
      );
      if (!res.ok || !res.pondering || res.solved) break;
    } catch {
      break;
    }
  }
  pondering = null;
  ponderLoop = null;
}

self.onmessage = async (event) => {
  if ('ponder' in event.data) {
    const game = event.data.ponder;
    pondering =
      typeof game === 'string' && game
        ? { game, until: performance.now() + PONDER_CAP_MS }
        : null;
    if (pondering && !ponderLoop) ponderLoop = ponder();
    return;
  }
  pondering = null; // a command: the engine's own turn, or the board changed
  const { id, cmd } = event.data;
  try {
    const x = await load();
    self.postMessage({ id, result: JSON.parse(call(x, cmd)) });
  } catch (err) {
    self.postMessage({ id, error: String(err?.message || err) });
  }
};
