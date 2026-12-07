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

On 4 cores the whole run from scratch took about six hours, before the
evaluation was made twice as fast
([#17](https://github.com/allxsmith/connect-four-engine/issues/17)); the
searches are the same, so expect about half that now. `THREADS`,
`OUT` and `C4` in the environment change the thread count, the output file and
the binary it uses.

| Size     | How                                                                 | Positions | Depth                                             |
| -------- | ------------------------------------------------------------------- | --------- | ------------------------------------------------- |
| 9x9      | grown best-first: every position to ply 3, then the likeliest lines | 9,848     | 15 at the leaves, more where values are backed up |
| 10x10    | grown best-first, the same way                                      | 7,674     | 14 at the leaves                                  |
| 8x9, 9x8 | every position to ply 3, both-sides trees to plies 4 and 5          | 614, 488  | 13                                                |
| 6x7      | every position to ply 3, both-sides trees to plies 4 and 5          | 337       | proven where the solver finishes, else 16 and 14  |

## 9x9 and 10x10: growing the book best-first

`c4 book grow` builds the two big boards. It treats the book as a tree and
spends the searching where games are likeliest to go:

1. Every position up to the swap decision (ply 3) is searched, and so is
   every reasonable reply to each of them.
2. Then it repeatedly picks the positions with the lowest **reach cost** and
   searches all their reasonable replies (a reply that hands the opponent an
   immediate win is skipped). This is called drop-out expansion.
3. Every position whose replies are all searched gets its value **backed up**
   from them (negamax: the best reply's value), and the book move is that
   reply. So a position near the root is worth a search several plies deeper
   than any single search, and the swap decision and the choice of swap
   opening use those deeper values.

The reach cost says how likely a game is to get somewhere: each ply costs 1,
and a move that is worse than the best one at its position costs extra in
proportion to how much worse it is (`--scale 60` evaluation units cost one
ply). The roots follow BGA's opening rules: every swap position (three discs)
starts at its own `|value| / scale`, because a strong first player places a
balanced opening and the second player then takes the better colour; the pie
positions (one disc) and the empty board start 3 plies further back
(`--pie-offset`, `--standard-offset`). Lines scored beyond 600 either way
(`--cutoff`) are decided enough not to grow further.

The raw search results are kept in a separate **state** file per size,
`engine/book/state/9x9.c4b` and `engine/book/state/10x10.c4b`, saved after
every batch. The book itself is written from the state with `--into`. So a
build can be stopped at any time and resumed by running the same command
again, or grown further later (on a bigger machine, or overnight) with a
larger `--budget` or a `--minutes` limit:

```sh
./target/release/c4 book grow --size 9x9 --state engine/book/state/9x9.c4b \
    --depth 15 --nodes 20000000 --batch 16 --hash 128 --threads 4 \
    --budget 20000 --into engine/book/opening.c4b
cargo build --release   # recompile so the binary carries the new book
```

Growth is reproducible: each position gets a fixed-depth search with a
cleared hash table, and the order of expansion depends only on the state, so
the same budget gives the same book on any number of threads. Keep `--depth`,
`--nodes` and `--hash` the same when growing an existing state, so old and new
positions are searched alike.

With the evaluation before #17, the 9x9 run took 2.5 hours on 4 cores (9,848 positions, 1,366 of them
expanded, lines up to ply 8); 10x10 took 2 hours (7,674 positions).

## The other sizes: both-sides trees

On 6x7, positions the solver cannot finish are then proven from their proven
children where possible, which is how the empty board itself is proven a win
for the centre column.

A "both-sides tree" follows the book move wherever the engine is to move and
every reply wherever the opponent is, once for each colour, so the engine
stays in book whichever colour it ends up with after a pie or swap.

## Extending the other sizes

Every `c4 book build` step adds to the file and skips positions already there
at the requested depth, so the book can be deepened a step at a time. Steps
can be rerun, deepened, or interrupted and resumed.

```sh
cargo build --release
./target/release/c4 book build --size 8x9 --full 3 --tree 6 --plan-tree 8 --depth 14
cargo build --release   # recompile so the binary carries the new book
./target/release/c4 book info
./target/release/c4 book probe --size 8x9 --moves 5,5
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

A book is only as good as the evaluation behind its searches. For 9x9 and
10x10, grow a fresh state (the old one holds the old evaluation's scores) and
write it into the book; `--into` replaces only that size's section:

```sh
./target/release/c4 book grow --size 9x9 --state /tmp/9x9-state.c4b --depth 15 \
    --nodes 20000000 --batch 16 --hash 128 --budget 9848 --into engine/book/opening.c4b
mv /tmp/9x9-state.c4b engine/book/state/9x9.c4b
```

For the other sizes, rebuild a size from scratch into a new file and swap its
section into the book, leaving the other sizes alone:

```sh
./target/release/c4 book build --size 8x9 --full 3 --tree 4 --plan-tree 5 --depth 13 --out /tmp/8x9.c4b
./target/release/c4 book copy --book engine/book/opening.c4b --from /tmp/8x9.c4b --size 8x9
```

When the book changes, update the numbers on [the book overview](./overview.mdx)
from `c4 book info` in the same pull request.
