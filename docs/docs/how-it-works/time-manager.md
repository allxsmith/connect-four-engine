---
title: Time manager
description: How the engine turns a BGA clock into a budget for each move without ever losing on time.
---

BGA plays with a time bank per player plus extra time added after each move.
The time manager (`engine/src/clock.rs`) turns that clock into a budget for
one move.

```sh
./target/release/c4 play --size 9x9 --rule swap --clock 180+5
```

`--clock 180+5` is 180 seconds in the bank and 5 seconds added per move; a
plain number (`--clock 300`) means no increment.

## The budget

- The bank is spread over the moves the engine still expects to make, and
  most of the increment is added on top.
- The search has a **soft limit**: it does not start a new iteration of
  iterative deepening that it is unlikely to finish.
- It has a **hard limit** that it always stops at, which keeps a reserve in
  the bank, so the engine cannot lose on time.
- [Pondering](./pondering.md) does not change the budget: it makes the
  search reach deeper inside it.
- `--overhead` (seconds) is held back on every move for the browser and the
  network, for when the engine plays through a web page.

## Hard moves get more time

Some moves decide the game and some play themselves. After each iteration of
iterative deepening, the smart time manager (`MoveTimer` in
`engine/src/clock.rs`, search option `tm`, off by default) can decide whether
to start another:

- A move of normal difficulty stops starting iterations at 90% of the soft
  limit (`tm-base`). The plain rule stopped at 60%, which left about a third
  of the clock unused at the end of a typical 9x9 or 10x10 game.
- **Best move changing** between iterations means the position is unclear:
  up to about twice the normal time.
- **Score falling** since the engine's own last move means something went
  wrong: up to half as long again.
- **Best move standing** for four or more iterations: 15 to 30% less.
- **Only one legal move**: a short search for the score, then play it.
  With or without `tm`, a forced block gets the same treatment (see
  [Search](./search.md#connect-four-pruning)).
- It never starts an iteration that the hard limit would cut short, because a
  cut iteration is thrown away. It guesses the next iteration's cost from how
  much longer the last one took than the one before.

All together a move gets between 0.4 and 2.5 times the normal time, and never
more than the hard limit, so the reserve in the bank stays.

`--search default,tm=on` turns it on. It is off by default because it stopped
winning once aspiration windows joined the search (see below), so the engine
uses the plain rule: stop starting iterations at 60% of the soft limit.

### Measured

Smart time against the plain rule, same engine otherwise (tuned network,
built-in book, one thread each), swap opening, random openings, on a 6 s +
0.15 s clock (a scaled-down BGA real-time clock, so thousands of games fit in
a few hours):

| Board | Games | Score | Elo      | Sequential test [0, 15]                      |
| ----- | ----- | ----- | -------- | -------------------------------------------- |
| 9x9   | 1,926 | 52.3% | +16 ± 15 | passed (LLR 2.98)                            |
| 10x10 | 2,000 | 51.4% | +10 ± 15 | no decision at the 2,000-game cap (LLR 0.64) |

On 9x9, the Arena board, the gain is proven. On 10x10 smart time came out
ahead too but not by enough to prove it on its own; over both boards together
it is about +13 Elo (± 11).

Retested after pondering and the regrown books landed, with both sides
pondering as they do on BGA (two threads each, the new books and the swap
table):

| Board | Games | Score | Elo      | Sequential test [0, 15]                      |
| ----- | ----- | ----- | -------- | -------------------------------------------- |
| 9x9   | 1,200 | 51.1% | +8 ± 20  | no decision at the 1,200-game cap (LLR 0.07) |
| 10x10 | 1,200 | 52.3% | +16 ± 20 | no decision at the 1,200-game cap (LLR 1.72) |

Smart time stays ahead on both boards with pondering on, about +12 Elo (± 14)
together, though neither run proves it alone.

Retested again once [aspiration windows](./search.md#search-tricks-round-two)
became the default, same setup:

| Board | Games | Score | Elo            |
| ----- | ----- | ----- | -------------- |
| 9x9   | 944   | 46.9% | about -21 ± 22 |
| 10x10 | 534   | 48.8% | about -8 ± 29  |

With aspiration windows, smart time loses on 9x9, the Arena board, and does
no better than the plain rule on 10x10, so it is off by default. It spends
about 9% more of the clock per 9x9 game than the plain rule; why that no
longer pays is still open.

```sh
./target/release/c4 match --size 9x9 --rule swap --clock 6+0.15 --sprt 0,15 \
    --a tuned --b tuned --a-search default,tm=on --b-search default
```

## In matches

Engine matches can run on clocks too, to test the time manager the way BGA
would use it:

```sh
./target/release/c4 match --size 9x9 --rule swap --pairs 10 --clock 60+1
```

The tests parse clocks, check that every budget fits inside the bank, and
play clocked games to the end without losing on time.
