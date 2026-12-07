---
title: Self-play tuning
description: How the evaluation weights were fitted to self-play results and tuned on match results, with every run and result.
---

The evaluation is a weighted sum of 16 features (`engine/src/eval.rs`), each counted
for Red minus Yellow, with an opening and an endgame weight per feature. Because it is linear in the weights, the weights can be
fitted to game results by logistic regression, the method chess programmers
call Texel tuning. Each board size gets its own weights (`engine/src/tuned.rs`).

## The features

The [evaluation page](./evaluation.mdx) lists the 16 features and what each
counts.

The first ten are the stage 1 evaluation split into separate terms: with the
`handmade` preset the new code gives exactly the old scores, which a test
checks on thousands of random positions. The next four came with the first
round of tuning, the last two with the second.

Each feature has two weights. With `n` discs on a board of `c` cells the
score is `(open . f * (c - n) + end . f * n) / c`, so the opening weights
count early and the endgame weights late (a "tapered" evaluation, as in
chess engines). Equal pairs give a flat (untapered) evaluation, and the first round's
weights are equal pairs.

## The method

1. `c4 tune gen`: the engine plays itself from random openings (2 to 8 random
   discs), 30,000 nodes a move, with a 2% chance of a random safe move to
   widen the positions seen. Every quiet position (neither side can win at
   once) is saved with its features and the final result. Each game has its
   own random generator and the file lists games in order, so the same seed
   gives the same file on any number of threads.
2. `c4 tune fit`: the expected result of a position is `sigmoid(k * eval)`.
   The scale `k` is fitted for the starting weights and then held, and every
   weight is fitted with Adam on the mean squared error, keeping the weights
   with the best error on a held-out tenth of the data. Weights are rounded
   to integers, so the starting weights are scaled by 4 first for finer steps.
3. The fitted weights play the old ones in paired matches (`c4 match`): each
   random opening is played twice with the seats exchanged.
4. Repeat with games played by the new weights, until the fit stops moving.

## The runs

![A tuning run on 9x9 in the terminal](/img/screenshots/tune-9x9.png)

| Size  | Rounds | Games  | Positions | Error before              | Error after |
| ----- | ------ | ------ | --------- | ------------------------- | ----------- |
| 9x9   | 2      | 32,000 | 1,372,829 | 0.2246                    | 0.1992      |
| 10x10 | 2      | 24,000 | 1,155,996 | 0.2152 (from 9x9 weights) | 0.2104      |
| 8x9   | 1      | 10,000 | 388,053   | 0.2047 (from 9x9 weights) | 0.1975      |
| 9x8   | 1      | 10,000 | 407,583   | 0.1959 (from 9x9 weights) | 0.1945      |
| 6x7   | 1      | 10,000 | 254,698   | 0.1846 (from 9x9 weights) | 0.1568      |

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

## Round 2: 9x9 and 10x10

Asked to push the two big boards further, four things were tried. Each kept
only what won a fair match against the round 1 weights (swap rule, 0.1
seconds a move, no book, paired games with seats exchanged).

1. **More, deeper data.** 20,000 new 9x9 games at 40,000 nodes a move
   (863,485 positions), stored as whole positions this time
   (`C4TUNE02`), so features can change without playing the games again.
2. **New features** (`near`, `w2_good`): the fit barely used them (validation
   error 0.19438 without them, 0.19432 with them).
3. **Opening and endgame weights**: the error fell to 0.18847, by far the
   biggest drop. The fitted weights tell a clear story: a threat is worth
   little early and a great deal late (`threat_bad` 31 then 687), stacked
   threats the other way round, the side to move has an edge early and
   is worse off late (`tempo` 214 then -117), and the zugzwang indicator
   triples in value. But in play it scored only 51.4% against round 1
   (202, 191, 7 in 400 games): a better fit to game results is not the same
   as better moves.
4. **SPSA** (`c4 tune spsa`, `engine/src/spsa.rs`): starting from that fit, 6,000
   iterations of two game pairs at 20,000 nodes a move (24,000 games), each
   nudging every weight up or down at random and moving towards whichever
   side won. This is what helped:

| Weights                                  | Board | Opponent | Games | Score | Wins, losses, draws |
| ---------------------------------------- | ----- | -------- | ----- | ----- | ------------------- |
| tapered Texel fit                        | 9x9   | round 1  | 400   | 51.4% | 202, 191, 7         |
| SPSA                                     | 9x9   | round 1  | 800   | 53.4% | 424, 370, 6         |
| SPSA, 0.3 s a move                       | 9x9   | round 1  | 200   | 51.0% | 102, 98, 0          |
| SPSA (9x9 weights)                       | 10x10 | round 1  | 600   | 53.5% | 320, 278, 2         |
| SPSA tuned again on 10x10 (20,000 games) | 10x10 | round 1  | 400   | 50.5% | 201, 197, 2         |

The 9x9 SPSA weights now serve both 9x9 and 10x10. A second SPSA run on
10x10 itself did no better, so it was not kept, and the 10x10 data
generation was stopped early for the same reason. The gain is about +20 Elo,
small next to round 1's +80 to +90: the evaluation is close to what these
features can say, and new knowledge (more of the zugzwang theory) or a
different kind of evaluation is where the next real gain is.

![The round 2 weights against round 1](/img/screenshots/round2-ship.png)

Commands for round 2:

```sh
c4 tune gen --size 9x9 --games 20000 --nodes 40000 --threads 4 --seed 901 --out d9x9_v2a.bin
c4 tune fit --size 9x9 --data d9x9_v2a.bin --start tuned            # tapered (add --flat for one weight per feature)
c4 tune spsa --size 9x9 --start "<tapered fit>" --iterations 6000 --pairs 2 --nodes 20000 --lr 0.15 --threads 4 --seed 31
```

## What the round 1 fits say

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

Round 1 weights against the stage 1 hand-made evaluation, 0.1 seconds a move,
swap rule, no book, paired games with seats exchanged:

| Board | Games | Tuned scores | Wins, losses, draws | Elo (95% range) |
| ----- | ----- | ------------ | ------------------- | --------------- |
| 9x9   | 400   | 61.5%        | 245, 153, 2         | +81 (46 to 116) |
| 10x10 | 400   | 62.7%        | 250, 148, 2         | +91 (56 to 126) |
| 8x9   | 200   | 59.2%        | 118, 81, 1          | +65 (16 to 114) |
| 9x8   | 200   | 59.2%        | 118, 81, 1          | +65 (16 to 114) |
| 6x7   | 200   | 50.2%        | 91, 90, 19          | +2 (-44 to 48)  |

The whole stage 3 engine (both rounds and the rebuilt book) against the
engine on main before it (hand-made evaluation, stage 2 book), same settings
but with books:

| Board | Games | Stage 3 scores | Wins, losses, draws | Elo (95% range)  |
| ----- | ----- | -------------- | ------------------- | ---------------- |
| 9x9   | 400   | 66.2%          | 263, 133, 4         | +117 (81 to 153) |
| 10x10 | 400   | 67.1%          | 268, 131, 1         | +124 (88 to 160) |

## Next

- New features are where most of the gain is: more of the zugzwang theory
  (claimeven and follow-up on odd-height boards) is the obvious place.
- Longer SPSA runs at deeper searches could add a little more, at a few
  hours of games each.
- The neural network stage can start from these positions as training data.
