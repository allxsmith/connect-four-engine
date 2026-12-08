// The browser engine on every core against the browser engine on one, in
// Chromium: proves that the build for several threads loads where a page is
// cross-origin isolated, measures how much faster it searches, and plays a
// timed match between the two (web/bench/match.js). Needs both engine builds
// (docs/scripts/build-wasm.mjs builds them) and a Playwright browser.
//
//   node docs/scripts/check-threads.mjs [--pairs 0] [--ms 100] [--size 9x9]
//     [--rule swap] [--random 4] [--seed 7] [--threads N] [--min-speedup 1.5]
//
// Everything is served from this checkout at a made-up address, with the
// headers the site sends (docs/static/_headers); nothing leaves the machine.
// With --pairs 0 (the default, what CI runs) it only checks and measures
// speed; a match prints each 20 games and the result, with a sequential test
// of "at least 0 Elo better" against "10 Elo better" that stops it early.
import { readFile } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { chromium } from 'playwright';

const root = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  '../..'
);
const { values: o } = parseArgs({
  options: {
    pairs: { type: 'string', default: '0' },
    ms: { type: 'string', default: '100' },
    size: { type: 'string', default: '9x9' },
    rule: { type: 'string', default: 'swap' },
    random: { type: 'string', default: '4' },
    seed: { type: 'string', default: '7' },
    threads: { type: 'string', default: '0' },
    'min-speedup': { type: 'string', default: '1.5' },
  },
});

const ORIGIN = 'https://c4-bench.test';
// The made-up site's files: path -> file in this checkout.
const files = {
  '/js/wasi-threads.js': 'web/js/wasi-threads.js',
  '/js/pool.worker.js': 'web/js/pool.worker.js',
  '/js/match.js': 'web/bench/match.js',
  '/js/engine.js': 'extension/src/engine.js',
  '/wasm/c4web.wasm': 'target/wasm32-unknown-unknown/release/c4web.wasm',
  '/wasm/c4web-threads.wasm': 'target/wasm32-wasip1-threads/release/c4web.wasm',
};

// The bench worker: both engines, then the speed test and the match. It
// runs in a worker because the engine's main thread waits on shared memory,
// which a page's main thread may not.
const worker = `
import { loadThreadedEngine, poolWorker, threadCount, threadsSupported } from '/js/wasi-threads.js';
import { loadEngine } from '/js/engine.js';
import { playMatch } from '/js/match.js';

const bytes = async (url) => (await fetch(url)).arrayBuffer();

self.onmessage = async ({ data: o }) => {
  try {
    const supported = threadsSupported();
    const n = o.threads || threadCount();
    const one = await loadEngine(await bytes('/wasm/c4web.wasm'));
    const many = await loadThreadedEngine(
      await WebAssembly.compile(await bytes('/wasm/c4web-threads.wasm')),
      n - 1,
      () => poolWorker(new Worker('/js/pool.worker.js', { type: 'module' }))
    );
    many.run('threads ' + n);
    const version = many.run('version');

    // Speed: the same middlegame positions for a fixed time each.
    const positions = ['5 5 5 5 4 6', '5 4 6 5 5 3 7 4', '5 5 4 6 6 4 3 5 5 6'];
    const speed = [];
    for (const [name, e] of [['one', one], ['many', many]]) {
      let nodes = 0, ms = 0, depth = 0;
      for (const p of positions) {
        e.run('new');
        const r = e.run('analyse 9x9 1000 ' + p);
        nodes += r.nodes; ms += r.ms; depth += r.depth;
      }
      speed.push({ name, nps: Math.round((nodes / ms) * 1000), depth: depth / positions.length });
    }
    self.postMessage({ type: 'ready', supported, isolated: self.crossOriginIsolated,
      cores: navigator.hardwareConcurrency, threads: n, version, speed });

    if (o.pairs > 0) {
      const result = playMatch({
        a: many, b: one, size: o.size, rule: o.rule, ms: o.ms,
        pairs: o.pairs, random: o.random, seed: o.seed,
        onGame: (g) => {
          const games = g.wins + g.losses + g.draws;
          if (games % 20 === 0) self.postMessage({ type: 'progress', ...g, games });
        },
      });
      self.postMessage({ type: 'match', result });
    }
    self.postMessage({ type: 'done' });
  } catch (err) {
    self.postMessage({ type: 'error', error: String(err && err.stack || err) });
  }
};
`;

