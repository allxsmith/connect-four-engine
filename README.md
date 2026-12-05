# connect-four-engine

A Connect Four engine built to play every variant Board Game Arena (BGA) offers:
all five board sizes, and the none, pie and swap opening rules.

This is stage 1: a fast, correct alpha-beta engine with a hand-made evaluation,
a command-line game, engine-vs-engine self-play, and a test suite. Later stages
add an opening book, self-play tuning, a neural network and BGA browser control
(see the roadmap below).

## Quick start

```sh
cargo build --release

# Play against it on the Arena setup (9x9, swap rule), 1 second a move
./target/release/c4 play --size 9x9 --rule swap --you first --time 1

# Analyse a position (columns from 1; comma separated, or digits up to 9 columns)
./target/release/c4 analyze --size 6x7 --moves 4455 --time 2

# Watch it play itself
./target/release/c4 selfplay --size 10x10 --rule swap --games 4 --time 0.2 --random 2

# Measure an evaluation change: A vs B, paired games with swapped seats
./target/release/c4 match --size 9x9 --rule swap --pairs 20 --time 0.05 \
    --a default --b "default,good_parity=70"

# Speed and move-generator checks
./target/release/c4 bench --time 1
./target/release/c4 perft --size 6x7 --depth 8
```

## What BGA offers, and what the engine assumes

| Size (rows x columns) | Cells | Notes |
|---|---|---|
| 6x7 | 42 | Classic, solved (first player wins). Not used in Arena. |
| 8x9 | 72 | Past Arena board. |
| 9x8 | 72 | Same cells, other way round. |
| 9x9 | 81 | Current Arena board (with the swap rule). |
| 10x10 | 100 | Past Arena board. |

Opening rules:

- **none**: Red moves first.
- **pie**: after Red's first disc, the second player may switch colours.
- **swap**: the first player places three discs (red, yellow, red), then the
  second player may switch colours.

Two things are not yet confirmed on a live BGA table, and the code assumes:

1. "8x9" means 8 rows by 9 columns (the way "6x7" means 6 rows by 7 columns).
2. After a switch, Yellow moves next (Red has just placed its disc).

Both are easy to change once checked: sizes are parsed as `rows x columns`, and
the turn order lives in `src/opening.rs`.

## Why Rust

Search speed is most of an engine's strength, and Rust gives C++ speed with
memory safety and a one-command build and test (`cargo`). There are no external
dependencies. A 10x10 board needs 110 bits, so every bitboard is a native
`u128`. Python bindings (PyO3) come with the neural-network stage, so training
code can call the engine directly.

## How it works

- **Board** (`src/board.rs`): column-major bitboards with a sentinel bit per
  column, the classic Tromp/Pons layout generalised to any size from 4x4 to
  10x10. Four-in-a-row and "cells that would complete four" are a handful of
  shifts and ANDs.
- **Search** (`src/search.rs`): negamax alpha-beta with iterative deepening,
  principal variation search, a Zobrist-keyed transposition table, and move
  ordering by transposition-table move, number of threats created, history and
  centre. Connect Four pruning: take an immediate win, recognise a double
  threat as lost, play a forced block without spending depth, and never play
  directly under an opponent threat. Wins are scored by the ply they happen
  on, so the engine always takes the fastest win and the slowest loss.
- **Evaluation** (`src/eval.rs`): open twos and threes in every four-cell
  window, threat cells with a zugzwang parity bonus, stacked threats, threats
  undercut by an opponent threat below, and centre control. Every weight is in
  `EvalWeights`, ready for tuning. The parity rule is derived per size from
  which player fills the last column, which reproduces the classic odd/even
  rule on 6x7 and flips it on 9 rows x 8 columns.
- **Opening rules** (`src/opening.rs`): as the second player it switches
  colours exactly when the search says Yellow is worse off. As the first player
  under pie or swap it picks the opening discs that leave the position closest
  to even, because the opponent will take whichever side is better.

## Strength and speed (stage 1)

On one core of the build machine, 1 second per position:

| Size | Nodes per second | Depth from the empty board |
|---|---|---|
| 6x7 | 2.8 to 3.5 million | 14 plies |
| 8x9 | about 2.2 million | 12 |
| 9x8 | about 2.2 million | 13 |
| 9x9 | 1.7 to 2 million | 12 to 13 |
| 10x10 | 1.6 to 1.8 million | 11 to 13 |

- With no limit it solves positions exactly: a 6x7 position six plies in was
  solved as a win in 35 plies in about 80 seconds.
- The threat and parity terms beat a plain window-counting evaluation 16 wins
  to 4 in 20 games on 9x9 with the swap rule.
- It beats random play every time on 9x9 and 10x10 at depth 4.

It does not yet know the 6x7 opening theory: from the empty 6x7 board it
sometimes prefers a non-centre first move at short depths. The opening book
fixes that for 6x7, and tuning should improve it on the big boards.

## Tests

`cargo test --release` runs:

- **perft** on 6x7 against the known counts (7, 49, 343 ... 823536, 5673234);
- the bitboards against a plain array board over thousands of random games on
  every BGA size (legal moves, wins, threat cells);
- the search against brute-force minimax on 120 random 6x7 endgames, checking
  the exact value, the distance to the win, and that the chosen move keeps it;
- full solves of the 4x4, 4x5 and 5x4 boards (all draws);
- tactics, the pie and swap flows, the swap decision, opening choice, and full
  games under every rule and size.

## Roadmap

1. **Stage 1 (this)**: bitboards, alpha-beta, hand-made evaluation, pie and
   swap decisions, CLI, self-play, tests.
2. **Opening book**: for 6x7, the solved results; for the big boards, books
   built by deep searches on the swap-rule openings, especially 9x9.
3. **Self-play tuning**: tune `EvalWeights` per board size with paired matches
   (SPSA or similar), using `c4 match`. Add a clock-aware time manager.
4. **Neural network**: a small AlphaZero-style policy and value net trained
   from self-play on an AMD RX 6900 XT (ROCm and PyTorch), compared against the
   tuned heuristic. Needs Python bindings (PyO3) and a parallel search.
5. **BGA browser control**: read the board and the clock from the page and
   play moves. BGA's terms of use forbid automated play in rated games and the
   account could be closed, so this should be limited to friendly unrated
   games with players who know it is an engine, or be cleared with BGA first.

## License

MIT. See `LICENSE`.
