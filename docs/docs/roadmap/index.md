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
| 3+    | A stronger opening book, with deeper lines for 9x9 and 10x10 swap                          | Next ([#12](https://github.com/allxsmith/connect-four-engine/issues/12)) |
| 4     | A neural network                                                                           | Planned                                                                  |
| 5     | BGA browser control                                                                        | Planned                                                                  |

## Stronger opening book

Games on the big boards are decided long after the book ends. The next book
goes deeper on the two boards that matter most here, 9x9 and 10x10 with the
swap rule, now that the tuned evaluation is behind its searches.

## Neural network

A small AlphaZero-style policy and value network trained from self-play on an
AMD RX 6900 XT (ROCm and PyTorch), compared against the tuned heuristic. It
needs Python bindings (PyO3) and a parallel search.

## The engine in the browser

The engine is plain Rust with no dependencies, so it can compile to
WebAssembly and run on this site: a playable board, with the engine's move
and evaluation beside it, built on the site's `Board` and `Game`
components. Tracked in [#3](https://github.com/allxsmith/connect-four-engine/issues/3).

## BGA browser control

Read the board and the clock from the BGA page and play moves. BGA's terms of
use forbid automated play and an account that uses a bot can be closed, so
this is for friendly, unrated games with players who know it is an engine, or
it should be cleared with BGA first.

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
