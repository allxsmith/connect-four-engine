# Self-play tuning (stage 3)

The evaluation is a weighted sum of 14 features (`src/eval.rs`), each counted
for Red minus Yellow. Because it is linear in the weights, the weights can be
fitted to game results by logistic regression, the method chess programmers
call Texel tuning. Each board size gets its own weights (`src/tuned.rs`).

## The features

| Name | What it counts |
|---|---|
| `w1`, `w2`, `w3` | four-cell windows holding 1, 2 or 3 discs of one colour only |
| `threat_bad`, `threat_good` | threat cells (an empty cell that would complete four) on a row of the owner's bad or good zugzwang parity, with no opponent threat lower in the column |
| `under_bad`, `under_good` | the same, but with an opponent threat lower in the column |
| `stacked`, `stacked_under` | a threat directly on top of another own threat (free, or under an opponent threat) |
| `centre` | discs weighted by how central their column is |
| `frozen` | threats directly above the playable cell, so the opponent cannot play in that column |
| `shadowed` | threats with another own threat lower in the column, not directly below |
| `tempo` | a constant for the side to move |
| `zugzwang` | one side has a free threat on its good parity and the other has none |

The first ten are the stage 1 evaluation split into separate terms: with the
`handmade` preset the new code gives exactly the old scores, which a test
checks on thousands of random positions. The last four are new.

## The method

1. `c4 tune gen`: the engine plays itself from random openings (2 to 8 random
   discs), 30,000 nodes a move, with a 2% chance of a random safe move to
   widen the positions seen. Every quiet position (neither side can win at
   once) is saved with its features and the final result.
2. `c4 tune fit`: the expected result of a position is `sigmoid(k * eval)`.
   The scale `k` is fitted for the starting weights and then held, and every
   weight is fitted with Adam on the mean squared error, keeping the weights
   with the best error on a held-out tenth of the data. Weights are rounded
   to integers, so the starting weights are scaled by 4 first for finer steps.
3. The fitted weights play the old ones in paired matches (`c4 match`): each
   random opening is played twice with the seats exchanged.
4. Repeat with games played by the new weights, until the fit stops moving.

## The runs

| Size | Rounds | Games | Positions | Error before | Error after |
|---|---|---|---|---|---|
| 9x9 | 2 | 32,000 | 1,372,829 | 0.2246 | 0.1992 |
| 10x10 | 2 | 24,000 | 1,155,996 | 0.2152 (from 9x9 weights) | 0.2104 |
| 8x9 | 1 | 10,000 | 388,053 | 0.2047 (from 9x9 weights) | 0.1975 |
| 9x8 | 1 | 10,000 | 407,583 | 0.1959 (from 9x9 weights) | 0.1945 |
| 6x7 | 1 | 10,000 | 254,698 | 0.1846 (from 9x9 weights) | 0.1568 |

9x9 started from the hand-made weights; the other sizes started from the
first 9x9 fit, so their "before" is already better than hand-made. The
second rounds on 9x9 and 10x10 moved the error by less than 0.0002 and the
second-round weights played the first-round ones evenly, so the fits have
converged for these features.

Commands, for 9x9 (the other sizes are the same with their size, seeds and
starting weights):

```sh
c4 tune gen --size 9x9 --games 16000 --nodes 30000 --threads 4 --weights handmade --seed 101 --out d9x9_r0.bin
c4 tune fit --size 9x9 --data d9x9_r0.bin --start handmade --scale 4 --lr 1.0
c4 tune gen --size 9x9 --games 16000 --nodes 30000 --threads 4 --weights "handmade,<round 1 fit>" --seed 102 --out d9x9_r1.bin
c4 tune fit --size 9x9 --data d9x9_r0.bin,d9x9_r1.bin --start "handmade,<round 1 fit>" --lr 1.0
```

## What the fits say

- **Threats dominate.** A free threat is worth about 250 to 350 (where a lone
  disc in a window is worth about 11), and two stacked threats roughly 400 to
  800 more. A threat with an opponent threat below it is worth a quarter to a
  third as much, close to the old divisor of 4.
- **Parity depends on the board.** On 6x7 a threat on the good row is worth
  almost six times one on the bad row, the classic odd/even rule. On 9x9 and
  9x8 the two are worth about the same (bad slightly more): with an odd
  number of rows, the second player's "follow-up" strategy (always answering
  in the same column) breaks, so the simple parity rule matters much less.
  On 10x10 and 8x9 the good row is worth more again.
- **New terms pay.** Frozen columns and the zugzwang indicator are worth as
  much as half a threat, and a shadowed threat (one hidden above another of
  your own) is worth less than nothing on top of being counted as a threat.
- **Three in a window without a threat is slightly negative**: once it is
  blocked or its cell is taken it means nothing, and the threat terms already
  count it when it is live.

## Results

RESULTS_TABLE

## Next

- SPSA on match results could tune past what the logistic fit sees (it
  optimises the error, not winning), at the cost of many more games.
- New features are where most of the gain is: more of the zugzwang theory
  (claimeven and follow-up on odd-height boards) is the obvious place.
- The neural network stage can start from these positions as training data.
