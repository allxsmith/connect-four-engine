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
# On 4 cores the 9x9 and 10x10 growth took about 40 and 65 minutes (depth 16,
# the network evaluation).
set -e
C4=${C4:-./target/release/c4}
OUT=${OUT:-engine/book/opening.c4b}
T=${THREADS:-4}
build() { "$C4" book build --threads "$T" --hash 256 --out "$OUT" "$@"; }

# 9x9 (BGA Arena, swap rule) and 10x10 grow best-first: every position up to
# the swap decision, then the likeliest lines deeper and deeper, with values
# backed up from the deepest positions (see docs/docs/opening-book/building.md).
# Their search results are kept in engine/book/state/, so these steps resume
# where they stopped and can be grown further with a bigger --budget.
# The searches use the size's built-in network (--eval net, the default), the
# evaluation the engine plays with; a state is grown with one evaluation.
grow() { "$C4" book grow --threads "$T" --hash 128 --eval net --into "$OUT" "$@"; }
grow --size 9x9 --state engine/book/state/9x9.c4b --depth 16 --nodes 30000000 --batch 16 --budget 9848
grow --size 10x10 --state engine/book/state/10x10.c4b --depth 16 --nodes 30000000 --batch 16 --budget 9000
# The other two Arena sizes, shallower.
build --size 8x9 --full 3 --tree 4 --plan-tree 5 --depth 13 --nodes 8000000
build --size 9x8 --full 3 --tree 4 --plan-tree 5 --depth 13 --nodes 8000000
# 6x7 is solved: prove each position won, drawn or lost where the solver
# finishes within the node limit, otherwise fall back to a deep search.
# Proven children then prove their parents, up to the empty board.
build --size 6x7 --full 3 --depth 16 --nodes 30000000 --solve-nodes 400000000
build --size 6x7 --full 3 --tree 4 --plan-tree 5 --depth 14 --nodes 10000000 --solve-nodes 50000000
"$C4" book info --book "$OUT"
