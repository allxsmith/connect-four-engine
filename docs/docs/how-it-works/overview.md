---
title: Overview
description: The engine's parts, where each lives in the code, and why it is written in Rust.
---

The engine is a classic game-tree searcher: fast bitboards, an alpha-beta
search, an evaluation for positions it cannot search to the end, an opening
book for the start of the game, a time manager for clocks, and pondering to
think on the opponent's time.

| Part                 | Code                                                                 | Page                                           |
| -------------------- | -------------------------------------------------------------------- | ---------------------------------------------- |
| Board                | `engine/src/board.rs`, `engine/src/zobrist.rs`                       | [Bitboards](./bitboards.mdx)                   |
| Search               | `engine/src/search.rs`, `engine/src/tt.rs`                           | [Search](./search.md)                          |
| Win/draw/loss solver | `engine/src/solver.rs`                                               | [Search](./search.md#solving-positions)        |
| Evaluation           | `engine/src/eval.rs`, `engine/src/tuned.rs`                          | [Evaluation](./evaluation.mdx)                 |
| Opening rules        | `engine/src/opening.rs`                                              | [Opening rules](../variants/opening-rules.mdx) |
| Opening book         | `engine/src/book.rs`, `engine/src/bookgen.rs`, `engine/book/`        | [Opening book](../opening-book/overview.mdx)   |
| Time manager         | `engine/src/clock.rs`                                                | [Time manager](./time-manager.md)              |
| Pondering            | `engine/src/search.rs`                                               | [Pondering](./pondering.md)                    |
| Tuning               | `engine/src/tune.rs`, `engine/src/spsa.rs`, `engine/src/selfplay.rs` | [Self-play tuning](./tuning.md)                |
| CLI                  | `engine/src/main.rs`                                                 | [CLI](../cli/overview.md)                      |

## Why Rust

Search speed is most of an engine's strength, and Rust gives C++ speed with
memory safety and a one-command build and test (`cargo`). There are no
external dependencies. A 10x10 board needs 110 bits, so every bitboard is a
native `u128`.

Two later stages lean on Rust too. Python bindings (PyO3) come with the
neural network stage, so training code can call the engine directly, and the
same code can compile to WebAssembly to run on this site. Both are on the
[roadmap](../roadmap/index.md).
