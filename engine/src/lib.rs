//! A Connect Four engine for every Board Game Arena variant.
//!
//! * [`clock`]: time management for games played on a clock.
//! * [`time`]: a clock that also works in the browser (WebAssembly).
//! * [`board`]: bitboards for any size from 4x4 to 10x10 (rows x columns).
//! * [`search`]: negamax alpha-beta with iterative deepening, PVS and a
//!   Zobrist transposition table.
//! * [`eval`]: the evaluation, a weighted sum of features (windows, threats, parity, centre).
//! * [`nnue`]: the small neural-network evaluation and its training.
//! * [`opening`]: BGA's opening rules (none, pie, swap) and the game flow.
//! * [`book`]: the opening book (format, lookup with mirror symmetry).
//! * [`bookgen`]: building the book by deep offline search.
//! * [`bookgrow`]: growing deep 9x9 and 10x10 lines best-first, with negamax backup.
//! * [`solver`]: a win/draw/loss solver used for the 6x7 book.
//! * [`swaptable`]: measured results of the pie and swap decision positions.
//! * [`selfplay`]: engine-vs-engine games and matches.
//! * [`tune`]: self-play tuning of the evaluation weights (Texel's method).
//! * [`tuned`]: the tuned weights, one set per board size.

pub mod board;
pub mod book;
pub mod bookgen;
pub mod bookgrow;
pub mod clock;
pub mod eval;
pub mod nnue;
pub mod opening;
pub mod search;
pub mod selfplay;
pub mod solver;
pub mod spsa;
pub mod swaptable;
pub mod time;
pub mod tt;
pub mod tune;
pub mod tuned;
pub mod zobrist;

pub use board::{Board, Color, Geometry};
pub use book::{Book, BookMove, BookScore};
pub use eval::{EvalWeights, Evaluator};
pub use opening::{choose_action, Action, Game, OpeningRule, Outcome, Seat};
pub use search::{Engine, Limits, PonderMode, SearchInfo, MATE};

/// Count leaf positions `depth` plies ahead, stopping at won positions.
/// The classic move-generator check: 6x7 gives 7, 49, 343, ... 823536 at depth 7.
pub fn perft(b: &Board, depth: u32) -> u64 {
    if depth == 0 {
        return 1;
    }
    if b.winner().is_some() {
        return 0;
    }
    let mut n = 0;
    for c in b.legal_moves() {
        let mut nb = *b;
        nb.play(c);
        n += perft(&nb, depth - 1);
    }
    n
}
