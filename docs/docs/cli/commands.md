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

## analyze

Search one position and print the best move, its score and the principal
variation.

```sh
./target/release/c4 analyze --size 6x7 --moves 4455 --time 2
./target/release/c4 analyze --size 6x7 --moves 444 --wdl
```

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
./target/release/c4 match --size 9x9 --rule swap --pairs 100 --time 0.1 --threads 4 \
    --a tuned --b handmade
./target/release/c4 match --size 9x9 --rule swap --pairs 20 --time 0.05 \
    --a tuned --b "tuned,zugzwang=150"
./target/release/c4 match --size 9x9 --rule swap --pairs 20 --time 0.1 \
    --a tuned --b tuned --b-book none
```

`--a` and `--b` take a weight set (`tuned`, `handmade`, `plain`) with
optional overrides; see [Evaluation](../how-it-works/evaluation.mdx#weights).
`--clock` plays the match on clocks instead of a fixed time.

## book

Work with the [opening book](../opening-book/overview.mdx).

```sh
./target/release/c4 book info
./target/release/c4 book probe --size 9x9 --moves 5,5,4
./target/release/c4 book build --size 9x9 --full 3 --tree 6 --plan-tree 8 --depth 16
./target/release/c4 book copy --book engine/book/opening.c4b --from /tmp/9x9.c4b --size 9x9
```

`info` prints every section's size and the chosen pie and swap openings,
`probe` shows the book move and every reply's score, `build` adds positions
([Building the book](../opening-book/building.md)), and `copy` replaces whole
size sections from another book file.

## tune

Generate self-play data and fit the evaluation to it.

```sh
./target/release/c4 tune gen --size 9x9 --games 2000 --threads 4 --out d9x9.bin
./target/release/c4 tune fit --size 9x9 --data d9x9.bin --start tuned
./target/release/c4 tune spsa --size 9x9 --iterations 2000 --nodes 20000 --threads 4
```

[Self-play tuning](../how-it-works/tuning.md) explains the method and every
run so far.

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
