---
title: Testing
description: What the engine's test suite checks, and how to run it.
---

```sh
cargo test --release
```

The tests run in release mode (the test profile is optimised), because many
of them search or play full games. They cover:

- **perft** on 6x7 against the known counts (7, 49, 343 ... 823536, 5673234);
- the bitboards against a plain array board over thousands of random games on
  every BGA size (legal moves, wins, threat cells);
- the search against brute-force minimax on 120 random 6x7 endgames, checking
  the exact value, the distance to the win, and that the chosen move keeps it;
- full solves of the 4x4, 4x5 and 5x4 boards (all draws);
- tactics, the pie and swap flows, the swap decision, opening choice, and full
  games under every rule and size;
- the win/draw/loss solver against brute force on 150 random 6x7 endgames;
- the evaluation: the hand-made preset reproduces the stage 1 scores exactly,
  features are mirror symmetric, and every BGA size has tuned weights;
- the tuner: reproducible data on any number of threads, the data file
  format, and the fit recovering known weights from synthetic results;
- the time manager: clock parsing, budgets inside the bank, and clocked
  games finishing without losing on time;
- the opening book: file format, mirror lookup, replacement rules, the engine
  playing book moves and decisions, reproducible builds, tree coverage, and
  the built-in book covering every 9x9 and 10x10 position up to the swap
  decision.

The browser build (`web/`, see [Play in the browser](../getting-started/play-in-browser.md))
has its own tests, which run in the same `cargo test`: positions and results
in JSON, the swap and pie decisions, bad input answered with an error rather
than a crash, legal engine moves on every size, and the memory interface the
page uses.

CI runs the tests and `cargo clippy` with warnings as errors on every pull
request that touches the engine, and builds the WebAssembly module. On pull
requests that change the site, it also opens the built play page in Chromium
and plays a few moves against the engine (`docs/scripts/check-play.mjs`).
