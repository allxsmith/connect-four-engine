---
title: Preparing for one opponent
description: How c4 prep learns an opponent's lines from their past games and steers into their slips, and what it was measured to gain.
---

The opening book plays the best move it knows against anyone. Against one
opponent whose games you have, you can do better: where they always answer a
position the same way, and that answer is a slip, steer the game there.
`c4 prep` does this from a file of their past games.

## How it works

1. **Read their games.** Each game is one line: the board, the opening rule,
   which seat the opponent had, and the actions (columns from 1, `swap` or
   `keep`). `c4 prep import` turns a BGA replay log into such a line.
2. **Learn their habits.** Every position they faced counts how often they
   chose each action. Mirror images count together.
3. **Value the tree.** From the start position, the prep looks for our best
   action, assuming the opponent plays as they did before where they have been
   seen (weighted by how often, with a little weight left for the best move),
   and plays well everywhere else. Positions off their lines are valued by a
   search, or by the opening book where it covers them.
4. **Keep only safe steers.** A prepared action replaces the book's choice
   only where it gains at least `--margin` (3 points of expected score by
   default) against this opponent, and costs at most `--risk` (6 points) if
   they play well instead.

The result is a small file of prepared actions. With `--prep` they replace the
engine's choice in those positions, and every other move is the engine's own.

## Commands

```sh
# One game from a BGA replay log (the "Replay log" text, copied to a file)
c4 prep import --log table.txt --opponent "Their name" --size 9x9 --rule swap \
  --table 123456789 --out dad.games

# Their costliest moves, worst first
c4 prep slips --games dad.games --size 9x9 --rule swap

# The prep itself
c4 prep build --games dad.games --size 9x9 --rule swap --out dad-9x9.prep

# Measure it: the same games with and without the prep, paired by seed
c4 prep test --prep dad-9x9.prep --size 9x9 --rule swap --games 200 \
  --opp-weights tuned --opp-eval net --opp-book builtin --opp-time 0.05
```

`c4 prep history` plays games against a stand-in opponent to make a practice
games file, and `--opp-replay GAMES` in `c4 prep test` has the stand-in replay
the real opponent's recorded answers wherever the game reaches them.

## What it was measured to gain

Measured on 9x9 with swap against stand-in opponents (our engine at 200,000
nodes a move; the prep built from the stand-in's past games, then tested on new
games, each played with and without the prep from the same seed):

| Stand-in                                                                 | History  | With the prep | Without | Difference               |
| ------------------------------------------------------------------------ | -------- | ------------- | ------- | ------------------------ |
| Repeats itself: our engine at 100,000 nodes, 3% random moves             | 60 games | 95.2%         | 43.2%   | +52.0 ± 6.1 (300 pairs)  |
| Varies: our engine at 0.05 s a move, 6% random moves                     | 60 games | 79.2%         | 78.2%   | +1.0 ± 7.3 (200 pairs)   |
| The same, with more of its games                                         | 260 games | 76.7%        | 76.0%   | +0.7 ± 5.4 (300 pairs)   |
| The first prep used against a different opponent (hand-made, depth 12)   | n/a      | 68.0%         | 79.5%   | −11.5 ± 5.5 (100 pairs)  |

So the prep pays off against an opponent that answers the same position the
same way, as an engine with a fixed depth or node count does, and gains
nothing measurable against one that varies, even with four times as many of
its games. `c4 prep build` reports the gain it expects from the past games;
against a varying opponent that figure is too hopeful, so trust `c4 prep test`. Used against anyone else it can
cost: one prepared swap decision fitted to the first stand-in lost 23 points
in the second seat against another. Use a prep only against the opponent it
was built for.
