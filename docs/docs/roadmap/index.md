---
title: Roadmap
description: The stages the engine is built in, what is done, and what comes next.
slug: /roadmap
---

The engine is built in stages, each measured against the one before.

| Stage | What                                                                                       | Status                                                                   |
| ----- | ------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------ |
| 1     | Bitboards, alpha-beta, hand-made evaluation, pie and swap decisions, CLI, self-play, tests | Done                                                                     |
| 2     | Opening book: proven results on 6x7, deep searches on the swap openings of the big boards  | Done                                                                     |
| 3     | Self-play tuning per board size, SPSA, a rebuilt book, a time manager for BGA clocks       | Done                                                                     |
| 3+    | Faster feedback loops: evaluation twice as fast, sequential-test matches on every core     | Done ([#17](https://github.com/allxsmith/connect-four-engine/issues/17)) |
| 3+    | A stronger opening book, with deeper lines for 9x9 and 10x10 swap                          | Done ([#12](https://github.com/allxsmith/connect-four-engine/issues/12)) |
| 3+    | A stronger search on one core: late move reductions, search options to compare changes     | Done ([#22](https://github.com/allxsmith/connect-four-engine/issues/22)) |
| Web   | The engine in the browser (WebAssembly), playable on this site                             | Done ([play](/play))                                                     |
| 4     | A neural network                                                                           | Planned                                                                  |
| 5     | BGA browser control: a Chrome extension, suggest by default, auto-play as an opt-in        | Built ([extension](../getting-started/bga-extension.md))                 |

## Stronger opening book

Done: 9x9 and 10x10 now have books grown best-first, following the likeliest
lines several plies past the swap decision with values backed up from their
replies ([how it is grown](../opening-book/building.md#9x9-and-10x10-growing-the-book-best-first)).

## Neural network

A small AlphaZero-style policy and value network trained from self-play on an
AMD RX 6900 XT (ROCm and PyTorch), compared against the tuned heuristic. It
needs Python bindings (PyO3) and a parallel search.

## The engine in the browser

Done: the engine compiles to WebAssembly and runs on this site's
[play page](/play), on every BGA size and opening rule, with its opening book.
See [Play in the browser](../getting-started/play-in-browser.md) for how it
works. Tracked in [#3](https://github.com/allxsmith/connect-four-engine/issues/3).
Still open: an analysis board (set up any position and see the engine's
evaluation), and a search on several threads if a parallel search arrives.

## BGA browser control

A Chrome extension reads the board and the clock from the BGA page and shows
the engine's move, and can play it when you switch auto-play on
([issue #20](https://github.com/allxsmith/connect-four-engine/issues/20)). BGA's
terms of use forbid automated play and an account that uses a bot can be
closed, so it only switches on at unrated (Training mode) tables, by hand for
each game, and is meant for friendly games with players who know it is an
engine. See [the extension's page](../getting-started/bga-extension.md). Next:
checking it at a live friendly table, then any fixes that turns up.

## This site

The docs site's own work is tracked in
[#13](https://github.com/allxsmith/connect-four-engine/issues/13). It is
hosted on Cloudflare Pages at
[connect4.allxsmith.com](https://connect4.allxsmith.com), deployed on every
merge to `main`, with a preview for each pull request
([#11](https://github.com/allxsmith/connect-four-engine/issues/11),
[#15](https://github.com/allxsmith/connect-four-engine/issues/15); see
[Hosting and previews](../getting-started/hosting.md)). Still to come: search,
once the site is public.
