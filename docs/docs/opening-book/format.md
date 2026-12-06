---
title: File format
description: The opening book's binary format, byte by byte.
---

The book file is little-endian, one section per board size, 13 bytes a
position:

```text
magic        8 bytes  "C4BOOK01"
fingerprint  u64      checks the Zobrist keys the book was built with
sections     u32
per section:
  rows u8, cols u8, entries u32
  entries sorted by key:
    key u64, score i16, move u8, depth u8 (top bit: proven), ply u8
```

## Keys and mirror images

The key is the position's Zobrist hash in canonical orientation (the smaller
of the hash and its mirror image's hash), and the move is stored for that
orientation, so a position and its mirror image share one entry.

## Scores

Scores are for the side to move:

- the search's evaluation, for positions that were searched;
- for proven results, 0 for a draw, or plus or minus (30000 - plies to the
  end) for a win or a loss;
- plus or minus 29000 when the solver proved the result without the
  distance.

The fingerprint guards against a book built with different Zobrist keys:
such a book would look up the wrong positions, so the engine refuses it.

The code that reads and writes the format is `engine/src/book.rs`.
