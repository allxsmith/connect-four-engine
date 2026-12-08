// Thinking on the opponent's time (pondering) for the service worker.
//
// The engine (WebAssembly) has no threads, so the worker ponders in short
// slices: each slice is one `ponder` command of `sliceMs` milliseconds, and
// between slices the worker's event loop runs, so a real command (the
// engine's own move) waits for one slice at most. Slices on the same
// position continue one another in the engine's table, and the next `think`
// or `clock` command starts from what they found.
//
// The content script starts pondering only while the helper is on at that
// table and it is the opponent's turn; any engine command, a `ponder-stop`
// message or the time cap ends it.

/** The game part of a ponder command: `SIZE RULE ACTIONS...`. */
const GAME = /^\d{1,2}x\d{1,2} (none|pie|swap)( (\d{1,2}|swap|keep))*$/;

export function validPonderGame(game) {
  return typeof game === 'string' && game.length < 1000 && GAME.test(game);
}

/**
 * @param {() => Promise<{run(cmd: string): any}>} getEngine
 * @param {object} [opts]
 * @param {number} [opts.sliceMs] length of one slice
 * @param {number} [opts.maxMs] the longest one position is pondered
 * @param {() => void} [opts.keepAlive] called every `keepAliveMs` while
 *   pondering (the worker calls an extension API, which keeps it running)
 * @param {number} [opts.keepAliveMs]
 * @param {() => number} [opts.now]
 * @param {() => Promise<void>} [opts.pause] lets other events run between slices
 */
export function createPonderer(getEngine, opts = {}) {
  const sliceMs = opts.sliceMs ?? 250;
  const maxMs = opts.maxMs ?? 5 * 60 * 1000;
  const keepAliveMs = opts.keepAliveMs ?? 20000;
  const now = opts.now ?? (() => Date.now());
  const pause = opts.pause ?? (() => new Promise((r) => setTimeout(r, 0)));
  const keepAlive = opts.keepAlive ?? (() => {});

  let target = null; // {game, until}
  let loop = null;
  const stats = { slices: 0, depth: 0, game: null };

  async function run() {
    let lastPing = now();
    while (target) {
      await pause();
      const t = target;
      if (!t) break;
      if (now() >= t.until) {
        target = null;
        break;
      }
      let res;
      try {
        const engine = await getEngine();
        if (target !== t) continue; // stopped or moved on meanwhile
        res = engine.run(ponderCmd(t.game, sliceMs));
      } catch (err) {
        target = null;
        break;
      }
      stats.slices++;
      if (!res || !res.ok || !res.pondering || res.solved) {
        // Nothing to ponder, the game is over, or the position is solved.
        if (target === t) target = null;
        break;
      }
      stats.depth = res.depth;
      if (now() - lastPing >= keepAliveMs) {
        lastPing = now();
        keepAlive();
      }
    }
    loop = null;
  }

  return {
    /** Ponder `game` (`SIZE RULE ACTIONS...`, opponent to move). */
    start(game) {
      if (!validPonderGame(game)) return false;
      if (target && target.game === game) return true; // already on it
      target = { game, until: now() + maxMs };
      stats.game = game;
      stats.slices = 0;
      stats.depth = 0;
      if (!loop) loop = run();
      return true;
    },
    stop() {
      target = null;
    },
    get active() {
      return !!target;
    },
    get stats() {
      return { ...stats, active: !!target };
    },
    /** Resolves when the current loop has ended (for tests). */
    idle() {
      return loop || Promise.resolve();
    },
  };
}

/** `SIZE RULE ACTIONS...` -> `ponder SIZE RULE MS ACTIONS...`. */
export function ponderCmd(game, ms) {
  const [size, rule, ...actions] = game.split(' ');
  return ['ponder', size, rule, String(Math.round(ms)), ...actions].join(' ');
}
