---
title: CLI overview
description: The c4 command line at a glance, with the commands you will use most.
---

Everything the engine does is a `c4` command. Run them from the repository
root after `cargo build --release`, or use the `c4` from a
[release download](../getting-started/download.md) (then it's `./c4`, not
`./target/release/c4`).

```sh
# Play against it on the Arena setup (9x9, swap rule), 1 second a move
./target/release/c4 play --size 9x9 --rule swap --you first --time 1

# The same on a BGA-style clock: 3 minutes in the bank plus 5 seconds a move
./target/release/c4 play --size 9x9 --rule swap --clock 180+5

# Analyse a position (columns from 1; comma separated, or digits up to 9 columns)
./target/release/c4 analyze --size 6x7 --moves 4455 --time 2

# Watch it play itself
./target/release/c4 selfplay --size 10x10 --rule swap --games 4 --time 0.2 --random 2

# What the opening book says about a position
./target/release/c4 book probe --size 9x9 --moves 5,5,4
```

## Conventions

- **Sizes** are rows x columns, as BGA writes them: `6x7`, `8x9`, `9x8`,
  `9x9`, `10x10`.
- **Columns** are numbered from 1.
- **Move lists** are comma separated (`4,4,5,10`) or, up to 9 columns, plain
  digits (`445`).
- **Clocks** (`--clock`) are seconds in the bank, plus seconds added per
  move, as on BGA: `180+5`.

## Common options

| Option                       | What it does                                                                                               |
| ---------------------------- | ---------------------------------------------------------------------------------------------------------- |
| `--hash MB`                  | Transposition table size (default 64).                                                                     |
| `--depth N`                  | Search to a fixed depth instead of a time.                                                                 |
| `--verbose`                  | Print the search's progress.                                                                               |
| `--book builtin\|none\|PATH` | The opening book: the built-in one by default. In a match, `--a-book` and `--b-book` set each side's book. |

- [Every command, with examples](./commands.md)
- [The full reference](./usage.md), generated from `c4 --help`
