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
