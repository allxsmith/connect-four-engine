---
title: Search
description: Negamax alpha-beta with iterative deepening, a transposition table and Connect Four pruning.
---

The search (`engine/src/search.rs`) is negamax alpha-beta with iterative
deepening and principal variation search, backed by a Zobrist-keyed
transposition table (`engine/src/tt.rs`).

## Move ordering

Alpha-beta prunes most when the best move is tried first. The engine orders
moves by:

1. the transposition table's move for the position,
2. the number of threats a move creates,
3. the history heuristic (moves that caused cut-offs before),
4. closeness to the centre.

## Connect Four pruning

Some moves need no search at all:

- **Take an immediate win.**
- **Recognise a double threat as lost**: if the opponent has two cells that
  each win at once, no move saves the game.
- **Play a forced block without spending depth**: when the opponent threatens
  to win at once, the only move is to block, and it does not count against
  the search depth.
- **Never play directly under an opponent threat**, which would hand them the
  cell they need.

Wins are scored by the ply they happen on, so the engine always takes the
fastest win and the slowest loss.

## Solving positions

With no limit the search solves positions exactly: a 6x7 position six plies
in was solved as a win in 35 plies in about 80 seconds. A separate
win/draw/loss solver (`engine/src/solver.rs`) proves 6x7 positions won,
drawn or lost, which the opening book uses for its proven entries.

```sh
./target/release/c4 analyze --size 6x7 --moves 444 --wdl
```

## Speed and depth

On one core of the build machine, 1 second per position:

| Size  | Nodes per second   | Depth from the empty board |
| ----- | ------------------ | -------------------------- |
| 6x7   | 2.8 to 3.5 million | 14 plies                   |
| 8x9   | about 2.2 million  | 12                         |
| 9x8   | about 2.2 million  | 13                         |
| 9x9   | 1.7 to 2 million   | 12 to 13                   |
| 10x10 | 1.6 to 1.8 million | 11 to 13                   |

Measure it on your own machine:

```sh
./target/release/c4 bench --time 1
```

On its own the search does not know the 6x7 opening theory: from the empty
6x7 board it sometimes prefers a non-centre first move at short depths. The
[opening book](../opening-book/overview.mdx) covers that.
