// The engine (Rust compiled to WebAssembly, web/src/lib.rs) behind a small
// interface: give it the module's bytes, get back `run(cmd)` returning the
// parsed JSON answer. Used by the extension's service worker and by the
// Node tests, so it touches nothing but WebAssembly.

const encoder = new TextEncoder();
const decoder = new TextDecoder();

/**
 * @param {BufferSource} bytes the c4web.wasm module
 * @param {() => number} [now] a millisecond clock for the engine's time limit
 */
export async function loadEngine(bytes, now = () => performance.now()) {
  const { instance } = await WebAssembly.instantiate(bytes, {
    env: { c4_now_ms: now },
  });
  const x = instance.exports;
  return {
    run(cmd) {
      const input = encoder.encode(cmd);
      const ptr = x.c4_input(input.length);
      // A fresh view after every call: memory may have grown.
      new Uint8Array(x.memory.buffer, ptr, input.length).set(input);
      const len = x.c4_run(input.length);
      const text = decoder.decode(
        new Uint8Array(x.memory.buffer, x.c4_output(), len)
      );
      return JSON.parse(text);
    },
  };
}
