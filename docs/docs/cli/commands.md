---
title: Commands
description: What each c4 command does, with examples.
---

The [reference](./usage.md) lists every flag. This page explains what each
command is for.

## play

Play a game against the engine.

```sh
./target/release/c4 play --size 9x9 --rule swap --you first --time 1
./target/release/c4 play --size 9x9 --rule swap --clock 180+5 --overhead 0.3
```

Type a column number to move, `swap` or `keep` when the opening rule asks,
`hint` for the engine's suggestion, or `quit`. See
[Play a first game](../getting-started/first-game.mdx).

With `--time` or `--clock` the engine keeps thinking while you do
([Pondering](../how-it-works/pondering.md)); `--no-ponder` switches that off,
and `--ponder predict` or `--ponder wide` picks another way.

## analyze

Search one position and print the best move, its score and the principal
variation.

```sh
./target/release/c4 analyze --size 6x7 --moves 4455 --time 2
./target/release/c4 analyze --size 6x7 --moves 444 --wdl
./target/release/c4 analyze --size 9x9 --moves 5,5,4 --time 5 --search default,threads=4
```

`--search default,threads=4` (on `play`, `analyze` and `bench` too) searches
on four threads that share one hash table
([Several threads](../how-it-works/search.md#several-threads-lazy-smp)).

Late in a game the search first runs the endgame solver, and `analyze` then
names the proven result, for example `(endgame solver: win)`. It starts at
36 empty cells (44 on 10x10); `--search default,endgame=off` turns it off and
`endgame=40` moves the threshold
([The endgame solver in play](../how-it-works/search.md#the-endgame-solver-in-play)).

On 9x9 and 10x10 the search scores positions with a small neural network;
`--eval classic` (on `play`, `analyze` and `bench` too) uses the weighted
features instead, and `--eval my.net` a network from `c4 tune net`
([Neural evaluation](../how-it-works/neural-eval.md)).

`--time`, `--depth` and `--solve` set how long it searches; `--solve` runs
until the result is exact. `--wdl` proves a 6x7 position won, drawn or lost
with the [solver](../how-it-works/search.md#solving-positions).

![Analysing a 9x9 position](/img/screenshots/analyze-9x9.png)

## selfplay

Watch the engine play itself.

```sh
./target/release/c4 selfplay --size 10x10 --rule swap --games 4 --time 0.2 --random 2
```

`--random N` starts each game from N random discs so the games differ;
`--show` prints every board.

## match

Play two evaluations against each other to measure a change. Games come in
pairs: each opening is played twice with the seats exchanged, which cancels
the first-move advantage.

```sh
# Quick check: fixed nodes a move, stop as soon as the result is clear.
./target/release/c4 match --size 9x9 --rule swap --nodes 20000 --sprt 0,10 \
    --a "tuned,zugzwang=150" --b tuned
# Fixed number of games at a fixed time a move.
./target/release/c4 match --size 9x9 --rule swap --pairs 100 --time 0.1 \
    --a tuned --b handmade
./target/release/c4 match --size 9x9 --rule swap --pairs 20 --time 0.1 \
    --a tuned --b tuned --b-book none
```

`--a` and `--b` take a weight set (`tuned`, `handmade`, `plain`) with
optional overrides; see [Evaluation](../how-it-works/evaluation.mdx#weights).
`--a-search` and `--b-search` (or `--search` for both) take a search: `default`
or `classic`, with options such as `lmr=off`; see
[Search options](../how-it-works/search.md#search-options).

`--a-eval` and `--b-eval` choose the evaluation (`net`, `classic` or a
network file). With the tuned weights the default is the size's network on
9x9 and 10x10; any other weights, and the other sizes, use the weighted
features.

```sh
# The network against the weighted features.
./target/release/c4 match --size 9x9 --rule swap --time 0.1 --sprt 0,10 \
    --a tuned --b tuned --b-eval classic
# A change to the search against the search before issue #22.
./target/release/c4 match --size 9x9 --rule swap --time 0.1 --sprt 0,10 \
    --a-search default --b-search classic --b tuned
```

`--clock` plays the match on clocks instead of a fixed time.

`--a-ponder` and `--b-ponder` (or `--ponder` for both) let a side think on
its opponent's time: `off` (the default in a match), `on`, `predict` or
`wide`. A match ponders only
with `--time` or `--clock`, and then plays half as many games at once as
there are cores. See [Pondering](../how-it-works/pondering.md).

A match uses every core unless `--threads` says otherwise. The openings all
come from one `--seed` and the threads take pairs from one queue, so the same
command plays the same games on any number of threads; with `--nodes` or
`--depth` the result itself is exactly reproducible. `--sprt elo0,elo1` stops
the match as soon as a sequential test decides, with `--pairs` as a cap; see
[Measuring a change](../how-it-works/testing.md#measuring-a-change).

## book

Work with the [opening book](../opening-book/overview.mdx).

```sh
./target/release/c4 book info
./target/release/c4 book probe --size 9x9 --moves 5,5,4
./target/release/c4 book grow --size 9x9 --state engine/book/state/9x9.c4b --depth 16 \
    --nodes 30000000 --hash 128 --budget 12000 --into engine/book/opening.c4b
./target/release/c4 book build --size 8x9 --full 3 --tree 6 --plan-tree 8 --depth 14
./target/release/c4 book copy --book engine/book/opening.c4b --from /tmp/9x9.c4b --size 9x9
```

`info` prints every section's size and the chosen pie and swap openings,
`probe` shows the book move and every reply's score, `grow` deepens the 9x9
and 10x10 sections best-first from a resumable state file (and a
`<state>.pending` file next to it while a build is under way; its searches
use the size's network unless `--eval classic` or `--eval PATH` says
otherwise), `build` adds
positions the older way used for the other sizes
([Building the book](../opening-book/building.md)), and `copy` replaces whole
size sections from another book file.

## swap

Build and inspect the [swap table](../opening-book/swap-table.md), the
measured results behind every pie and swap decision.

```sh
./target/release/c4 swap measure --size 9x9 --rule swap --state swap/9x9-swap.txt --games 24
./target/release/c4 swap measure --size 9x9 --rule swap --state swap/vsbook/9x9-swap.txt \
    --opponent book --select top:8 --rank-with swap/9x9-swap.txt --games 200
./target/release/c4 swap build --state swap/9x9-swap.txt,swap/vsbook/9x9-swap.txt \
    --book-opening 8x9:pie,8x9:swap,9x8:pie,9x8:swap --out engine/book/swap.txt
./target/release/c4 swap info --size 9x9 --rule swap
```

`measure` plays decision positions out (the engine with its book against
`--opponent nobook` or `book`, seats alternating) and saves the results to a
resumable state file. `--select` picks `all`, `close:K` (the K the book scores
closest to even), `abs:S` or `top:K` (the K best first-player openings so far,
ranked with any `--rank-with` state files too), and `--moves` names positions.
`build` merges state files into the table and chooses the openings;
`--book-opening` leaves a size and rule's opening to the book. `info` prints
the calibration, the opening and how many decisions differ from the book's.

Every command takes `--swap-table builtin|none|PATH`; in a match,
`--a-swap-table` and `--b-swap-table` set each side's.

## tune

Generate self-play data, fit the evaluation to it, or train a network on it.

```sh
./target/release/c4 tune gen --size 9x9 --games 2000 --threads 4 --out d9x9.bin
./target/release/c4 tune fit --size 9x9 --data d9x9.bin --start tuned --lambda 0.5
./target/release/c4 tune spsa --size 9x9 --iterations 2000 --nodes 20000 --threads 4
./target/release/c4 tune net --size 9x9 --data d9x9.bin --out my9x9.net --hidden 64 --epochs 12
```

`--lambda 0.5` fits to half the game's result and half the search's own
score for each position (the data files keep both). [Self-play
tuning](../how-it-works/tuning.md) explains the method and every run so far.
`tune net` trains a [neural evaluation](../how-it-works/neural-eval.md) on the
same data and writes it to a file that `--eval` reads.

## bench

Measure search speed on every size, or one.

```sh
./target/release/c4 bench --time 1
```

## perft

Count the positions reachable in N moves, to check the move generator.

```sh
./target/release/c4 perft --size 6x7 --depth 8
```

## --version

Print the engine's version, the same as the release it came from.

```sh
./target/release/c4 --version   # c4 0.1.0
```
