// Runs the engine's build for several threads (web/src/lib.rs compiled for
// wasm32-wasip1-threads) in a browser or in Node: the WASI functions the
// module imports, one shared memory, and a pool of workers that run its
// threads. Used by the play page's engine worker, the extension's engine
// worker and the tests, so it touches nothing but WebAssembly, Atomics and
// the worker it is given.
//
// The module is a "reactor": it has no main function. The worker that loads
// it is the engine's main thread and runs the commands (`c4_run`); the search
// starts its helper threads with WASI's `thread-spawn`, which hands each one
// to a pool worker (`runPoolWorker`). Pool workers are started up front and
// wait on shared memory, so starting a thread never needs anyone's event
// loop: the engine's main thread is busy in a search when it asks for one.

/** WebAssembly pages (64 KB) the shared memory starts and may grow to. */
export const INITIAL_PAGES = 1024; // 64 MB
export const MAXIMUM_PAGES = 8192; // 512 MB; the module's own limit

// Each pool slot is four Int32s in a SharedArrayBuffer: state, thread id,
// start argument, unused. States:
const IDLE = 0; // waiting for a thread
const CLAIMED = 1; // being handed one (id and argument not written yet)
const READY = 2; // id and argument written: run it
const STOP = 3; // shut down
const SLOT = 4;

const ERRNO_SUCCESS = 0;
const ERRNO_BADF = 8;
const ERRNO_INVAL = 28;
const ERRNO_AGAIN = 6;

/** The most threads a browser engine uses: lazy SMP gains little beyond. */
export const MAX_THREADS = 8;

/** How many threads to search on here: the cores, up to MAX_THREADS. */
export function threadCount() {
  const cores = globalThis.navigator?.hardwareConcurrency || 1;
  return Math.max(1, Math.min(cores, MAX_THREADS));
}

/**
 * Give a browser pool worker (pool.worker.js, just started) the `ready`
 * promise loadThreadedEngine waits for: it resolves once the worker has
 * loaded the module. The caller starts the worker itself, so that bundlers
 * see `new Worker(new URL(...))` and bundle the worker's file.
 */
export function poolWorker(w) {
  w.ready = new Promise((resolve, reject) => {
    w.onmessage = ({ data }) => {
      if (data === 'ready') resolve();
      else if (data?.error) reject(new Error(data.error));
    };
    w.onerror = (e) => {
      e.preventDefault?.();
      reject(new Error(e.message || 'engine thread failed to start'));
    };
  });
  return w;
}

/** True where this build can run: shared memory, Atomics, threads. */
export function threadsSupported() {
  if (
    typeof SharedArrayBuffer === 'undefined' ||
    typeof Atomics === 'undefined'
  )
    return false;
  // Pages must be cross-origin isolated to share memory with workers.
  if (globalThis.crossOriginIsolated === false) return false;
  try {
    const m = new WebAssembly.Memory({ initial: 1, maximum: 1, shared: true });
    return m.buffer instanceof SharedArrayBuffer;
  } catch {
    return false;
  }
}

/** A millisecond clock shared by every worker (one time origin). */
function nowMs() {
  return performance.timeOrigin + performance.now();
}

/**
 * The WASI functions the module imports. `spawn(arg)` starts a thread and
 * returns its id (above 0) or a negative error.
 */
function imports(memory, spawn) {
  const view = () => new DataView(memory.buffer);
  const bytes = () => new Uint8Array(memory.buffer);
  return {
    env: { memory },
    wasi: { 'thread-spawn': (arg) => spawn(arg) },
    wasi_snapshot_preview1: {
      random_get(ptr, len) {
        // getRandomValues refuses views of shared memory: fill a copy.
        const tmp = new Uint8Array(len);
        for (let i = 0; i < len; i += 65536)
          crypto.getRandomValues(tmp.subarray(i, Math.min(len, i + 65536)));
        bytes().set(tmp, ptr);
        return ERRNO_SUCCESS;
      },
      environ_sizes_get(countPtr, sizePtr) {
        const v = view();
        v.setUint32(countPtr, 0, true);
        v.setUint32(sizePtr, 0, true);
        return ERRNO_SUCCESS;
      },
      environ_get() {
        return ERRNO_SUCCESS;
      },
      clock_time_get(id, _precision, timePtr) {
        // 0 is the wall clock, 1 the monotonic one; both in nanoseconds.
        let ns;
        if (id === 0) ns = BigInt(Date.now()) * 1000000n;
        else if (id === 1) ns = BigInt(Math.round(nowMs() * 1e6));
        else return ERRNO_INVAL;
        view().setBigUint64(timePtr, ns, true);
        return ERRNO_SUCCESS;
      },
      fd_write(fd, iovs, iovsLen, writtenPtr) {
        if (fd !== 1 && fd !== 2) return ERRNO_BADF;
        const v = view();
        const parts = [];
        let total = 0;
        for (let i = 0; i < iovsLen; i++) {
          const ptr = v.getUint32(iovs + i * 8, true);
          const len = v.getUint32(iovs + i * 8 + 4, true);
          parts.push(bytes().slice(ptr, ptr + len));
          total += len;
        }
        const text = new TextDecoder().decode(
          parts.length === 1 ? parts[0] : concat(parts, total)
        );
        (fd === 2 ? console.warn : console.log)(text.replace(/\n$/, ''));
        v.setUint32(writtenPtr, total, true);
        return ERRNO_SUCCESS;
      },
      proc_exit(code) {
        throw new Error(`engine exited (${code})`);
      },
      sched_yield() {
        return ERRNO_SUCCESS;
      },
    },
  };
}

