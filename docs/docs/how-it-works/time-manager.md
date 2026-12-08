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

## In matches

Engine matches can run on clocks too, to test the time manager the way BGA
would use it:

```sh
./target/release/c4 match --size 9x9 --rule swap --pairs 10 --clock 60+1
```

The tests parse clocks, check that every budget fits inside the bank, and
play clocked games to the end without losing on time.
