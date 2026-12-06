#!/bin/sh
# Rebuild (or extend) the opening book, engine/book/opening.c4b.
#
# Every step adds to the file and skips positions it already has at the
# requested depth, so steps can be rerun, deepened or interrupted and resumed.
# Searches are fixed-depth with a cleared hash table per position, so the
# result does not depend on the number of threads.
#
#   cargo build --release && sh engine/book/build.sh   (from the repo root)
#
# On 4 cores the whole run takes about two and a half hours.
set -e
C4=${C4:-./target/release/c4}
OUT=${OUT:-engine/book/opening.c4b}
T=${THREADS:-4}
build() { "$C4" book build --threads "$T" --hash 256 --out "$OUT" "$@"; }

# 9x9 (BGA Arena, swap rule): every position up to the swap decision, deep.
build --size 9x9 --full 3 --depth 17 --nodes 60000000
# 10x10: the same, one ply shallower (bigger board, slower search).
build --size 10x10 --full 3 --depth 15 --nodes 30000000
# Both-sides trees from the empty board and after the engine's own pie and
# swap openings.
build --size 9x9 --full 3 --tree 4 --plan-tree 6 --depth 15 --nodes 20000000
build --size 10x10 --full 3 --tree 4 --plan-tree 5 --depth 14 --nodes 15000000
# The other two Arena sizes, shallower.
build --size 8x9 --full 3 --tree 4 --plan-tree 5 --depth 13 --nodes 8000000
build --size 9x8 --full 3 --tree 4 --plan-tree 5 --depth 13 --nodes 8000000
# 6x7 is solved: prove each position won, drawn or lost where the solver
# finishes within the node limit, otherwise fall back to a deep search.
# Proven children then prove their parents, up to the empty board.
build --size 6x7 --full 3 --depth 16 --nodes 30000000 --solve-nodes 400000000
build --size 6x7 --full 3 --tree 4 --plan-tree 5 --depth 14 --nodes 10000000 --solve-nodes 50000000
"$C4" book info --book "$OUT"
