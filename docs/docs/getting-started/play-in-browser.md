---
title: Play in the browser
description: Play the engine on this site, with nothing to install. How the Rust engine runs in the browser as WebAssembly, in a web worker, with its opening book.
---

The [play page](/play) runs the engine in your browser. It is the
same Rust code as `c4`, compiled to WebAssembly, so it plays every BGA board
size (6x7, 8x9, 9x8, 9x9 and 10x10) under every opening rule (none, pie and
swap), and it uses the same opening book and the same evaluation.
Nothing is installed and nothing is sent to a server: the page downloads the
engine once (about 610 KB, most of it the opening book and the 9x9 and 10x10 networks) and every search runs
on your machine.

To keep it on your phone, [install the app](./install-app.mdx): the play page
on your home screen, full screen, and working offline.

## Playing

- **Board** and **Opening rule** set up the game. Changing either starts a new
  game.
- **You are** picks your seat. The first player starts as Red. Under
  [pie](../variants/opening-rules.mdx#pie) the second player may switch
  colours after the first disc; under
  [swap](../variants/opening-rules.mdx#swap) the first player drops three discs
  (red, yellow, red) and then the second player decides. So when you are the
  first player under swap, you place all three opening discs, the yellow one
  included, and the engine stays quiet until it picks a side. A box above the
  board spells out the rule, marks the step the game is on, and afterwards says
  which side the engine (or you) took. When the decision is yours, the page
  shows **Switch to Red** and **Keep Yellow**.
- **Engine time** is how long the engine may search each move. The engine
  answers at once when its opening book covers the position.
- Click a column, or press its number key (`0` is column 10), to drop a disc.
  **Take back** undoes your last move and the engine's answer to it.

Beside the board the engine shows what it played and why: a book move, or the
search's evaluation from its own point of view, the depth it reached, how many
positions it searched and the line it expects. The book's notes and the
switch decision are worded as in [`c4 play`](../cli/commands.md).

## How it works

```text
Board (React)  ── "think 9x9 swap 1000 5 5 4" ──▶  Web Worker
     ▲                                               │
     └──────── {"action":"keep", ...} ◀──── c4web.wasm (engine + book)
```

- **The module.** `web/` is a small crate in the Cargo workspace,
  `connect-four-web`, that wraps the engine's
  [`Game`, `choose_action`](../how-it-works/overview.md) and opening rules.
  It is built for `wasm32-unknown-unknown` with no dependencies and no
  generated JavaScript glue: the page writes a text command into the module's
  memory and reads back a JSON answer. The opening book is compiled in, as it
  is for `c4`, so it arrives with the module.
- **The commands** use the CLI's notation: `state SIZE RULE ACTIONS...` gives
  the position, whose turn it is, the legal actions and the result;
  `think SIZE RULE MS ACTIONS...` gives the engine's action for whoever is to
  act, and `clock SIZE RULE SECONDS[+INCREMENT] ACTIONS...` does the same
  within a game clock, through the
  [time manager](../how-it-works/time-manager.md) (the
  [BGA extension](./bga-extension.md) uses it). `analyse SIZE MS DROPS...`
  searches the board after those drops, with no book, and gives the best
  column, the score, a proven result if there is one, and the side to move's
  chance of winning (the extension's game review uses it). Actions are
  columns from 1, or `swap` and `keep` for the colour decision. The page keeps the game; the engine checks every action.
- **A web worker** runs the module, so the page stays responsive while the
  engine searches. The engine and its transposition table live as long as the
  worker, so searches in one game build on each other. Starting a new game or
  taking back a move during a search ends the worker and starts a fresh one,
  which is the only way to stop a search early.
- **The clock.** `std::time::Instant` does not work in WebAssembly, which has
  no clock of its own. The engine's time limit goes through `c4engine::time`,
  which is the standard clock in `c4` and the page's `performance.now()` in
  the browser, through the one function the module imports.

## Speed

The browser build searches at about 80% of the native engine's speed, and on
the same position it reaches the same depth and the same line as `c4`. One
measurement, a 10x10 middle game with 2 seconds a move:

| Build                 | Positions per second | Depth | Best move |
| --------------------- | -------------------- | ----- | --------- |
| `c4` (native, x86-64) | 1.7 million          | 14    | 6         |
| Browser (WebAssembly) | 1.4 million          | 14    | 6         |

On 9x9 the engine scores positions with a small neural network
([Neural evaluation](../how-it-works/neural-eval.md)). The module is built
with WebAssembly's 128-bit SIMD so that the network adds eight weights at a
time: on a 9x9 middle game the browser searches about 1.3 million positions
a second with the network, against 1.5 million with the weighted features
(without SIMD the network managed 0.56 million). SIMD needs Chrome 91,
Firefox 89, Safari 16.4 or later.

The bitboards are 128-bit numbers, which WebAssembly handles as pairs of 64-bit
ones. The endgame solver
([The endgame solver in play](../how-it-works/search.md#the-endgame-solver-in-play))
runs in the browser too, with a 16 MB table instead of 64 MB, and the engine's
answer names the result it proved (`"proven": "win"`, `"draw"` or `"loss"`).

## Every core

The page searches on every core of your computer or phone, up to eight, with
the same search on several threads as `c4`
([Several threads](../how-it-works/search.md#several-threads-lazy-smp)): the
threads share one hash table and the first thread's move is played. Beside
the board the page says how many cores the engine uses.

```text
Board ──▶ engine worker (main thread, runs the commands)
              │  starts a search thread: WASI thread-spawn
              ▼
          pool workers, two per extra core ──▶ one shared memory
          (hash table, book, every thread's stack)
```

- **Two builds.** `c4web.wasm` (`wasm32-unknown-unknown`) runs on one thread,
  in every browser. `c4web-threads.wasm` is the same crate built for
  `wasm32-wasip1-threads`, Rust's stable target for WebAssembly with shared
  memory, where `std::thread` works: the engine's lazy SMP code runs
  unchanged. The engine worker loads the threaded build when it can and the
  single-threaded one when it can't, or when anything goes wrong loading it.
- **The threads.** `web/js/wasi-threads.js` gives the module the few WASI
  functions it imports (the clock, random bytes, console output) and one
  shared `WebAssembly.Memory`. When the search starts a helper thread, the
  module calls WASI's `thread-spawn`; the engine worker hands the thread to a
  pool worker that already loaded the module into the same memory and waits
  on it with `Atomics.wait`. Starting a thread never waits for anyone's event
  loop, which matters because the engine worker is busy searching when it
  asks for one. It never waits for a free pool worker either: the module asks
  while holding a lock that the last search's helpers need to finish, so
  there are two pool workers for each helper, and a helper that finds none
  free is left out of that search.
- **The headers.** Browsers share memory between workers only on a
  cross-origin isolated page. The site sends
  `Cross-Origin-Opener-Policy: same-origin` and
  `Cross-Origin-Embedder-Policy: require-corp` on every response
  (`docs/static/_headers`; the site loads nothing from other sites). A local
  `pnpm docs` sends neither, so there the engine plays on one thread. The
  [BGA extension](./bga-extension.md) runs the same build in its offscreen
  document.

How much it helps, measured in the browser engine itself (both builds,
WebAssembly in V8, 4 cores; and in Chromium in CI):

| Board | Time a move | Four threads score             | Elo         | SPRT [0, 10] |
| ----- | ----------- | ------------------------------ | ----------- | ------------ |
| 9x9   | 0.1 s       | 54.4% of 600 games (325-272-3) | +31 &pm; 28 | no decision  |
| 10x10 | 0.1 s       | 52.3% of 600 games (312-284-4) | +16 &pm; 28 | no decision  |
| 9x9   | 0.3 s       | 49.2% of 120 games (59-61-0)   | level       | stopped      |

The command-line engine on the same four cores, same settings, scores the
same: 54.3% of 600 games on 9x9 at 0.1 s (+30 &pm; 28) and 51.7% of 300 at
0.3 s (+12 &pm; 39). The browser build searches as well as the native one; the
engine's lazy SMP itself gains less than when it was first measured
([Several threads](../how-it-works/search.md#several-threads-lazy-smp)).

## Building it yourself

The docs site builds the module before it starts or builds, so you need Rust
with both WebAssembly targets:

```sh
rustup target add wasm32-unknown-unknown wasm32-wasip1-threads
pnpm docs            # builds the module, then serves the site with live reload
```

To build only the module:

```sh
cargo build --release --target wasm32-unknown-unknown -p connect-four-web
# target/wasm32-unknown-unknown/release/c4web.wasm
cargo build --release --target wasm32-wasip1-threads -p connect-four-web
# target/wasm32-wasip1-threads/release/c4web.wasm (several threads)
pnpm --filter docs build:wasm   # both, copied to where the page loads them
```

The module is not committed. `docs/scripts/build-wasm.mjs` copies it to
`docs/src/components/PlayEngine/wasm/`, and the site's build gives it a hashed
name under `/assets/wasm/`, so a new engine is never served from a stale
cache.
