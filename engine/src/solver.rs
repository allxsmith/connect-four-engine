//! Weak solver: proves a position won, drawn or lost for the side to move,
//! with no depth limit and no evaluation.
//!
//! It is much faster than the scoring search's full solve, because it only
//! asks "is this a win?" and "is this a loss?" (two null-window searches on
//! the values -1, 0, 1) instead of the exact distance to the end. The opening
//! book uses it to put proven results into the 6x7 book.

use crate::board::{winning_cells, Board, MAX_COLS};

/// Game-theoretic value for the side to move.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Wdl {
    Loss,
    Draw,
    Win,
}

impl Wdl {
    fn from_value(v: i8) -> Wdl {
        match v.signum() {
            1 => Wdl::Win,
            0 => Wdl::Draw,
            _ => Wdl::Loss,
        }
    }
    /// The same result seen from the other side.
    pub fn flip(self) -> Wdl {
        match self {
            Wdl::Win => Wdl::Loss,
            Wdl::Draw => Wdl::Draw,
            Wdl::Loss => Wdl::Win,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Wdl::Win => "win",
            Wdl::Draw => "draw",
            Wdl::Loss => "loss",
        }
    }
}

#[derive(Clone, Copy)]
struct Slot {
    key: u64,
    lower: i8,
    upper: i8,
}

const EMPTY: Slot = Slot {
    key: 0,
    lower: -1,
    upper: 1,
};

/// A proven result and a move that achieves it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Solution {
    pub value: Wdl,
    /// A move that keeps `value` (0-based column). For a lost position this is
    /// just the first legal move; use the scoring search to pick a stubborn one.
    pub best: usize,
    pub nodes: u64,
}

pub struct Solver {
    table: Vec<Slot>,
    mask: usize,
    nodes: u64,
    node_limit: Option<u64>,
    stop: bool,
}

impl Solver {
    /// A solver with a table of roughly `megabytes`.
    pub fn new(megabytes: usize) -> Solver {
        let want = megabytes.max(1) * 1024 * 1024 / std::mem::size_of::<Slot>();
        let mut n = 1usize;
        while n * 2 <= want {
            n *= 2;
        }
        Solver {
            table: vec![EMPTY; n],
            mask: n - 1,
            nodes: 0,
            node_limit: None,
            stop: false,
        }
    }

    pub fn clear(&mut self) {
        self.table.iter_mut().for_each(|s| *s = EMPTY);
    }

    /// Value of the position for the side to move, or `None` if `node_limit`
    /// ran out first. Results already in the table are kept between calls.
    pub fn value(&mut self, b: &Board, node_limit: Option<u64>) -> Option<Wdl> {
        self.nodes = 0;
        self.node_limit = node_limit;
        self.stop = false;
        self.wdl(b)
    }

    fn wdl(&mut self, b: &Board) -> Option<Wdl> {
        if let Some(w) = b.winner() {
            // The previous player just won.
            return Some(if w == b.side_to_move() {
                Wdl::Win
            } else {
                Wdl::Loss
            });
        }
        let v = self.negamax(b, 0, 1);
        if self.stop {
            return None;
        }
        if v >= 1 {
            return Some(Wdl::Win);
        }
        let v = self.negamax(b, -1, 0);
        if self.stop {
            return None;
        }
        Some(Wdl::from_value(v))
    }

    /// Solve the position and find a move that keeps its value.
    pub fn solve(&mut self, b: &Board, node_limit: Option<u64>) -> Option<Solution> {
        let start_limit = node_limit;
        let mut used = 0u64;
        let value = self.value(b, start_limit)?;
        used += self.nodes;
        let moves = ordered_columns(b);
        let mut best = moves[0];
        if let Some(&c) = moves.iter().find(|&&c| b.is_winning_move(c)) {
            return Some(Solution {
                value: Wdl::Win,
                best: c,
                nodes: used,
            });
        }
        if value != Wdl::Loss {
            let mut found = false;
            for &c in &moves {
                let mut child = *b;
                child.play(c);
                let left = start_limit.map(|l| l.saturating_sub(used));
                if left == Some(0) {
                    return None;
                }
                let v = self.value(&child, left)?.flip();
                used += self.nodes;
                if v == value {
                    best = c;
                    found = true;
                    break;
                }
            }
            debug_assert!(found, "a move must keep the solved value");
        }
        Some(Solution {
            value,
            best,
            nodes: used,
        })
    }

