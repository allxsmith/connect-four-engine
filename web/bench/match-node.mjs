// The browser engine on several threads against the browser engine on one,
// in Node (the same V8 and WebAssembly as Chrome; worker_threads in place of
// web workers). Builds first:
//
//   cargo build --release -p connect-four-web --target wasm32-unknown-unknown
//   cargo build --release -p connect-four-web --target wasm32-wasip1-threads
//   node web/bench/match-node.mjs --threads 4 --size 9x9 --ms 100 --pairs 200
//
// A is the multi-threaded build (c4web-threads), B the single-threaded one
// (c4web), the build the play page and the extension used before.
import { Worker } from 'node:worker_threads';
import { readFileSync } from 'node:fs';
import { availableParallelism } from 'node:os';
import { parseArgs } from 'node:util';
import { loadThreadedEngine } from '../js/wasi-threads.js';
import { loadEngine } from '../../extension/src/engine.js';
import { playMatch } from './match.js';

const { values: o } = parseArgs({
  options: {
    threads: { type: 'string', default: String(availableParallelism()) },
    'b-threads': { type: 'string', default: '1' },
    size: { type: 'string', default: '9x9' },
    rule: { type: 'string', default: 'swap' },
    ms: { type: 'string', default: '100' },
    pairs: { type: 'string', default: '200' },
    random: { type: 'string', default: '4' },
    seed: { type: 'string', default: '7' },
    target: {
      type: 'string',
      default: new URL('../../target', import.meta.url).pathname,
    },
  },
});

function threaded(n) {
  const module = new WebAssembly.Module(
    readFileSync(`${o.target}/wasm32-wasip1-threads/release/c4web.wasm`)
  );
  return loadThreadedEngine(module, n - 1, () => {
    const w = new Worker(new URL('./pool-node.mjs', import.meta.url));
    w.ready = new Promise((r) => w.once('message', r));
    return w;
  });
}

const threads = Number(o.threads);
const a = await threaded(threads);
a.run(`threads ${threads}`);
const bThreads = Number(o['b-threads']);
let b;
if (bThreads > 1) {
  b = await threaded(bThreads);
  b.run(`threads ${bThreads}`);
} else {
  b = await loadEngine(
    readFileSync(`${o.target}/wasm32-unknown-unknown/release/c4web.wasm`)
  );
}
console.log(
  `A: ${threads} threads, B: ${bThreads} thread(s), ${o.size} ${o.rule}, ${o.ms} ms a move, ` +
    `up to ${o.pairs} pairs, ${o.random} random plies, seed ${o.seed}`
);
const result = playMatch({
  a,
  b,
  size: o.size,
  rule: o.rule,
  ms: Number(o.ms),
  pairs: Number(o.pairs),
  random: Number(o.random),
  seed: Number(o.seed),
  onGame: (g) => {
    const n = g.wins + g.losses + g.draws;
    if (n % 20 === 0)
      console.log(`  ${n} games: +${g.wins} -${g.losses} =${g.draws}`);
  },
});
console.log(JSON.stringify(result));
a.close();
if (b.close) b.close();
