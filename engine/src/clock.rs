//! Time management: turn a game clock into a time budget for one move.
//!
//! BGA plays with a time bank per player plus extra time per move. The
//! budget for a move is the bank spread over the moves the engine still
//! expects to make, plus most of the increment. The search may stop early at
//! the soft limit (it does not start an iteration it cannot finish) and always
//! stops at the hard limit, which keeps a safety margin in the bank.

use crate::board::Board;
use crate::search::Limits;
use std::time::Duration;

/// A player's clock: time left in the bank and time added after each move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clock {
    pub remaining: Duration,
    pub increment: Duration,
}

impl Clock {
    pub fn new(remaining: Duration, increment: Duration) -> Clock {
        Clock {
            remaining,
            increment,
        }
    }

    /// Parse "180" (seconds) or "180+5" (seconds plus increment per move).
    pub fn parse(s: &str) -> Result<Clock, String> {
        let (a, b) = s.split_once('+').unwrap_or((s, "0"));
        let secs = |v: &str| -> Result<Duration, String> {
            let x: f64 = v
                .trim()
                .parse()
                .map_err(|_| format!("bad clock '{s}' (use seconds, or seconds+increment)"))?;
            if !(0.0..1e7).contains(&x) {
                return Err(format!("bad clock '{s}'"));
            }
            Ok(Duration::from_secs_f64(x))
        };
        Ok(Clock::new(secs(a)?, secs(b)?))
    }

    /// Charge one move's thinking time and add the increment. Returns false
    /// when the flag fell (the time ran out before the move was made).
    pub fn charge(&mut self, used: Duration) -> bool {
        if used > self.remaining {
            self.remaining = Duration::ZERO;
            return false;
        }
        self.remaining = self.remaining - used + self.increment;
        true
    }

    /// How many more moves of our own to budget for. Most games end well
    /// before the board is full, so this is a fraction of the empty cells,
    /// kept between 5 and 30.
    pub fn moves_to_plan(board: &Board) -> u32 {
        let empties = board.geometry().cells() as u32 - board.plies();
        (empties * 3 / 10).clamp(5, 30)
    }

    /// Search limits for the next move. `overhead` is time lost outside the
    /// search on every move (network, browser), kept back from the budget.
    pub fn limits(&self, board: &Board, overhead: Duration) -> Limits {
        let moves = Clock::moves_to_plan(board) as f64;
        let bank = self.remaining.as_secs_f64();
        let inc = self.increment.as_secs_f64();
        let over = overhead.as_secs_f64();
        // Keep a reserve so a long game cannot run the bank dry.
        let reserve = (bank * 0.05).min(5.0) + over;
        let usable = (bank - reserve).max(0.0);
        let soft = usable / moves + inc * 0.8;
        let hard = (soft * 3.0).min(usable * 0.3 + inc * 0.9).max(0.0);
        let floor = 0.01;
        let soft = soft.min(hard).max(floor);
        let hard = hard.max(floor);
        Limits {
            time: Some(Duration::from_secs_f64(hard)),
            soft: Some(Duration::from_secs_f64(soft)),
            ..Default::default()
        }
    }
}

/// Share of the soft limit, in percent, after which the smart time manager
/// starts no new iteration on a move of normal difficulty (search option
/// `tm-base`). The plain rule stops at 60%, which left about a third of the
/// clock unused at the end of a game; 90 won its match (see the docs page
/// "Time manager").
pub const TM_BASE: u32 = 90;

/// The smart time manager (search option `tm`): after each iteration of
/// iterative deepening, decide whether to start another. A move of normal
/// difficulty stops at `tm_base` percent of the soft limit; that point moves
/// with how hard the move looks:
///
/// - **best move changing** between iterations: up to about twice as long;
/// - **score falling** since our last move: up to half as long again;
/// - **best move standing** for several iterations: about a quarter less;
/// - **one legal move**: a short search for the score, then play it.
///
/// It also never starts an iteration that the hard limit would cut short,
/// since a cut iteration is thrown away.
#[derive(Clone, Debug)]
pub struct MoveTimer {
    soft: f64,
    hard: f64,
    base: f64,
    prev_score: Option<i32>,
    last_move: Option<usize>,
    changes: f64,
    stable: u32,
    last_elapsed: f64,
    last_iteration: f64,
}

/// Iterations below this depth are too shallow to say anything about the move.
const TM_MIN_DEPTH: u32 = 4;
/// Search depth for a move that is the only legal one.
const TM_ONLY_MOVE_DEPTH: u32 = 8;

impl MoveTimer {
    /// `prev_score`: the score of our own last move, from the same side's
    /// point of view, when there was one.
    pub fn new(
        soft: Duration,
        hard: Option<Duration>,
        base_percent: u32,
        prev_score: Option<i32>,
    ) -> MoveTimer {
        let soft = soft.as_secs_f64();
        MoveTimer {
            soft,
            hard: hard.map_or(f64::INFINITY, |h| h.as_secs_f64()),
            base: base_percent as f64 / 100.0,
            prev_score,
            last_move: None,
            changes: 0.0,
            stable: 0,
            last_elapsed: 0.0,
            last_iteration: 0.0,
        }
    }

    /// How much longer than normal this move deserves, from 0.4 to 2.5.
    pub fn factor(&self, score: i32) -> f64 {
        let instability = 1.0 + 1.2 * self.changes;
        let settled = if self.stable >= 6 {
            0.7
        } else if self.stable >= 4 {
            0.85
        } else {
            1.0
        };
        let falling = match self.prev_score {
            Some(p) if !crate::search::is_mate_score(p) && !crate::search::is_mate_score(score) => {
                (1.0 + (p - score) as f64 / 300.0).clamp(0.85, 1.5)
            }
            _ => 1.0,
        };
        (instability * settled * falling).clamp(0.4, 2.5)
    }

    /// After a completed iteration at `depth` that chose `best` with `score`,
    /// `elapsed` into the move: should the search start the next iteration?
    pub fn keep_going(
        &mut self,
        depth: u32,
        best: usize,
        score: i32,
        elapsed: Duration,
        root_moves: usize,
    ) -> bool {
        let elapsed = elapsed.as_secs_f64();
        let iteration = elapsed - self.last_elapsed;
        let growth = if self.last_iteration > 1e-4 {
            (iteration / self.last_iteration).clamp(1.5, 4.0)
        } else {
            2.5
        };
        self.last_elapsed = elapsed;
        self.last_iteration = iteration;
        if root_moves <= 1 && depth >= TM_ONLY_MOVE_DEPTH {
            return false;
        }
        if depth >= TM_MIN_DEPTH {
            let changed = self.last_move.is_some_and(|m| m != best);
            self.changes = self.changes * 0.5 + if changed { 1.0 } else { 0.0 };
            self.stable = if changed { 0 } else { self.stable + 1 };
        }
        self.last_move = Some(best);
        let target = self.soft * self.base * self.factor(score);
        // The next iteration would be cut by the hard limit: not worth starting.
        let next_fits = elapsed + iteration * growth < self.hard * 0.95;
        elapsed < target && next_fits
    }
}
