---
title: Testing
description: What the engine's test suite checks, how to measure a change quickly, and how fast the tooling runs.
---

```sh
cargo test --release
```

The tests run in release mode (the test profile is optimised), because many
of them search or play full games. They cover:

- **perft** on 6x7 against the known counts (7, 49, 343 ... 823536, 5673234);
- the bitboards against a plain array board over thousands of random games on
  every BGA size (legal moves, wins, threat cells);
- the search against brute-force minimax on 120 random 6x7 endgames, checking
  the exact value, the distance to the win, and that the chosen move keeps it;
- the `classic` search options reproducing the search from before options
  existed node for node (same moves, scores and node counts on every size),
  and option specs reading back;
- full solves of the 4x4, 4x5 and 5x4 boards (all draws);
- tactics, the pie and swap flows, the swap decision, opening choice, and full
  games under every rule and size;
- the win/draw/loss solver against brute force on 150 random 6x7 endgames;
- the endgame solver in play: on late 9x9 and 10x10 positions it proves the
  result and plays only moves that keep it, stays off above its threshold and
  when switched off, falls back to the search when the budget is too small,
  and then still moves inside the move's time limit;
- the evaluation: the hand-made preset reproduces the stage 1 scores exactly,
  features are mirror symmetric, the fast window counting matches a
  one-window-at-a-time count on every size from 4x4 to 10x10, and every BGA
  size has tuned weights;
- matches: the same games and result on 1, 2, 3 and 4 threads, the same
  stopping point for the sequential test, and its bounds and verdicts;
- the tuner: reproducible data on any number of threads, the data file
  format (search scores kept, older files without them still loading),
  blended targets and the score scale, and the fit recovering known weights
  from synthetic results;
- the neural evaluation: networks built in for exactly 9x9 and 10x10 and
  used only on their own size, damaged network files rejected, legal games
  that take immediate wins, the built-in network preferring the side that
  is ahead, and training that lowers the error and reproduces exactly;
- the time manager: clock parsing, budgets inside the bank, and clocked
  games finishing without losing on time;
- the opening book: file format, mirror lookup, replacement rules, the engine
  playing book moves and decisions, reproducible builds, tree coverage, and
  the built-in book covering every 9x9 and 10x10 position up to the swap
  decision;
- growing the book best-first: every position up to the swap decision
  expanded, backed-up values equal to the best reply's, the book playing that
  reply, decided positions left alone, and a stopped build resuming to the
  same book.

The browser build (`web/`, see [Play in the browser](../getting-started/play-in-browser.md))
has its own tests, which run in the same `cargo test`: positions and results
in JSON, the swap and pie decisions, bad input answered with an error rather
than a crash, legal engine moves on every size, and the memory interface the
page uses.

CI runs the tests and `cargo clippy` with warnings as errors on every pull
request that touches the engine, and builds the WebAssembly module. On pull
requests that change the site, it also opens the built play page in Chromium
and plays a few moves against the engine (`docs/scripts/check-play.mjs`).

## Measuring a change

A change to the evaluation or the search is measured with `c4 match`:
seat-swapped pairs of games from random openings, the new version as A and
the old as B. Two habits make this fast.

**Fixed nodes for quick checks.** `--nodes 20000` gives each move a fixed
amount of search. Such a match is exactly reproducible (same command, same
games, on any number of threads), and it does not get noisier when the
machine is busy with something else, such as a book build. Use a fixed time
a move (`--time 0.1`) for the final numbers, because that is how the engine
plays on BGA, where a faster search also searches deeper.

**A sequential test instead of a fixed number of games.** `--sprt 0,10` plays
until the results show either that A is no better (0 Elo, "H0") or that it is
about 10 Elo better ("H1"), each with a 5% chance of being wrong (`--alpha`,
`--beta`). A clear difference is settled after a few dozen pairs; a change
too small to matter stops once the test is sure it is small, and `--pairs`
caps the run (2000 pairs by default with `--sprt`).

```sh
./target/release/c4 match --size 9x9 --rule swap --nodes 20000 --sprt 0,10 \
    --a "tuned,<change>" --b tuned
```