function concat(parts, total) {
  const out = new Uint8Array(total);
  let at = 0;
  for (const p of parts) {
    out.set(p, at);
    at += p.length;
  }
  return out;
}

/**
 * Load the engine on this worker with `poolSize` helper threads.
 *
 * @param {WebAssembly.Module} module the compiled c4web-threads.wasm
 * @param {number} poolSize helper threads (cores minus one); twice as many
 *   pool workers are started
 * @param {(index: number) => {postMessage: Function, terminate: Function,
 *   ready: Promise<void>}} startWorker starts pool worker `index` and
 *   resolves `ready` once it has loaded the module (see runPoolWorker)
 * @returns {Promise<{run(cmd: string): object, threads: number, close(): void}>}
 */
export async function loadThreadedEngine(module, poolSize, startWorker) {
  const memory = new WebAssembly.Memory({
    initial: INITIAL_PAGES,
    maximum: MAXIMUM_PAGES,
    shared: true,
  });
  // Two pool workers for each helper thread: see spawn.
  const slots = poolSize * 2;
  const ctl = new Int32Array(
    new SharedArrayBuffer(Math.max(1, slots) * SLOT * 4)
  );
  let nextTid = 1;

  function spawn(arg) {
    // Never wait here. The module calls this holding its thread-list lock,
    // and a helper from the last search needs that lock to finish and free
    // its slot: waiting could only time out. There are two slots for each
    // helper, so one is free while the last search's helpers wind down; if
    // none is, the search goes on without this helper.
    for (let i = 0; i < slots; i++) {
      const at = i * SLOT;
      if (Atomics.compareExchange(ctl, at, IDLE, CLAIMED) !== IDLE) continue;
      const tid = nextTid++;
      if (nextTid > 0x1fffffff) nextTid = 1;
      Atomics.store(ctl, at + 1, tid);
      Atomics.store(ctl, at + 2, arg);
      Atomics.store(ctl, at, READY);
      Atomics.notify(ctl, at);
      return tid;
    }
    return -ERRNO_AGAIN;
  }

  const { exports } = await WebAssembly.instantiate(
    module,
    imports(memory, spawn)
  );
  if (exports._initialize) exports._initialize();

  const workers = [];
  for (let i = 0; i < slots; i++) {
    const w = startWorker(i);
    w.postMessage({ type: 'c4-pool', module, memory, ctl, index: i });
    workers.push(w);
  }
  try {
    let timer;
    await Promise.race([
      Promise.all(workers.map((w) => w.ready)),
      new Promise((_, reject) => {
        timer = setTimeout(
          () => reject(new Error('engine threads did not start')),
          20000
        );
      }),
    ]).finally(() => clearTimeout(timer));
  } catch (err) {
    for (const w of workers) w.terminate();
    throw err;
  }

  const encoder = new TextEncoder();
  const decoder = new TextDecoder();
  return {
    threads: poolSize + 1,
    run(cmd) {
      const input = encoder.encode(cmd);
      const ptr = exports.c4_input(input.length);
      // A fresh view after every call: memory may have grown.
      new Uint8Array(memory.buffer).set(input, ptr);
      const len = exports.c4_run(input.length);
      const out = exports.c4_output();
      // TextDecoder refuses views of shared memory: decode a copy.
      return JSON.parse(
        decoder.decode(new Uint8Array(memory.buffer).slice(out, out + len))
      );
    },
    close() {
      for (let i = 0; i < slots; i++) {
        Atomics.store(ctl, i * SLOT, STOP);
        Atomics.notify(ctl, i * SLOT);
      }
      for (const w of workers) w.terminate();
    },
  };
}

/**
 * The pool worker's side: given the message loadThreadedEngine posts, load
 * the module on this worker, call `ready()`, then run each thread the engine
 * starts, until told to stop. Blocks the worker (it does nothing else).
 */
export async function runPoolWorker({ module, memory, ctl, index }, ready) {
  const noSpawn = () => -ERRNO_AGAIN; // helpers start no threads of their own
  const { exports } = await WebAssembly.instantiate(
    module,
    imports(memory, noSpawn)
  );
  ready();
  const at = index * SLOT;
  for (;;) {
    const state = Atomics.load(ctl, at);
    if (state === STOP) return;
    if (state !== READY) {
      Atomics.wait(ctl, at, state);
      continue;
    }
    const tid = Atomics.load(ctl, at + 1);
    const arg = Atomics.load(ctl, at + 2);
    try {
      exports.wasi_thread_start(tid, arg);
    } catch (err) {
      console.error('engine thread failed:', err);
    }
    Atomics.store(ctl, at, IDLE);
    Atomics.notify(ctl, at);
  }
}