    #[inline]
    fn check_stop(&mut self) {
        if self.nodes & 4095 == 0 {
            if let Some(n) = self.node_limit {
                if self.nodes >= n {
                    self.stop = true;
                }
            }
        }
    }

    fn negamax(&mut self, b: &Board, mut alpha: i8, mut beta: i8) -> i8 {
        self.nodes += 1;
        self.check_stop();
        if self.stop {
            return 0;
        }
        let possible = b.playable_cells();
        if possible == 0 {
            return 0;
        }
        let me = b.side_to_move();
        if b.threats(me) & possible != 0 {
            return 1;
        }
        let opp_threats = b.threats(me.other());
        let forced = possible & opp_threats;
        let candidates = if forced != 0 {
            if forced & (forced - 1) != 0 {
                return -1;
            }
            forced
        } else {
            possible & !(opp_threats >> 1)
        };
        if candidates == 0 {
            return -1;
        }
        // Only one empty cell left after this move: the game ends drawn.
        if b.plies() as usize + 1 == b.geometry().cells() {
            return 0;
        }

        let key = b.hash();
        let slot = self.table[(key as usize) & self.mask];
        if slot.key == key {
            if slot.lower >= beta {
                return slot.lower;
            }
            if slot.upper <= alpha {
                return slot.upper;
            }
            alpha = alpha.max(slot.lower);
            beta = beta.min(slot.upper);
        }

        // Order: most new threats first, then centre.
        let geo = b.geometry();
        let mine = b.stones(me);
        let mask = b.mask();
        let full = b.full();
        let stride = b.stride();
        let mut list = [(0i32, 0u128); MAX_COLS];
        let mut n = 0;
        let mut bits = candidates;
        while bits != 0 {
            let cell = 1u128 << bits.trailing_zeros();
            bits ^= cell;
            let col = geo.col_of(cell.trailing_zeros() as usize) as i32;
            let threats = winning_cells(mine | cell, mask | cell, full, stride).count_ones() as i32;
            let centre = geo.cols as i32 - (2 * col - (geo.cols as i32 - 1)).abs();
            list[n] = (threats * 64 + centre, cell);
            n += 1;
        }
        for i in 1..n {
            let mut j = i;
            while j > 0 && list[j - 1].0 < list[j].0 {
                list.swap(j - 1, j);
                j -= 1;
            }
        }

        let alpha_orig = alpha;
        let mut best = -2i8;
        for &(_, cell) in &list[..n] {
            let mut child = *b;
            child.play_cell(cell);
            let v = -self.negamax(&child, -beta, -alpha);
            if self.stop {
                return 0;
            }
            if v > best {
                best = v;
            }
            if v > alpha {
                alpha = v;
            }
            if alpha >= beta {
                break;
            }
        }

        let s = &mut self.table[(key as usize) & self.mask];
        let (mut lower, mut upper) = if s.key == key {
            (s.lower, s.upper)
        } else {
            (-1, 1)
        };
        if best <= alpha_orig {
            upper = upper.min(best);
        } else if best >= beta {
            lower = lower.max(best);
        } else {
            lower = best;
            upper = best;
        }
        *s = Slot { key, lower, upper };
        best
    }
}

/// Legal columns, centre first.
fn ordered_columns(b: &Board) -> Vec<usize> {
    let cols = b.geometry().cols as i32;
    let mut m = b.legal_moves();
    m.sort_by_key(|&c| ((2 * c as i32 - (cols - 1)).abs(), c));
    m
}
