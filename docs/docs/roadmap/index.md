---
title: Roadmap
description: The stages the engine is built in, what is done, and what comes next.
slug: /roadmap
---

The engine is built in stages, each measured against the one before.

| Stage | What                                                                                       | Status                                                                                                                                                        |
| ----- | ------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1     | Bitboards, alpha-beta, hand-made evaluation, pie and swap decisions, CLI, self-play, tests | Done                                                                                                                                                          |
| 2     | Opening book: proven results on 6x7, deep searches on the swap openings of the big boards  | Done                                                                                                                                                          |
| 3     | Self-play tuning per board size, SPSA, a rebuilt book, a time manager for BGA clocks       | Done                                                                                                                                                          |
| 3+    | Faster feedback loops: evaluation twice as fast, sequential-test matches, busy book builds | Done ([#17](https://github.com/allxsmith/connect-four-engine/issues/17))                                                                                      |
| 3+    | A search on several threads (lazy SMP) for the command line                                | Done ([#17](https://github.com/allxsmith/connect-four-engine/issues/17))                                                                                      |
| 3+    | A stronger opening book, with deeper lines for 9x9 and 10x10 swap                          | Done ([#12](https://github.com/allxsmith/connect-four-engine/issues/12))                                                                                      |
| 3+    | A stronger search on one core: late move reductions, search options to compare changes     | Done ([#22](https://github.com/allxsmith/connect-four-engine/issues/22))                                                                                      |
| Web   | The engine in the browser (WebAssembly), playable on this site                             | Done ([play](/play))                                                                                                                                          |
| Web   | The play page as an installable app: home screen, full screen, offline                     | Done ([install](../getting-started/install-app.mdx))                                                                                                          |
| 3+    | Self-play evaluation tuning: more data, search-backed targets, zugzwang features           | Done, no gain ([#25](https://github.com/allxsmith/connect-four-engine/issues/25))                                                                             |
| 3+    | An endgame solver in play for 9x9 and 10x10                                                | Done ([#26](https://github.com/allxsmith/connect-four-engine/issues/26))                                                                                      |
| 3+    | A small neural-net evaluation (NNUE-style) inside the alpha-beta search                    | Done on 9x9 ([#27](https://github.com/allxsmith/connect-four-engine/issues/27)) and 10x10 ([#35](https://github.com/allxsmith/connect-four-engine/issues/35)) |
| 3+    | Pondering: thinking on the opponent's time, in the CLI, the play page and the BGA helper   | Done ([pondering](../how-it-works/pondering.md))                                                                                                              |
| 3+    | Search tricks, round two: aspiration windows, killers, threat extensions, IIR, deeper LMR  | Done: aspiration windows kept ([results](../how-it-works/search.md#search-tricks-round-two))                                                                  |
| 3+    | Smart clock use: more time on hard moves, less on settled ones                             | Tried, off by default: lost on 9x9 with aspiration windows ([results](../how-it-works/time-manager.md#measured))                                              |
| 3+    | The 9x9 and 10x10 books regrown with the networks                                          | Done ([what it is worth](../opening-book/overview.mdx#what-it-is-worth))                                                                                      |
| 4     | An AlphaZero-style network trained from self-play                                          | Planned                                                                                                                                                       |
| 5     | BGA browser control: a Chrome extension, suggest by default, auto-play as an opt-in        | Built ([extension](../getting-started/bga-extension.md))                                                                                                      |
| Ship  | Releases: `c4` for Linux, macOS and Windows, the extension and the WebAssembly module      | Built ([download](../getting-started/download.md))                                                                                                            |

## Stronger opening book

Done: 9x9 and 10x10 now have books grown best-first, following the likeliest
lines several plies past the swap decision with values backed up from their
replies ([how it is grown](../opening-book/building.md#9x9-and-10x10-growing-the-book-best-first)).
Both books were then regrown at depth 16 with each size's network, the
evaluation the engine plays with, which beat the books grown with the weighted
features by over 70% of games on random openings.

## Before the neural network

Three steps come first, in this order, each in its own pull request and
measured against `main`:

1. [#25](https://github.com/allxsmith/connect-four-engine/issues/25): tune the
   evaluation on far more self-play data, with targets backed by deeper
   searches and new zugzwang features. Done: none of it beat today's weights
   ([Round 3](../how-it-works/tuning.md#round-3-search-backed-targets-issue-25)),
   and the data goes on to #27.
2. [#26](https://github.com/allxsmith/connect-four-engine/issues/26): prove
   late positions exactly with the solver during play, so won and drawn
   endings on 9x9 and 10x10 are not misplayed. Done: see
   [The endgame solver in play](../how-it-works/search.md#the-endgame-solver-in-play).
3. [#27](https://github.com/allxsmith/connect-four-engine/issues/27): a small
   neural-net evaluation inside the alpha-beta search, fast enough for one CPU
   core, trained on the self-play data from #25. Done on 9x9, about
   +31 Elo at 0.1 s a move. On 10x10 the first network did not beat the
   weighted features;
   [#35](https://github.com/allxsmith/connect-four-engine/issues/35) added
   20,000 games played with four times the search, and the network trained on both
   sets wins by about +39 Elo at 0.1 s a move. See
   [Neural evaluation](../how-it-works/neural-eval.md).

## Neural network

A small AlphaZero-style policy and value network trained from self-play on an
AMD RX 6900 XT (ROCm and PyTorch), compared against the tuned heuristic. It
needs Python bindings (PyO3) and a parallel search, and can reuse the
training pipeline from #27.

## The engine in the browser

Done: the engine compiles to WebAssembly and runs on this site's
[play page](/play), on every BGA size and opening rule, with its opening book.
See [Play in the browser](../getting-started/play-in-browser.md) for how it
works. Tracked in [#3](https://github.com/allxsmith/connect-four-engine/issues/3).
Still open: an analysis board (set up any position and see the engine's
evaluation). The search on several threads (lazy SMP) runs only natively;
the play page and the extension search on one thread (see
[Play in the browser](../getting-started/play-in-browser.md)).

The play page also installs as an app on a phone or a computer: it opens full
screen from the home screen and plays offline, engine and opening book
included. See [Install the app](../getting-started/install-app.mdx). Tracked
in [#30](https://github.com/allxsmith/connect-four-engine/issues/30).

## BGA browser control

A Chrome extension reads the board and the clock from the BGA page and shows
the engine's move, and can play it when you switch auto-play on
([issue #20](https://github.com/allxsmith/connect-four-engine/issues/20)). BGA's
terms of use forbid automated play and an account that uses a bot can be
closed, so it only switches on at unrated (Training mode) tables, or at rated
and Arena tables against opponents you list in its options (suggest and confirm only),
by hand for each game, and is meant for friendly games with players who know
it is an engine. See [the extension's page](../getting-started/bga-extension.md). Next:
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
