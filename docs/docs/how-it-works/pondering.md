---
title: Pondering
description: How the engine keeps thinking on the opponent's time, how that work feeds its next move, and how much it gains.
---

While the opponent is thinking, the engine would otherwise sit idle. With
**pondering** it keeps searching on the opponent's time, and its next search
starts from what it found, so it plays deeper replies on the same clock.

Pondering is on by default in the [command line](../cli/commands.md#play),
on the [play page](/play) and in the
[BGA helper](../getting-started/bga-extension.md#thinking-on-the-opponents-time).

## How it works

Every search writes what it learns into the transposition table: for each
position, the best move and a bound on its value. Pondering is one more
search into the same table, run while the opponent is to move:

1. After the engine moves, it starts a search of the position the opponent
   now faces, in the background (`Engine::ponder_start`).
2. When the opponent's move arrives, the engine stops that search
   (`Engine::ponder_stop`) and starts its own. It keeps the table's age, so
   nothing the ponder found is treated as old.
3. Its own search finds the ponder's entries for the position after the
   reply and the lines under it, and its iterative deepening reaches the same
   depths far sooner.

How much that helps depends on which reply the opponent plays. A search
proves the best reply with full windows, but every other reply only up to
the bound that refutes it. When the opponent plays the reply the ponder
expected, the next search starts about five plies deeper (in the tests,
depth 15 instead of 10 on the same 20,000 nodes). After any other reply it
gains little.

### Modes

| Mode      | What the ponder searches                                                                                                                                                           |
| --------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `on`      | The opponent's position, as one search. The default.                                                                                                                               |
| `predict` | Only the position after the reply the engine expects (the best move in the table), as chess engines ponder. More depth when the guess is right, nothing to reuse when it is wrong. |
| `wide`    | The opponent's three best replies, picked with a short search, each deepened in turn one ply at a time, so whichever of them is played was searched with a full window.            |
| `off`     | Nothing.                                                                                                                                                                           |

## How much it gains

Matches of 400 games (200 openings, each played with the seats exchanged) on
9x9 with the swap rule at 0.1 s a move, unless the row says otherwise, with
the same engine on both sides, one
pondering and one not. Each pondering engine had a core of its own to think
on, as it would on a computer playing on BGA. Elo with its 95% margin:

| Pondering side                  | Against      | Score | Elo      |
| ------------------------------- | ------------ | ----- | -------- |
| `on`                            | no pondering | 53.5% | +24 ± 34 |
| `predict`                       | no pondering | 56.9% | +48 ± 34 |
| `wide`                          | no pondering | 53.1% | +22 ± 34 |
| `predict`                       | `on`         | 49.0% | −7 ± 34  |
| `on`, 10x10                     | no pondering | 56.8% | +47 ± 34 |
| `on`, clock 6+0.1 s (200 games) | no pondering | 56.2% | +44 ± 49 |

Pondering with the default `on` is worth about +25 to +45 Elo. All three
ways gain, and none clearly beats the others: `predict` against `on`
directly is level. `on` is the default because it never wastes the
opponent's time on a wrong guess, and it is the simplest to run in the
browser.

## When it runs

- **Only in timed games.** With a fixed number of nodes or a fixed depth a
  move, the extra search would change nothing but the result's
  reproducibility, so `c4` ponders only with `--time` or `--clock`.
- **Only on the opponent's time.** The engine's own search always stops the
  ponder first, and so do a new game, `clear` and the swap or pie decision.
- **In the browser,** the engine runs on one thread, so the ponder runs in
  short slices (250 ms) with a pause in between, and stops the moment the
  engine is asked for a move. Each slice picks up from the depth the last one
  reached. It also stops after five minutes, or when the position is solved.
- **In the BGA helper,** only while the helper is switched on for that game,
  and only on the opponent's turn. The option **Think on the opponent's
  time** switches it off.

## Using it

```sh
# Ponder while you think (the default).
./target/release/c4 play --size 9x9 --rule swap --clock 180+5
# No pondering.
./target/release/c4 play --size 9x9 --rule swap --clock 180+5 --no-ponder
# A match: one side ponders, the other doesn't.
./target/release/c4 match --size 9x9 --rule swap --pairs 200 --time 0.1 \
    --a tuned --b tuned --a-ponder on --b-ponder off
```

`--ponder` sets the mode for `play` and `selfplay` (on by default), and for
both sides of a `match`; `--a-ponder` and `--b-ponder` set one side each. In
a match pondering is off unless a flag asks for it, so a match measures only
what its flags name. A match where either side
ponders plays half as many games at once as there are cores (unless
`--threads` says otherwise), so each pondering engine has a core to think on.

In the WebAssembly build, `ponder SIZE RULE MS ACTIONS...` runs one slice;
see [Play in the browser](../getting-started/play-in-browser.md).

The tests (`engine/tests/ponder.rs`, the web crate's tests and the
extension's) check that the next search is deeper after a ponder, that slices
continue each other, that every way of stopping stops it, and that whole
timed games with pondering play to the end.
