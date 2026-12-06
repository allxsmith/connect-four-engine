# The opening book

`opening.c4b` is compiled into the `c4` binary (`include_bytes!`), so every
command uses it unless told otherwise (`--book none`, or `--book PATH` for
another file). The engine consults it before searching:

- **Moves**: if the position (or its mirror image) is in the book, the engine
  plays the book move at once.
- **Pie and swap decisions**: the second player switches colours exactly when
  the book scores the position below zero for Yellow.
- **First player under pie or swap**: of every way to place the opening discs,
  the engine picks the one the book scores closest to even, because the
  opponent will take whichever colour is better.

## What is in it

Run `c4 book info` for the current numbers. The recipe is `build.sh`:

| Size | Every position up to | Depth there | Trees (both colours) | Depth there |
|---|---|---|---|---|
| 9x9 | ply 3 (swap decision) | 17 | empty board to ply 4, own pie/swap openings to ply 6 | 15 |
| 10x10 | ply 3 | 15 | empty board to ply 4, own openings to ply 5 | 14 |
| 8x9, 9x8 | ply 3 | 13 | empty board to ply 4, own openings to ply 5 | 13 |
| 6x7 | ply 3 | proven where the solver finishes, else 16 | empty board to ply 4, own openings to ply 5 | proven where the solver finishes, else 14 |

On 6x7, positions the solver cannot finish are then proven from their proven
children where possible, which is how the empty board itself is proven a win
for the centre column.

A "both-sides tree" follows the book move wherever the engine is to move and
every reply wherever the opponent is, once for each colour, so the engine stays
in book whichever colour it ends up with after a pie or swap.

Search depths in play are about 12 to 14 plies at a second a move on these
boards, so book positions are searched three to five plies deeper than the
engine could manage on the clock.

## Format

Little-endian, one section per board size, 13 bytes a position:

```text
magic        8 bytes  "C4BOOK01"
fingerprint  u64      checks the Zobrist keys the book was built with
sections     u32
per section:
  rows u8, cols u8, entries u32
  entries sorted by key:
    key u64, score i16, move u8, depth u8 (top bit: proven), ply u8
```

The key is the position's Zobrist hash in canonical orientation (the smaller
of the hash and its mirror image's hash), and the move is stored for that
orientation, so a position and its mirror image share one entry. Scores are for
the side to move: the search's evaluation, or for proven results 0 (draw),
plus or minus (30000 - plies to the end), or plus or minus 29000 when the
solver proved the result without the distance.

## Extending it

Every `c4 book build` step adds to the file and skips positions already there
at the requested depth, so the book can be deepened a step at a time:

```sh
cargo build --release
./target/release/c4 book build --size 9x9 --full 3 --tree 6 --plan-tree 8 --depth 16
cargo build --release   # recompile so the binary carries the new book
./target/release/c4 book info
./target/release/c4 book probe --size 9x9 --moves 5,5
```

Builds are reproducible: each position gets a fixed-depth search (with an
optional node cap) and a cleared hash table, so the same command gives the
same file on any number of threads.

After the evaluation changes, rebuild a size from scratch into a new file and
swap its section into the book, leaving the other sizes alone:

```sh
./target/release/c4 book build --size 9x9 --full 3 --depth 17 --out /tmp/9x9.c4b
./target/release/c4 book copy --book book/opening.c4b --from /tmp/9x9.c4b --size 9x9
```
