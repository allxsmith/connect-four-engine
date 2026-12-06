# connect-four-engine

A Connect Four engine built to play every variant Board Game Arena (BGA) offers:
all five board sizes, and the none, pie and swap opening rules.

Stage 1 is a fast, correct alpha-beta engine with a hand-made evaluation, a
command-line game, engine-vs-engine self-play, and a test suite. Stage 2 adds
an opening book built by deep offline search (see `book/README.md`). Stage 3
tunes the evaluation by self-play, one set of weights per board size, rebuilds
the book with it, and adds a time manager for BGA clocks (see `TUNING.md`).
Later stages add a neural network and BGA browser control (see the roadmap
below).

## Quick start

```sh
cargo build --release

# Play against it on the Arena setup (9x9, swap rule), 1 second a move
./target/release/c4 play --size 9x9 --rule swap --you first --time 1

# The same on a BGA-style clock: 3 minutes in the bank plus 5 seconds a move
./target/release/c4 play --size 9x9 --rule swap --clock 180+5

# Analyse a position (columns from 1; comma separated, or digits up to 9 columns)
./target/release/c4 analyze --size 6x7 --moves 4455 --time 2

# Watch it play itself
./target/release/c4 selfplay --size 10x10 --rule swap --games 4 --time 0.2 --random 2

# Measure an evaluation change: A vs B, paired games with swapped seats
./target/release/c4 match --size 9x9 --rule swap --pairs 100 --time 0.1 --threads 4 \
    --a tuned --b handmade
./target/release/c4 match --size 9x9 --rule swap --pairs 20 --time 0.05 \
    --a tuned --b "tuned,zugzwang=150"

# Tune: generate self-play positions, then fit the weights to the results
./target/release/c4 tune gen --size 9x9 --games 2000 --threads 4 --out d9x9.bin
./target/release/c4 tune fit --size 9x9 --data d9x9.bin --start tuned
# ...or tune on match results with SPSA
./target/release/c4 tune spsa --size 9x9 --iterations 2000 --nodes 20000 --threads 4

# The opening book: what is in it, and what it says about a position
./target/release/c4 book info
./target/release/c4 book probe --size 9x9 --moves 5,5,4

# Book against no book
./target/release/c4 match --size 9x9 --rule swap --pairs 20 --time 0.1 \
    --a tuned --b tuned --b-book none

# Prove a 6x7 position won, drawn or lost
./target/release/c4 analyze --size 6x7 --moves 444 --wdl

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
- **Evaluation** (`src/eval.rs`): a weighted sum of 16 features: open ones,
  twos and threes in every four-cell window, threat cells split by zugzwang
  parity and by whether an opponent threat sits below, stacked threats, frozen
  columns, shadowed and near threats, good-row space for new threats, centre
  control, tempo and a zugzwang indicator. Each feature has an opening and an
  endgame weight, blended by how full the board is. The weights are tuned per
  board size by self-play (`src/tuned.rs`, `TUNING.md`). The parity rule is derived per size from which player fills
  the last column, which reproduces the classic odd/even rule on 6x7 and
  flips it on 9 rows x 8 columns; the tuning measures what it is worth.
- **Time management** (`src/clock.rs`): with `--clock BANK+INCREMENT` the
  engine spreads its bank over the moves it expects to play, adds most of the
  increment, never starts an iteration it is unlikely to finish, and keeps a
  reserve so it cannot lose on time. `--overhead` keeps back time for the
  browser and network on every move.
- **Opening rules** (`src/opening.rs`): as the second player it switches
  colours exactly when the search says Yellow is worse off. As the first player
  under pie or swap it picks the opening discs that leave the position closest
  to even, because the opponent will take whichever side is better.

## Opening book (stage 2)

`book/opening.c4b` is compiled into the binary and consulted before any
search: for moves, for the pie and swap decisions, and for the first player's
opening discs under pie and swap. It holds every position up to the swap
decision (three discs) on all five sizes, plus trees that follow the book for
either colour from the empty board and from the engine's own pie and swap
openings. 9x9 is searched deepest because it is the Arena board. On 6x7 the
book holds proven results from a win/draw/loss solver (`src/solver.rs`).
`book/README.md` has the format and how to extend it, and `book/build.sh`
rebuilds it.

| Size | Positions | Deepest search | Notes |
|---|---|---|---|
| 6x7 | 337 | proven (272 of them) | empty board proven a win in the centre; swap opening 1,1,2 proven a draw |
| 8x9 | 614 | 13 | |
| 9x8 | 488 | 13 | |
| 9x9 | 787 | 17 | every position to the swap decision at depth 16 to 17 |
| 10x10 | 747 | 15 | every position to the swap decision at depth 14 to 15 |

The whole book is 39 KB. It was rebuilt with the tuned evaluation in stage 3
(6x7 kept as it was, since its tuning made no difference there).

Book against no book, same evaluation, 0.1 seconds a move, paired games with
seats exchanged and random openings (the first player's opening discs are
random under swap, so the switch decision and the moves after it come from
the book):

| Board and rule | Games | Book scores |
|---|---|---|
| 9x9 swap | 200 | 51.8% (102 wins, 95 losses, 3 draws) |
| 10x10 swap | 100 | 52% (52 to 48) |
| 10x10 none | 100 | 58% (58 to 42) |

Those numbers are for the stage 2 book, built with the hand-made
evaluation: games on the big boards are decided long after the book ends,
and a book is only as good as the evaluation behind its searches.

## Self-play tuning (stage 3)

Each size has its own weights, fitted to the results of its own self-play
games (86,000 games and 3.6 million positions in all; `TUNING.md` has the
method, the runs and what the weights say). Tuned against the stage 1
hand-made evaluation, 0.1 seconds a move, swap rule, no opening book on
either side, paired games with seats exchanged:

| Board and rule | Games | Tuned scores | Wins, losses, draws | Elo (95% range) |
|---|---|---|---|---|
| 9x9 swap | 400 | 61.5% | 245, 153, 2 | +81 (46 to 116) |
| 10x10 swap | 400 | 62.7% | 250, 148, 2 | +91 (56 to 126) |
| 8x9 swap | 200 | 59.2% | 118, 81, 1 | +65 (16 to 114) |
| 9x8 swap | 200 | 59.2% | 118, 81, 1 | +65 (16 to 114) |
| 6x7 swap | 200 | 50.2% | 91, 90, 19 | +2 (-44 to 48) |

On 6x7 the board is small enough that a tenth of a second searches most of
the way to the end, so the evaluation hardly matters there (and the book
holds proven results for the opening).

Then a second round on the two sizes that matter most here: separate
opening and endgame weights, two new threat features, more self-play data and
SPSA, which tunes on match results directly. It added a little: the new
weights score 53.4% against the first tuned ones on 9x9 (424, 370, 6 in 800
games) and 53.5% on 10x10 (320, 278, 2 in 600), about +20 Elo, at the edge
of what that many games can show. One set of weights, tuned on 9x9, serves
both sizes; `TUNING.md` has the details and what did not help.

The whole stage 3 engine (both rounds of tuning and the rebuilt book) against
the engine on main before it (hand-made evaluation, stage 2 book), 0.1
seconds a move, paired games with seats exchanged:

| Board and rule | Games | Stage 3 scores | Wins, losses, draws | Elo (95% range) |
|---|---|---|---|---|
| 9x9 swap | 400 | 66.2% | 263, 133, 4 | +117 (81 to 153) |
| 10x10 swap | 400 | 67.1% | 268, 131, 1 | +124 (88 to 160) |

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

On its own the search does not know the 6x7 opening theory: from the empty
6x7 board it sometimes prefers a non-centre first move at short depths. The
opening book covers that.

## Tests

`cargo test --release` runs:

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

## Roadmap

1. **Stage 1**: bitboards, alpha-beta, hand-made evaluation, pie and
   swap decisions, CLI, self-play, tests.
2. **Opening book**: for 6x7, proven results; for the big boards,
   books built by deep searches on the swap-rule openings, especially 9x9.
3. **Self-play tuning (this)**: per-size weights fitted to self-play results
   (Texel's method), then opening and endgame weights tuned by SPSA on match
   results for 9x9 and 10x10, a rebuilt book, and a clock-aware time manager.
   More zugzwang theory in the features is the obvious next step here.
4. **Neural network**: a small AlphaZero-style policy and value net trained
   from self-play on an AMD RX 6900 XT (ROCm and PyTorch), compared against the
   tuned heuristic. Needs Python bindings (PyO3) and a parallel search.
5. **BGA browser control**: read the board and the clock from the page and
   play moves. BGA's terms of use forbid automated play in rated games and the
   account could be closed, so this should be limited to friendly unrated
   games with players who know it is an engine, or be cleared with BGA first.

## License

MIT. See `LICENSE`.
