---
title: Building the book
description: How the opening book is built, rebuilt and deepened, reproducibly.
---

The whole book is rebuilt by one script, `engine/book/build.sh`, run from the
repository root:

```sh
cargo build --release
sh engine/book/build.sh
```

On 4 cores the whole run takes about two and a half hours. `THREADS`, `OUT`
and `C4` in the environment change the thread count, the output file and the
binary it uses.

| Size     | Every position up to  | Depth there                               | Trees (both colours)                                 | Depth there                               |
| -------- | --------------------- | ----------------------------------------- | ---------------------------------------------------- | ----------------------------------------- |
| 9x9      | ply 3 (swap decision) | 17                                        | empty board to ply 4, own pie/swap openings to ply 6 | 15                                        |
| 10x10    | ply 3                 | 15                                        | empty board to ply 4, own openings to ply 5          | 14                                        |
| 8x9, 9x8 | ply 3                 | 13                                        | empty board to ply 4, own openings to ply 5          | 13                                        |
| 6x7      | ply 3                 | proven where the solver finishes, else 16 | empty board to ply 4, own openings to ply 5          | proven where the solver finishes, else 14 |

On 6x7, positions the solver cannot finish are then proven from their proven
children where possible, which is how the empty board itself is proven a win
for the centre column.

A "both-sides tree" follows the book move wherever the engine is to move and
every reply wherever the opponent is, once for each colour, so the engine
stays in book whichever colour it ends up with after a pie or swap.

## Extending it

Every `c4 book build` step adds to the file and skips positions already there
at the requested depth, so the book can be deepened a step at a time. Steps
can be rerun, deepened, or interrupted and resumed.

```sh
cargo build --release
./target/release/c4 book build --size 9x9 --full 3 --tree 6 --plan-tree 8 --depth 16
cargo build --release   # recompile so the binary carries the new book
./target/release/c4 book info
./target/release/c4 book probe --size 9x9 --moves 5,5
```

`c4 book build` writes to `engine/book/opening.c4b` unless `--out` says
otherwise, so run it from the repository root.

Builds are reproducible: each position gets a fixed-depth search (with an
optional node cap) and a cleared hash table, so the same command gives the
same file on any number of threads.

Every thread takes the next position from one shared queue. The "every
position up to ply 3" step puts all of its plies in a single queue, so no
thread waits for a ply to finish while another still has work. A tree has
to go ply by ply, because which children are added depends on the book
move found for their parent.

## After the evaluation changes

Rebuild a size from scratch into a new file and swap its section into the
book, leaving the other sizes alone:

```sh
./target/release/c4 book build --size 9x9 --full 3 --depth 17 --out /tmp/9x9.c4b
./target/release/c4 book copy --book engine/book/opening.c4b --from /tmp/9x9.c4b --size 9x9
```

When the book changes, update the numbers on [the book overview](./overview.mdx)
from `c4 book info` in the same pull request.
