---
title: Neural evaluation
description: The small neural network that scores 9x9 positions inside the alpha-beta search, how it is trained, how much it gains, and why 10x10 keeps the weighted features.
---

On 9x9 the engine scores positions with a small neural network
(`engine/src/nnue.rs`, issue
[#27](https://github.com/allxsmith/connect-four-engine/issues/27)) in place of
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
The 9x9 network is 66 KB and is built into the engine and the browser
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

| Board | Positions | Weighted features, shipped | Weighted features, refitted | Network |
| ----- | --------- | -------------------------- | --------------------------- | ------- |
| 9x9   | 1,767,648 | 0.0932                     | 0.0901                      | 0.0584  |
| 10x10 | 1,247,862 | 0.0885                     | 0.0867                      | 0.0567  |

The errors are on the same held-out tenth of the positions and the same
blended targets. The refitted features are the best the
[tuner](./tuning.md) finds on the same data; they still did not beat the
shipped weights in play.

## Results

Matches against the weighted features, with the same search, book and endgame
solver on both sides, swap rule, every opening played twice with the seats
exchanged:

| Board | Network          | Time a move | Games | Result                    |
| ----- | ---------------- | ----------- | ----- | ------------------------- |
| 9x9   | 64 hidden        | 0.1 s       | 1,176 | **+31 ± 20 Elo**, SPRT H1 |
| 9x9   | 64 hidden        | 0.3 s       | 400   | **+55 ± 34 Elo**          |
| 9x9   | 128 hidden       | 0.1 s       | 1,806 | +21 ± 16 Elo              |
| 10x10 | 64 hidden        | 0.1 s       | 1,412 | −17 ± 18 Elo, SPRT H0     |
| 10x10 | 64, 24 epochs    | 0.1 s       | 400   | −30 ± 34 Elo              |
| 10x10 | 64, `--lambda 1` | 0.1 s       | 400   | −17 ± 34 Elo              |

On 9x9 the network is a clear gain, and a larger one at a longer time a
move. 128 hidden units fit the data better (error 0.0478) but were no
stronger in play.

On 10x10 every network lost to the weighted features, although each one fits
the held-out positions far better than they do. So 10x10 keeps the weighted
features for now. The likely causes are the data, not the network: the 10x10
games are fewer (25,000 against 40,000 on 9x9) over more cells, and the
search behind them reaches less deep on the bigger board, so a lower error on
these targets does not mean a better judge of the positions the search
meets. The next try is more and deeper 10x10 games.

## Using it

The network is the default on 9x9 wherever the tuned weights are: `c4 play`,
`analyze`, `match` and the browser use it there, and the weighted features on
the other sizes. `--eval` chooses:

```sh
c4 analyze --size 9x9 --moves 5,5,4 --eval classic       # the weighted features
c4 match --size 9x9 --a tuned --b tuned --b-eval classic # network against features
c4 play --size 9x9 --eval my9x9.net                      # a network from c4 tune net
```

Any other weights (`--a handmade`, `--b "tuned,centre=30"` in a match) use the
weighted features, and so do `c4 tune gen` and `c4 tune spsa`, so the tuning
tools still measure weights.