**A search change against `classic`.** Search features are options
(`--a-search`, `--b-search`; see [Search options](./search.md#search-options)),
so a change to the search is measured in one binary against the search
without it, for example `--a-search default --b-search classic`. A change
that makes the search cheaper per ply, such as a reduction, is fairly
compared at fixed nodes too (it reaches deeper on the same budget), but its
final numbers come from a fixed time a move, where a slower search would pay
for its cost.

The test is the normal approximation of the generalised SPRT on game pairs,
as used by the Fishtest framework for chess engines: it counts each pair by
A's score in it (0, 1/2, 1, 3/2 or 2), which accounts for the two games of a
pair sharing an opening. The result line prints those counts after `pairs`.

Matches use every core (`--threads` to change that). All the openings come
from one seed and every thread takes the next pair from a shared queue, so no
thread sits idle while another finishes its share, and pairs are counted in
order, so the games, the result and the sequential test's stopping point are
the same on any number of threads.

## How fast the tooling runs

Issue [#17](https://github.com/allxsmith/connect-four-engine/issues/17) made
the feedback loops for the opening book and the evaluation about twice as
fast, without changing a single result. Most of it comes from the evaluation,
which now counts all windows of four at once
([Counting windows fast](./evaluation.mdx#counting-windows-fast)), and from
building with the POPCNT instruction on x86-64 (`.cargo/config.toml`). Each
row was timed on the same 4-core machine, old and new back to back:

| Job (4 threads)                                                 | Before | After          | Results                                      |
| --------------------------------------------------------------- | ------ | -------------- | -------------------------------------------- |
| `bench --size 9x9 --depth 14`, empty board                      | 3.6 s  | 1.7 s          | same nodes and move (1.4 to 3.0 million/s)   |
| 9x9 book, every position to ply 3 at depth 13 (288 positions)   | 76 s   | 36 s           | identical book file                          |
| 10x10 book, every position to ply 3 at depth 12 (376 positions) | 88 s   | 36 s           | identical book file                          |
| `match --size 9x9 --pairs 200 --nodes 20000`                    | 52 s   | 27 s           | identical on 1 and 4 threads                 |
| the same match with `--sprt 0,10` (tuned against hand-made)     |        | 13 s, 89 pairs | H1, same stop on any thread count            |
| `tune gen --size 9x9 --games 400`                               | 44 s   | 23 s           | identical data file, now on any thread count |
| `tune spsa --size 9x9 --iterations 200 --pairs 2 --nodes 20000` | 115 s  | 58 s           | identical weights on 1 thread                |

A match at a fixed time a move takes as long as before, but each move now
searches about twice as many nodes, so the engine plays stronger at the same
time control. Matches on several threads used to give each thread its own
seed, so their games differ from the old ones; on one thread the old and new
engines play exactly the same games.

SPSA on several threads updates one shared set of weights as iterations
finish, so, as before, its result depends on the thread count (see
[Self-play tuning](./tuning.md)); on one thread it is exactly reproducible.

CI prints `c4 bench` and a small book build in each run's summary, so a
change in speed, or in the node counts (which means the search changed),
shows up in every pull request.

The rest of #17 came in a second pull request: `c4 book grow` keeps two
batches in flight so no core waits for a batch's slowest search, and
searches the replies of one position with one shared hash table
([Building the book](../opening-book/building.md#9x9-and-10x10-growing-the-book-best-first));
and the search can use several threads on one position
([Several threads](./search.md#several-threads-lazy-smp)).

| Job (4 threads)                                                       | Before                  | After                   | Results                                               |
| --------------------------------------------------------------------- | ----------------------- | ----------------------- | ----------------------------------------------------- |
| `book grow --size 9x9 --depth 13 --budget 600`, copy of the 9x9 state | 33.6 s, 706 positions   | 28.5 s, 695 positions   | 16% more positions a second, same on any thread count |
| `bench --size 9x9 --time 2`, after six discs                          | 2.2 million/s, depth 17 | 9.0 million/s, depth 18 | `--search default,threads=4`, +89 Elo at 0.1 s        |