const page = `<!doctype html><meta charset="utf-8"><title>bench</title>
<script type="module">
  const w = new Worker('/bench.worker.js', { type: 'module' });
  w.onmessage = ({ data }) => window.report(data);
  w.onerror = (e) => window.report({ type: 'error', error: e.message });
  w.postMessage(${JSON.stringify({
    pairs: Number(o.pairs),
    ms: Number(o.ms),
    size: o.size,
    rule: o.rule,
    random: Number(o.random),
    seed: Number(o.seed),
    threads: Number(o.threads),
  })});
</script>`;

const headers = {
  'cross-origin-opener-policy': 'same-origin',
  'cross-origin-embedder-policy': 'require-corp',
};
const types = { '.js': 'text/javascript', '.wasm': 'application/wasm' };

const browser = await chromium.launch();
const context = await browser.newContext();
await context.route('**/*', async (route) => {
  const url = new URL(route.request().url());
  if (url.origin !== ORIGIN) return route.abort();
  if (url.pathname === '/') {
    return route.fulfill({ body: page, contentType: 'text/html', headers });
  }
  if (url.pathname === '/bench.worker.js') {
    return route.fulfill({
      body: worker,
      contentType: 'text/javascript',
      headers,
    });
  }
  const file = files[url.pathname];
  if (!file) return route.fulfill({ status: 404, body: 'not found', headers });
  return route.fulfill({
    body: await readFile(path.join(root, file)),
    contentType: types[path.extname(file)],
    headers,
  });
});

let failed = false;
const done = new Promise((resolve, reject) => {
  context.exposeBinding('report', (_src, msg) => {
    if (msg.type === 'error') reject(new Error(msg.error));
    else if (msg.type === 'ready') {
      const [one, many] = msg.speed;
      const speedup = many.nps / one.nps;
      console.log(
        `Chromium ${browser.version()}: ${msg.cores} cores, isolated ${msg.isolated}, ` +
          `shared memory ${msg.supported}; engine on ${msg.version.threads} threads`
      );
      console.log(
        `one thread: ${one.nps.toLocaleString()} positions a second, depth ${one.depth.toFixed(1)}`
      );
      console.log(
        `${msg.threads} threads: ${many.nps.toLocaleString()} positions a second, depth ` +
          `${many.depth.toFixed(1)} (${speedup.toFixed(2)}x)`
      );
      if (!msg.isolated || !msg.supported || msg.version.threaded !== true) {
        console.error('FAIL: the build for several threads did not load');
        failed = true;
      } else if (msg.threads > 1 && speedup < Number(o['min-speedup'])) {
        console.error(`FAIL: less than ${o['min-speedup']}x faster`);
        failed = true;
      }
    } else if (msg.type === 'progress') {
      console.log(
        `  ${msg.games} games: +${msg.wins} -${msg.losses} =${msg.draws}`
      );
    } else if (msg.type === 'match') {
      const r = msg.result;
      console.log(
        `match, ${o.size} ${o.rule}, ${o.ms} ms a move: several threads scored ` +
          `${(r.score * 100).toFixed(1)}% of ${r.games} games (+${r.wins} -${r.losses} ` +
          `=${r.draws}), ${r.elo >= 0 ? '+' : ''}${r.elo.toFixed(0)} ± ${r.eloMargin.toFixed(0)} Elo, ` +
          `SPRT [0, 10] ${r.verdict} (LLR ${r.llr.toFixed(2)})`
      );
      console.log(JSON.stringify(r));
    } else if (msg.type === 'done') resolve();
  });
});

const tab = await context.newPage();
tab.on('pageerror', (e) => console.error(`page error: ${e.message}`));
await tab.goto(`${ORIGIN}/`);
try {
  await done;
} catch (err) {
  console.error(`FAIL: ${err.message}`);
  failed = true;
}
await browser.close();
process.exit(failed ? 1 : 0);
