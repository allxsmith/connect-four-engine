---
title: The swap table
description: Measured results behind every pie and swap decision, and how the engine uses them.
---

Under [pie and swap](../variants/opening-rules.mdx) the game turns on one
decision: which colour is better after the opening discs. A wrong call hands
the opponent the better side before the real game starts. The swap table
(`engine/book/swap.txt`, compiled into the binary) holds what actually
happened when the engine played every one of those positions out, so the
decision rests on results rather than on an evaluation score.

## Why the book score was not enough

Before the table, the engine switched colours exactly when the
[opening book](./overview.mdx) scored the position below zero for Yellow, and
as the first player it picked the opening the book scored closest to zero.
But a score of zero is not an even game. Played out, positions the book
scores level are won by Red more often than not, and how much more depends
on the board, the rule and the opponent. On 9x9 swap the games come out even
where the book says about -29 for Red, not 0.

## What is in it

For every decision position on all five sizes (one disc for pie, three for
swap, mirror images counted once):

- **Measured results.** The engine, with its book, played each position out
  against two opponents: the engine without the book (an engine that knows
  nothing of these openings, like most opponents on BGA) and the engine with
  it. Seats alternate, so every position is played as Red and as Yellow
  equally often, at 40,000 nodes a move with the node count varied a little
  from game to game. Pie positions got 800 games each, swap positions at
  least 48, and the 16 best first-player openings on each board 400: 85,680
  games in all.
- **A calibration** per size and rule: a logistic fit from the book's score
  to Red's result, used where a position has few games. It counts as about
  20 games, so measured results soon take over.
- **The first player's opening** per size and rule.
- **A book fingerprint** per size and rule (see below).

| Size  | Pie opening | Swap opening                      |
| ----- | ----------- | --------------------------------- |
| 6x7   | 5           | the book's (1,1,2, a proven draw) |
| 8x9   | the book's  | the book's                        |
| 9x8   | the book's  | the book's                        |
| 9x9   | 8           | 9,1,3                             |
| 10x10 | 6           | 6,10,6                            |

On 8x9 and 9x8 the table's own openings did worse in the checks below than
the book's, so `c4 swap build --book-opening` leaves those to the book; the
table still makes the switch decision there.

## How the engine uses it

- **The second player** switches colours exactly when Red is expected to
  score more than half from the position: the measured results combined
  with the calibration, weighted by games.
- **The first player** plays the table's opening: of the best-measured
  positions, the one where the engine scores best whichever colour the
  opponent takes (the lower of its score as Red and as Yellow).
- **A proven book result always wins.** Where the book has solved the
  position (most of 6x7), the table is not used.
- **It belongs to one book.** The results hold only for the book they were
  measured with: a different book plays the openings differently, and in a
  check with a regrown 9x9 and 10x10 book the old table lost ground on 10x10
  swap. So the table records a fingerprint of the book for each size and
  rule, and where the engine's book no longer matches, it stands aside and
  the book-score rule decides until the table is measured again.
  `c4 swap info` says where that is the case.
- `--swap-table none` turns the table off and brings back the book-score
  rule; `--swap-table PATH` loads another table.

## What it is worth

Each result below is the new engine (with the table) against the engine
before it (`--swap-table none`), or each of them against the engine with no
book and no table, which knows nothing of these openings, like most
opponents on BGA. Matches at 0.05 s a move, 200 games each (120 on 6x7; 300
for the re-checked gauntlets), seats exchanged in every pair.

| Board and rule | Against the old engine | Same, random openings | New vs no-book | Old vs no-book |
| -------------- | ---------------------- | --------------------- | -------------- | -------------- |
| 9x9 swap       | 54.5%                  | 70.0%                 | 83.0%          | 59.0%          |
| 9x9 pie        | 91.0%                  | 72.0%                 | 76.5%          | 67.0%          |
| 10x10 swap     | 56.0%                  | 66.8%                 | 69.0%          | 59.5%          |
| 10x10 pie      | 95.5%                  | 71.0%                 | 77.0%          | 78.2%          |
| 9x8 swap       | 79.5%                  | 54.2%                 | 50.0%          | 54.5%          |
| 9x8 pie        | 85.8%                  | 60.4%                 | 72.8%          | 75.3%          |
| 8x9 swap       | 48.8%                  | 57.9%                 | 72.5%          | 63.3%          |
| 8x9 pie        | 46.5%                  | 52.5%                 | 56.8%          | 57.5%          |
| 6x7 swap       | 57.9%                  | 46.7%                 | 59.6%          | 47.5%          |
| 6x7 pie        | 76.7%                  | 55.8%                 | 32.5%          | 30.4%          |

"Random openings" places the opening discs at random, so only the switch
decision differs. With 200 games a score is good to about ±7 points, so the
gains on 9x9 and 10x10, the boards that matter most, are clear; 8x9 is level
with the old engine, and the small drops against the no-book engine on
10x10 pie and 9x8 are within the noise. (On 6x7 pie both engines lose to the
no-book engine, table or not.)

The log of every match is in the pull request that added the table
([#48](https://github.com/allxsmith/connect-four-engine/pull/48)).

## Building it

```sh
./target/release/c4 swap measure --size 9x9 --rule swap --state swap/9x9-swap.txt \
    --games 24 --opponent nobook
./target/release/c4 swap measure --size 9x9 --rule swap --state swap/9x9-swap.txt \
    --games 200 --select top:8 --rank-with swap/vsbook/9x9-swap.txt
./target/release/c4 swap build --state swap/9x9-swap.txt,swap/vsbook/9x9-swap.txt \
    --book-opening 8x9:pie,8x9:swap,9x8:pie,9x8:swap --out engine/book/swap.txt
./target/release/c4 swap info --size 9x9 --rule swap
```

`measure` plays positions out and saves the results to a state file every 100
games, so a run can stop and pick up where it left off. `--select top:K`
measures only the K best first-player openings so far, `close:K` the K the
book scores closest to even, and `--moves 2,2,5/8,3,3` named positions.
`build` merges state files into the table and picks the openings, and `info`
shows the calibration, the opening and how many decisions differ from the
book's. On 4 cores the whole table took about four hours.

After the opening book changes on a board, measure that board again and
rebuild: `build` records the fingerprint of the book it is given (`--book`, or
the built-in one), and until then the engine leaves that board's decisions
to the book score.
