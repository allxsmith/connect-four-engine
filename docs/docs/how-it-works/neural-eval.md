---
title: Neural evaluation
description: The small neural networks that score 9x9 and 10x10 positions inside the alpha-beta search, how they are trained and how much they gain.
---

On 9x9 and 10x10 the engine scores positions with a small neural network
(`engine/src/nnue.rs`, issues
[#27](https://github.com/allxsmith/connect-four-engine/issues/27) and
[#35](https://github.com/allxsmith/connect-four-engine/issues/35)) in place of
the [weighted features](./evaluation.mdx). It is the same idea as the NNUE
networks in chess engines: a network small and sparse enough to run at every
node of an alpha-beta search on one CPU core, with the search itself
unchanged.

The weighted features had stopped improving: round 3 of
[tuning](./tuning.md#round-3-search-backed-targets-issue-25), with twice the
data and search-backed targets, did not beat the weights already shipped. A
weighted sum can only add features up. The network can learn how they
combine, for example that a threat matters more when the cell under it is
about to fill.

## The network

- **Inputs:** 513 of them, each on or off. For every cell of the board (by its
  bit in the engine's [bitboards](./bitboards.mdx)): a Red disc, a Yellow
  disc, a cell that would complete four for Red, and the same for Yellow. One
  more input is on when Red is to move. A position switches on 30 to 60 of
  them.
- **Hidden layer:** 64 units, each the sum of the weight rows of the inputs
  that are on, clipped to between 0 and 1.
- **Output:** a weighted sum of the hidden units, read as Red's winning
  chances through `sigmoid(output)`.

At play time everything is in integers: the first layer's weights are scaled
by 127 and stored as 16-bit numbers, the second layer's by 64. The output is
divided onto the scale of the classic evaluation, so the search's margins and
the [endgame solver](./search.md#the-endgame-solver-in-play) work unchanged.
Each network is 66 KB, and both are built into the engine and the browser
module.

The search runs at the same speed with the network as with the weighted
features (about 2.5 million positions a second on one core, on 9x9 from the
empty board). In the browser it runs at about 85% of the speed: the module is
built with WebAssembly's 128-bit SIMD (`.cargo/config.toml`), which adds eight
weights at a time. Without SIMD the network made the browser engine almost
three times slower. Every current browser has SIMD: Chrome 91, Firefox 89 and
Safari 16.4 or later.

## Training

```sh
c4 tune gen --size 9x9 --games 40000 --nodes 40000 --threads 4 --seed 2501 --out d9_v3a.bin
c4 tune net --size 9x9 --data d9_v3a.bin --out engine/nets/9x9.net --hidden 64 --epochs 12 --threads 1 --seed 1
```

The data is the round 3 self-play data: every quiet position, its game's
result and the search's own score for it. The target is half of each
(`--lambda 0.5`), as in the [tuning](./tuning.md#the-method). Training uses
Adam on the squared error of `sigmoid(output)`, in batches of 1,024
positions, each one either as played or mirrored left to right at random,
and keeps the network with the lowest error on a held-out tenth of the data.
On 9x9 this takes about a minute on one core.

The 10x10 network needed more and deeper games
([#35](https://github.com/allxsmith/connect-four-engine/issues/35)). It is
trained on the round 3 games and on 20,000 more played with four times the search (160,000 nodes a move),
in five runs that can each be restarted on their own:

```sh
c4 tune gen --size 10x10 --games 25000 --nodes 40000 --threads 4 --seed 2601 --out d10_v3a.bin
for s in 2701 2702 2703 2704 2705; do
  c4 tune gen --size 10x10 --games 4000 --nodes 160000 --threads 4 --seed $s --out d10_deep_$s.bin
done
c4 tune net --size 10x10 --data d10_v3a.bin,d10_deep_2701.bin,d10_deep_2702.bin,d10_deep_2703.bin,d10_deep_2704.bin,d10_deep_2705.bin \
    --out engine/nets/10x10.net --hidden 64 --epochs 12 --threads 1 --seed 1
```

The deeper games take about half a second each on four cores, so the 20,000
took about three hours. No GPU is needed for any of it.

| Board                        | Positions | Weighted features, shipped | Weighted features, refitted | Network |
| ---------------------------- | --------- | -------------------------- | --------------------------- | ------- |
| 9x9                          | 1,767,648 | 0.0932                     | 0.0901                      | 0.0584  |
| 10x10                        | 1,247,862 | 0.0885                     | 0.0867                      | 0.0567  |
| 10x10, with the deeper games | 2,289,179 | 0.0896                     | 0.0878                      | 0.0613  |

The errors are on the same held-out tenth of the positions and the same
blended targets. The refitted features are the best the
[tuner](./tuning.md) finds on the same data; they still did not beat the
shipped weights in play.

## Results

Matches against the weighted features, with the same search, book and endgame
solver on both sides, swap rule, every opening played twice with the seats
exchanged:

| Board | Network                      | Time a move | Games | Result                    |
| ----- | ---------------------------- | ----------- | ----- | ------------------------- |
| 9x9   | 64 hidden                    | 0.1 s       | 1,176 | **+31 ± 20 Elo**, SPRT H1 |
| 9x9   | 64 hidden                    | 0.3 s       | 400   | **+55 ± 34 Elo**          |
| 9x9   | 128 hidden                   | 0.1 s       | 1,806 | +21 ± 16 Elo              |
| 10x10 | 64 hidden                    | 0.1 s       | 1,412 | −17 ± 18 Elo, SPRT H0     |
| 10x10 | 64, 24 epochs                | 0.1 s       | 400   | −30 ± 34 Elo              |
| 10x10 | 64, `--lambda 1`             | 0.1 s       | 400   | −17 ± 34 Elo              |
| 10x10 | 64, deeper games only        | 0.1 s       | 400   | −26 ± 34 Elo              |
| 10x10 | 64, round 3 and deeper games | 0.1 s       | 926   | **+39 ± 23 Elo**, SPRT H1 |
| 10x10 | 64, round 3 and deeper games | 0.3 s       | 400   | **+90 ± 35 Elo**          |

On 9x9 the network is a clear gain, and a larger one at a longer time a
move. 128 hidden units fit the data better (error 0.0478) but were no
stronger in play.

On 10x10 the first networks, trained on the round 3 games alone, all lost to
the weighted features, although each one fits the held-out positions far
better than they do. The round 3 games were too few (25,000 against 40,000
on 9x9) for a board with more cells, and too shallow. A network trained only
on the 20,000 deeper games lost too. The one trained on both sets together,
over 2.3 million positions, is the one that wins, and by more at a longer
time a move: it plays in the engine and the browser on 10x10. Every error is
higher on the combined data, the weighted features' too, because the deeper
games' targets are harder to fit. A lower error was no guide to strength on
10x10; only matches are.

## Using it

The networks are the default on 9x9 and 10x10 wherever the tuned weights are:
`c4 play`, `analyze`, `match` and the browser use them there, and the weighted
features on the other sizes. `--eval` chooses:

```sh
c4 analyze --size 9x9 --moves 5,5,4 --eval classic       # the weighted features
c4 match --size 9x9 --a tuned --b tuned --b-eval classic # network against features
c4 play --size 9x9 --eval my9x9.net                      # a network from c4 tune net
```

Any other weights (`--a handmade`, `--b "tuned,centre=30"` in a match) use the
weighted features, and so do `c4 tune gen` and `c4 tune spsa`, so the tuning
tools still measure weights.
