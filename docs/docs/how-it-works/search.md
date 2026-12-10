---
title: Search
description: Negamax alpha-beta with iterative deepening, late move reductions, aspiration windows, a transposition table and Connect Four pruning.
---

The search (`engine/src/search.rs`) is negamax alpha-beta with iterative
deepening, principal variation search, late move reductions and aspiration
windows, backed by a
Zobrist-keyed transposition table (`engine/src/tt.rs`). It runs on one core,
the same in the terminal, on the [play page](/play) and in the
[BGA extension](../getting-started/bga-extension.md).

## Move ordering

Alpha-beta prunes most when the best move is tried first. The engine orders
moves by:

1. the transposition table's move for the position,
2. the number of threats a move creates,
3. the history heuristic (moves that caused cut-offs before),
4. closeness to the centre.

## Late move reductions

With good ordering, the moves near the end of the list rarely turn out best.
From the fourth move on, a quiet move (one that makes no new threat and is
not the hash table's move) is first searched one ply shallower, with a null
window. Only if it beats the best score so far is it searched again at full
depth. A move is reduced only with at least 3 plies of depth left, never
when it is the only legal move, and never a forced block.

That saves most of the work on moves that lose anyway, so the search goes
deeper in the same time: to depth 14 on the empty 9x9 board it needs about
1.4 million nodes instead of about 5 million. Measured against the search
without it, at 0.1 s a move with the swap rule (issue
[#22](https://github.com/allxsmith/connect-four-engine/issues/22)):

| Board       | Games | New search scores | Elo      | SPRT [0, 10] |
| ----------- | ----- | ----------------- | -------- | ------------ |
| 9x9, swap   | 1,356 | 54.2%             | +29 ± 19 | H1 (better)  |
| 10x10, swap | 1,552 | 53.6%             | +25 ± 17 | H1 (better)  |

Both sides used the tuned evaluation and the built-in book, on 4 threads
(one game per core). In 1 second on the empty board, `c4 bench` reaches one
or two plies deeper than before:

| Board | Depth before | Depth now |
| ----- | ------------ | --------- |
| 6x7   | 14           | 16        |
| 8x9   | 12           | 13        |
| 9x8   | 14           | 15        |
| 9x9   | 13           | 14        |
| 10x10 | 13           | 14        |

The node rate drops by about a tenth, for the extra threat count per node
that tells quiet moves apart.

## Search options

Search features can be switched on and off (`SearchOptions` in
`engine/src/search.rs`, `--search` on the command line), so a change to the
search can be measured against the search without it in one binary:

| Option         | Default | What it does                                                                                                          |
| -------------- | ------- | --------------------------------------------------------------------------------------------------------------------- |
| `lmr`          | on      | late move reductions                                                                                                  |
| `lmr-moves`    | 3       | moves before this place in the list are never reduced                                                                 |
| `lmr-depth`    | 3       | depth left from which a move can be reduced                                                                           |
| `killers`      | off     | two killer moves per ply, ordered after threat-making moves                                                           |
| `aspiration`   | 50      | a window of this many points around the last score, widened on failure (0 = off)                                      |
| `two-way-hash` | off     | two hash entries per bucket, one for the deepest result, one newest                                                   |
| `threads`      | 1       | search threads sharing one hash table (see below)                                                                     |
| `endgame`      | auto    | prove the position first with this many empty cells or fewer: a number, `auto` (each size's own) or `off` (see below) |
| `tm`           | off     | smart use of the clock: more time on hard moves, less on settled ones ([Time manager](./time-manager.md))             |
| `tm-base`      | 90      | with `tm`, the share of the soft limit (percent) after which a move of normal difficulty starts no new iteration      |
| `forced`       | on      | play a forced move (the only move that does not lose at once) after a short search of that move alone                 |

`classic` is the search before issue #22: every option off. A test checks
that it searches exactly the same nodes and finds the same moves and scores
as the search did before options existed, so a match against it measures
only what an option adds.

```sh
./target/release/c4 match --size 9x9 --rule swap --time 0.1 --sprt 0,10 \
    --a-search default --b-search classic --b tuned
./target/release/c4 analyze --size 9x9 --moves 5,5,4 --search classic,lmr=on
```

Each option was screened on 9x9 swap at 20,000 nodes a move, against late
move reductions from the third move in the list (the first setting tried):

| Change on top                    | Result (A's score)                 | SPRT [0, 10]   |
| -------------------------------- | ---------------------------------- | -------------- |
| `lmr-moves=3` (kept)             | 53.9% of 1,404 games, +27 ± 18 Elo | H1 (better)    |
| `lmr-depth=4`                    | 53.2% of 1,880 games, +22 ± 16 Elo | H1             |
| `lmr-moves=3` plus `lmr-depth=4` | 49.2% of 2,000 games, -5 ± 15 Elo  | no decision \* |
| `lmr-depth=2`                    | 52.8% of 2,000 games, +19 ± 15 Elo | no decision    |
| `lmr-moves=1`                    | 51.5% of 2,000 games, +11 ± 15 Elo | no decision    |
| `aspiration=50`                  | 51.2% of 2,000 games, +8 ± 15 Elo  | no decision    |
| `killers=on`                     | 51.2% of 4,000 games, +8 ± 11 Elo  | no decision    |
| `two-way-hash=on`                | 49.3% of 682 games, -5 ± 26 Elo    | H0 (no better) |

\* Against `lmr-moves=3`, so the higher minimum depth added nothing once
reductions start at the fourth move.

A two-entry bucket helps only when the hash table fills up, which a 64 MB
table rarely does at BGA's clock. Killers mostly repeat what the history
heuristic already knows on boards with at most ten columns.

## Search tricks, round two

Once the search ran on the neural-net evaluation and the endgame solver, the
tricks that had not won in issue #22 were tried again, along with three new
ones. Each was measured on its own against the default search of the day,
9x9 with the swap rule, 0.1 s a move, both sides on the tuned evaluation and
the built-in book, SPRT [0, 10] (at most 4,000 games). Only a trick that
passed on 9x9 went on to 10x10.

| Trick                                                                                                       | Board | Result (trick's score)                | SPRT [0, 10]   | Kept |
| ----------------------------------------------------------------------------------------------------------- | ----- | ------------------------------------- | -------------- | ---- |
| Aspiration windows, 50 points (`aspiration=50`)                                                             | 9x9   | 51.7% of 3,680 games, +12 &pm; 11 Elo | H1 (better)    | yes  |
| Aspiration windows, 50 points                                                                               | 10x10 | 53.7% of 1,444 games, +26 &pm; 18 Elo | H1             | yes  |
| Killer moves (`killers=on`)                                                                                 | 9x9   | 49.6% of 3,608 games, -3 &pm; 11 Elo  | H0 (no better) | no   |
| Threat extensions: a move that makes a new threat searched one ply deeper, up to half the depth on one line | 9x9   | 40.2% of 356 games, -69 &pm; 37 Elo   | H0             | no   |
| Threat extensions, gentler: only with 2 plies or fewer left, once per line                                  | 9x9   | 43.8% of 576 games, -43 &pm; 29 Elo   | H0             | no   |
| Internal iterative reduction: one ply less at a node with no hash move and 4 or more plies left             | 9x9   | 48.8% of 2,254 games, -8 &pm; 14 Elo  | H0             | no   |
| Deeper late move reductions: two plies, not one, from the sixth move on with 6 or more plies left           | 9x9   | 50.6% of 4,000 games, +4 &pm; 11 Elo  | no decision    | no   |

After pondering, the regrown books and the swap table reached `main`, the
match was played again against that `main` (aspiration windows on against
off, same binary, same settings):

| Board | Result (aspiration windows' score)    | SPRT [0, 10]                |
| ----- | ------------------------------------- | --------------------------- |
| 9x9   | 51.2% of 4,000 games, +8 &pm; 11 Elo  | no decision (cap, LLR 1.47) |
| 10x10 | 52.6% of 2,350 games, +18 &pm; 14 Elo | H1 (better)                 |

On 9x9 the gain is smaller and not proven on its own; with the first match,
7,680 games in all, it comes to about +10 Elo.

Aspiration windows now win where they could not before, most likely because
the networks give steadier scores from one iteration to the next, so a
narrow window around the last score rarely fails and most iterations search
less. The engine
keeps them on by default (`SearchOptions::default` in
`engine/src/search.rs`), so the command line, the play page and the BGA
extension all use them.

Threat extensions lose badly in Connect Four. The search already looks one
ply further when a move leaves the opponent a single legal reply (a forced
block), which covers the threats that matter at once; a threat higher up the
board can wait many moves, and extending every such move costs whole plies
of depth elsewhere. The history heuristic already orders moves well on
boards with ten columns or fewer, so killer moves add nothing, and internal
iterative reduction gave up more depth than it saved.
Killers stay as an option (`killers=on`) for later tests; the other three
were removed.

## Several threads (lazy SMP)

`threads=N` searches one position on N threads that share one hash table
(`--search default,threads=4`). The first thread keeps the time or node
limit and its move is played; the others search the same position on their
own, half of them one ply deeper each iteration, and stop when the first
thread finishes. They never talk to each other except through the table:
whatever one thread stores, the others find. This is the "lazy SMP" scheme of
chess engines, simple and hard to beat.

Each table slot is two 64-bit words read and written with relaxed atomics,
the entry and the key XORed with it, so threads share it without locks; a
slot two threads wrote at once fails the key check and reads as empty
(`engine/src/tt.rs`). On one thread the search is unchanged: the test that
pins the `classic` search's node counts still passes.

Four threads against one, swap rule, 0.1 seconds a move, games played one
at a time so each side had the machine to itself:

| Board | Four threads score | Wins, losses, draws | Elo         | SPRT [0, 10] |
| ----- | ------------------ | ------------------- | ----------- | ------------ |
| 9x9   | 62.5% of 376 games | 234, 140, 2         | +89 &pm; 36 | H1 (better)  |
| 10x10 | 62.1% of 380 games | 236, 144, 0         | +86 &pm; 36 | H1           |

`c4 bench --size 9x9 --time 2`, after six centre discs: one thread searched
2.2 million nodes a second and reached depth 17; four threads 9.0 million a
second and depth 18. Most of the gain is not the extra ply: the helpers fill
the table with results the first thread would otherwise have to search.

Threads help the command line (`c4 play`, `c4 analyze`, `c4 bench`) and
anything else run natively. The [play page](/play) and the
[BGA extension](../getting-started/bga-extension.md) run the engine as
WebAssembly on one thread, where the option is ignored. Searches with
several threads are not reproducible (which thread stores first changes from
run to run), so book building and tuning stay on one thread a position and
spread positions over the cores instead. With `--nodes`, the limit counts
the first thread's nodes.

## Connect Four pruning

Some moves need no search at all:

- **Take an immediate win.**
- **Recognise a double threat as lost**: if the opponent has two cells that
  each win at once, no move saves the game.
- **Play a forced block without spending depth**: when the opponent threatens
  to win at once, the only move is to block, and it does not count against
  the search depth.
- **Play a forced move at once** (`forced`): when only one move does not
  lose at once, usually a block, the root searches that move alone, and on a
  clock only to depth 8 for its score. Before this, a forced block still got
  the full time for a move, 6 to 11 seconds at BGA's 180 + 5 clock, because
  the search kept going over the other moves to prove they lose.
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

## The endgame solver in play

Late in a game on the big boards, the evaluation can still talk the search
out of a won or drawn ending: in self-play, the search alone at 100,000
nodes a move (about 0.05 seconds) played a losing move in a few of every
hundred 9x9 and 10x10 positions with 36 to 48 empty cells that the solver
proved won or drawn.

With `endgame` on, once few enough cells are empty the search first runs the
win/draw/loss solver on half of the move's time or nodes:

- **Won or drawn:** it also proves which moves keep that result, and the
  search then chooses only among them (or plays the only one).
- **Lost:** every move loses, so the search chooses freely, which picks the
  slowest loss.
- **Not proven in time:** the search runs as usual on the rest of the
  budget, so the solver's attempt never adds to the move's time. The solver's table (64 MB, 16 MB in the browser) keeps what it
  proved, so the next move usually finishes.

The thresholds come from how fast the solver proves self-play positions from
an empty table on one core:

| Board | Empty cells | Positions | Proven | Time, half of them | Time, nine in ten |
| ----- | ----------- | --------- | ------ | ------------------ | ----------------- |
| 9x9   | 32          | 26        | all    | 1 ms               | 15 ms             |
| 9x9   | 36          | 28        | all    | 6 ms               | 0.09 s            |
| 9x9   | 40          | 29        | all    | 0.07 s             | 0.9 s             |
| 9x9   | 44          | 30        | 29     | 0.6 s              | 4.6 s             |
| 10x10 | 40          | 26        | all    | 2 ms               | 0.06 s            |
| 10x10 | 44          | 26        | all    | 0.04 s             | 0.9 s             |
| 10x10 | 48          | 26        | 25     | 0.5 s              | 4.4 s             |

So nine in ten proofs at the threshold take under a second. `auto` (the
default) switches on at 44 empty cells on 10x10 and 36 on every other size,
which on 6x7 means from the seventh move. `c4 analyze` names
the proven result (`(endgame solver: win)`), and the browser engine reports
it as `proven`.

Against the same engine with `endgame=off`, 0.1 seconds a move, swap rule,
4,000 games each:

| Board | Score with the solver | Elo      |
| ----- | --------------------- | -------- |
| 9x9   | 51.4%                 | +10 ± 11 |
| 10x10 | 50.8%                 | +5 ± 11  |

Neither match reached a decision on its own (both sizes together, 8,000
games, come to about +8 ± 8). It is on by default anyway: it never changes a
move unless it has proved that the move keeps a win or a draw, so its only
cost is time, and at 0.1 seconds a move it has the least of it. On BGA's
clocks the solver gets several times longer per move and proves positions
earlier.

`Engine::clear` empties the solver's table too, so book builds and matches
with `--nodes` stay the same on any number of threads.

```sh
./target/release/c4 analyze --size 9x9 --search default,endgame=40 --time 1 \
    --moves 8,3,9,9,1,4,5,5,4,4,6,7,4,5,5,7,8,7,7,5,3,5,3,5,5,6,6,6,3,3,6,7,7,3,1,4,4
```

## Speed and depth

On one core of the build machine, 1 second per position (measured before
late move reductions, which reach about one or two plies deeper in the same time):

| Size  | Nodes per second   | Depth from the empty board |
| ----- | ------------------ | -------------------------- |
| 6x7   | 3 to 3.5 million   | 14 plies                   |
| 8x9   | 2.5 to 3 million   | 12                         |
| 9x8   | 2.6 to 3 million   | 13 to 14                   |
| 9x9   | 2.5 to 3 million   | 13                         |
| 10x10 | 2.6 to 2.9 million | 12 to 13                   |

Measure it on your own machine:

```sh
./target/release/c4 bench --time 1
```

On its own the search does not know the 6x7 opening theory: from the empty
6x7 board it sometimes prefers a non-centre first move at short depths. The
[opening book](../opening-book/overview.mdx) covers that.
