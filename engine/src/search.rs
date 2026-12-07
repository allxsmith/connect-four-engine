//! Negamax alpha-beta search with iterative deepening, principal variation
//! search, a Zobrist transposition table and threat-aware move ordering.
//!
//! Connect Four specific pruning (from Pascal Pons' solver, generalised to any size):
//! * if the side to move can win at once, that is the score;
//! * if the opponent has two immediate wins, the side to move has lost;
//! * if the opponent has one immediate win, the only move is to block it
//!   (searched without using up depth, so forced lines are read to the end);
//! * a move directly under an opponent threat is never tried, since it hands
//!   the opponent the win.

use crate::board::{winning_cells, Board, Geometry, MAX_COLS};
use crate::book::Book;
use crate::eval::{EvalWeights, Evaluator};
use crate::time::Instant;
use crate::tt::{Bound, TranspositionTable, NO_MOVE};
use std::sync::Arc;
use std::time::Duration;

/// Score of a win on the next ply is `MATE - (plies + 1)`: wins are scored by
/// the absolute ply they happen on, so they are stable in the transposition table.
pub const MATE: i32 = 1_000_000;
pub const INF: i32 = MATE + 1;
const MATE_BOUND: i32 = MATE - 1000;

#[inline]
pub fn is_mate_score(s: i32) -> bool {
    s.abs() >= MATE_BOUND
}

/// Plies from a position with `plies` discs to the end of a forced win or loss.
pub fn mate_distance(score: i32, plies: u32) -> Option<u32> {
    if is_mate_score(score) {
        Some((MATE - score.abs()) as u32 - plies)
    } else {
        None
    }
}

/// Human-readable score from the side to move's point of view.
pub fn describe_score(score: i32, plies: u32) -> String {
    match mate_distance(score, plies) {
        Some(d) => {
            let word = if score > 0 { "win" } else { "loss" };
            format!("{word} in {d} pl{}", if d == 1 { "y" } else { "ies" })
        }
        None => format!("{score:+}"),
    }
}

/// When to stop searching. Any limit that is set can end the search; with no
/// limits at all the engine searches to the end of the game (a full solve).
#[derive(Clone, Copy, Debug, Default)]
pub struct Limits {
    pub depth: Option<u32>,
    /// Hard limit: the search stops here, even in the middle of an iteration.
    pub time: Option<Duration>,
    pub nodes: Option<u64>,
    /// Soft limit (with a clock, see [`crate::clock`]): no new iteration is
    /// started that would likely run past it.
    pub soft: Option<Duration>,
}

impl Limits {
    pub fn depth(d: u32) -> Limits {
        Limits {
            depth: Some(d),
            ..Default::default()
        }
    }
    pub fn seconds(s: f64) -> Limits {
        Limits {
            time: Some(Duration::from_secs_f64(s)),
            ..Default::default()
        }
    }
    pub fn nodes(n: u64) -> Limits {
        Limits {
            nodes: Some(n),
            ..Default::default()
        }
    }
    pub fn solve() -> Limits {
        Limits::default()
    }
}

#[derive(Clone, Debug)]
pub struct SearchInfo {
    /// Best column (0-based), `None` only when the game is already over.
    pub best_move: Option<usize>,
    /// Score from the side to move's point of view.
    pub score: i32,
    /// Deepest fully completed iteration.
    pub depth: u32,
    pub nodes: u64,
    pub elapsed: Duration,
    /// Principal variation (0-based columns), starting with `best_move`.
    pub pv: Vec<usize>,
    /// True when the score is exact for perfect play (a forced result was proven).
    pub solved: bool,
}

impl SearchInfo {
    pub fn nps(&self) -> u64 {
        let s = self.elapsed.as_secs_f64();
        if s > 0.0 {
            (self.nodes as f64 / s) as u64
        } else {
            self.nodes
        }
    }
}

pub struct Engine {
    tt: TranspositionTable,
    eval: Evaluator,
    history: [[u32; MAX_COLS]; 2],
    nodes: u64,
    stop: bool,
    deadline: Option<Instant>,
    node_limit: Option<u64>,
    book: Option<Arc<Book>>,
    /// Print one line per completed iteration to stderr.
    pub verbose: bool,
}

impl Engine {
    pub fn new(geo: Geometry, weights: EvalWeights, hash_mb: usize) -> Engine {
        Engine {
            tt: TranspositionTable::new(hash_mb),
            eval: Evaluator::new(geo, weights),
            history: [[0; MAX_COLS]; 2],
            nodes: 0,
            stop: false,
            deadline: None,
            node_limit: None,
            book: None,
            verbose: false,
        }
    }

    pub fn with_defaults(geo: Geometry) -> Engine {
        Engine::new(geo, EvalWeights::tuned(geo), 64)
    }

    /// Give the engine an opening book (or take it away with `None`).
    /// [`crate::opening::choose_action`] consults it before searching;
    /// [`Engine::search`] itself never does, so book building stays pure.
    pub fn set_book(&mut self, book: Option<Arc<Book>>) {
        self.book = book;
    }

    pub fn book(&self) -> Option<&Book> {
        self.book.as_deref()
    }

    pub fn evaluator(&self) -> &Evaluator {
        &self.eval
    }

    pub fn weights(&self) -> EvalWeights {
        self.eval.weights
    }

    pub fn set_weights(&mut self, w: EvalWeights) {
        self.eval = Evaluator::new(self.eval.geometry(), w);
        self.clear();
    }

    /// Forget everything learned in earlier searches.
    pub fn clear(&mut self) {
        self.tt.clear();
        self.history = [[0; MAX_COLS]; 2];
    }

    fn ensure_geometry(&mut self, geo: Geometry) {
        let old = self.eval.geometry();
        if old != geo {
            // An engine on its size's tuned weights moves to the new size's.
            let w = if self.eval.weights == EvalWeights::tuned(old) {
                EvalWeights::tuned(geo)
            } else {
                self.eval.weights
            };
            self.eval = Evaluator::new(geo, w);
            self.clear();
        }
    }

    /// Static evaluation from the side to move's point of view.
    pub fn static_eval(&mut self, b: &Board) -> i32 {
        self.ensure_geometry(b.geometry());
        self.eval.evaluate(b)
    }

    /// Find the best move for the side to move.
    pub fn search(&mut self, board: &Board, limits: Limits) -> SearchInfo {
        let start = Instant::now();
        self.ensure_geometry(board.geometry());
        self.tt.new_search();
        for side in self.history.iter_mut() {
            for h in side.iter_mut() {
                *h /= 4;
            }
        }
        self.nodes = 0;
        self.stop = false;
        self.deadline = limits.time.map(|t| start + t);
        self.node_limit = limits.nodes;

        let plies = board.plies();
        let mut info = SearchInfo {
            best_move: None,
            score: 0,
            depth: 0,
            nodes: 0,
            elapsed: Duration::ZERO,
            pv: vec![],
            solved: false,
        };
        if board.winner().is_some() || board.is_full() {
            info.solved = true;
            return info;
        }

        let legal = board.legal_moves();
        if let Some(&c) = legal.iter().find(|&&c| board.is_winning_move(c)) {
            info.best_move = Some(c);
            info.score = MATE - (plies as i32 + 1);
            info.depth = 1;
            info.pv = vec![c];
            info.solved = true;
            info.elapsed = start.elapsed();
            return info;
        }

        let empties = (board.geometry().cells() as u32) - plies;
        let max_depth = limits.depth.unwrap_or(empties).clamp(1, empties);

        // Root order: centre first; refined after each iteration.
        let geo = board.geometry();
        let mut root_moves = legal.clone();
        root_moves.sort_by_key(|&c| (2 * c as i32 - (geo.cols as i32 - 1)).abs());
        info.best_move = Some(root_moves[0]);

        for depth in 1..=max_depth {
            let (score, mv, complete) = self.root(board, depth, &mut root_moves);
            if !complete {
                // Keep the last full iteration, unless we had none.
                if info.depth == 0 {
                    info.best_move = Some(mv);
                    info.score = score;
                }
                break;
            }
            info.best_move = Some(mv);
            info.score = score;
            info.depth = depth;
            info.elapsed = start.elapsed();
            info.nodes = self.nodes;
            if self.verbose {
                eprintln!(
                    "depth {:>2}  score {:>16}  move {:>2}  nodes {:>11}  nps {:>10}  time {:>7.3}s",
                    depth,
                    describe_score(score, plies),
                    mv + 1,
                    self.nodes,
                    (self.nodes as f64 / info.elapsed.as_secs_f64().max(1e-9)) as u64,
                    info.elapsed.as_secs_f64()
                );
            }
            if let Some(d) = mate_distance(score, plies) {
                if d <= depth {
                    info.solved = true;
                    break;
                }
            }
            if depth >= empties {
                info.solved = true;
                break;
            }
            if limits.depth.is_none() {
                // The next iteration usually costs a few times this one.
                let stop_at = match (limits.soft, limits.time) {
                    (Some(s), _) => Some(s.as_secs_f64() * 0.6),
                    (None, Some(t)) => Some(t.as_secs_f64() * 0.45),
                    (None, None) => None,
                };
                if stop_at.is_some_and(|x| info.elapsed.as_secs_f64() > x) {
                    break;
                }
            }
        }
        info.nodes = self.nodes;
        info.elapsed = start.elapsed();
        info.pv = self.extract_pv(board, info.best_move, info.depth.max(1) as usize + 8);
        info
    }

    fn root(&mut self, b: &Board, depth: u32, moves: &mut Vec<usize>) -> (i32, usize, bool) {
        let mut alpha = -INF;
        let beta = INF;
        let mut best_move = moves[0];
        let mut best_score = -INF;
        for (i, &m) in moves.iter().enumerate() {
            let mut child = *b;
            child.play(m);
            let s = if i == 0 {
                -self.negamax(&child, depth - 1, -beta, -alpha)
            } else {
                let mut s = -self.negamax(&child, depth - 1, -alpha - 1, -alpha);
                if s > alpha && s < beta && !self.stop {
                    s = -self.negamax(&child, depth - 1, -beta, -alpha);
                }
                s
            };
            if self.stop {
                return (best_score, best_move, false);
            }
            if s > best_score {
                best_score = s;
                best_move = m;
            }
            if s > alpha {
                alpha = s;
            }
        }
        if let Some(pos) = moves.iter().position(|&m| m == best_move) {
            let m = moves.remove(pos);
            moves.insert(0, m);
        }
        self.tt
            .store(b.hash(), best_score, depth, Bound::Exact, Some(best_move));
        (best_score, best_move, true)
    }

    #[inline]
    fn check_stop(&mut self) {
        if self.nodes & 4095 == 0 {
            if let Some(d) = self.deadline {
                if Instant::now() >= d {
                    self.stop = true;
                }
            }
            if let Some(n) = self.node_limit {
                if self.nodes >= n {
                    self.stop = true;
                }
            }
        }
    }

    fn negamax(&mut self, b: &Board, depth: u32, mut alpha: i32, mut beta: i32) -> i32 {
        self.nodes += 1;
        self.check_stop();
        if self.stop {
            return 0;
        }
        let plies = b.plies() as i32;
        let possible = b.playable_cells();
        if possible == 0 {
            return 0; // board full: draw
        }
        let me = b.side_to_move();
        let my_threats = b.threats(me);
        if my_threats & possible != 0 {
            return MATE - (plies + 1);
        }
        let opp_threats = b.threats(me.other());
        let forced = possible & opp_threats;
        let candidates = if forced != 0 {
            if forced & (forced - 1) != 0 {
                return -(MATE - (plies + 2)); // two threats at once: lost
            }
            forced
        } else {
            possible & !(opp_threats >> 1)
        };
        if candidates == 0 {
            return -(MATE - (plies + 2)); // every move unblocks an opponent win
        }
        let single = candidates & (candidates - 1) == 0;

        // We cannot win on this ply, so the best possible is a win two plies later.
        let best_possible = MATE - (plies + 3);
        if beta > best_possible {
            beta = best_possible;
            if alpha >= beta {
                return beta;
            }
        }

        let key = b.hash();
        let mut tt_move = NO_MOVE;
        if let Some(e) = self.tt.probe(key) {
            tt_move = e.best;
            if e.depth as u32 >= depth {
                match e.bound {
                    Bound::Exact => return e.score,
                    Bound::Lower => alpha = alpha.max(e.score),
                    Bound::Upper => beta = beta.min(e.score),
                }
                if alpha >= beta {
                    return e.score;
                }
            }
        }

        if depth == 0 && !single {
            let mut threats = [my_threats, opp_threats];
            if me.index() == 1 {
                threats.swap(0, 1);
            }
            return self.eval.evaluate_with_threats(b, threats);
        }
        let child_depth = if single { depth } else { depth - 1 };

        // Order moves: TT move, then moves creating the most new threats,
        // then history, then centre.
        let geo = b.geometry();
        let stride = b.stride();
        let mine = b.stones(me);
        let mask = b.mask();
        let full = b.full();
        let side = me.index();
        let mut list = [(0i64, 0usize); MAX_COLS];
        let mut n = 0;
        let mut bits = candidates;
        while bits != 0 {
            let cell = 1u128 << bits.trailing_zeros();
            bits ^= cell;
            let col = geo.col_of(cell.trailing_zeros() as usize);
            let key = if col as u8 == tt_move {
                1i64 << 50
            } else {
                let threats =
                    winning_cells(mine | cell, mask | cell, full, stride).count_ones() as i64;
                let centre = geo.cols as i64 - (2 * col as i64 - (geo.cols as i64 - 1)).abs();
                (threats << 32) + ((self.history[side][col].min(1 << 24) as i64) << 4) + centre
            };
            list[n] = (key, col);
            n += 1;
        }
        // Insertion sort, descending; at most 10 entries.
        for i in 1..n {
            let mut j = i;
            while j > 0 && list[j - 1].0 < list[j].0 {
                list.swap(j - 1, j);
                j -= 1;
            }
        }

        let alpha_orig = alpha;
        let mut best = -INF;
        let mut best_move = list[0].1;
        for (i, &(_, col)) in list[..n].iter().enumerate() {
            let mut child = *b;
            child.play(col);
            let s = if i == 0 {
                -self.negamax(&child, child_depth, -beta, -alpha)
            } else {
                let mut s = -self.negamax(&child, child_depth, -alpha - 1, -alpha);
                if s > alpha && s < beta && !self.stop {
                    s = -self.negamax(&child, child_depth, -beta, -alpha);
                }
                s
            };
            if self.stop {
                return 0;
            }
            if s > best {
                best = s;
                best_move = col;
            }
            if s > alpha {
                alpha = s;
            }
            if alpha >= beta {
                self.history[side][col] += depth * depth + 1;
                break;
            }
        }

        let bound = if best <= alpha_orig {
            Bound::Upper
        } else if best >= beta {
            Bound::Lower
        } else {
            Bound::Exact
        };
        self.tt.store(key, best, depth, bound, Some(best_move));
        best
    }

    fn extract_pv(&self, board: &Board, first: Option<usize>, max_len: usize) -> Vec<usize> {
        let mut pv = vec![];
        let Some(first) = first else { return pv };
        let mut b = *board;
        let mut mv = first;
        loop {
            if !b.can_play(mv) || b.is_over() {
                break;
            }
            pv.push(mv);
            b.play(mv);
            if pv.len() >= max_len || b.is_over() {
                break;
            }
            match self.tt.probe(b.hash()) {
                Some(e) if e.best != NO_MOVE => mv = e.best as usize,
                _ => break,
            }
        }
        pv
    }

    /// Exact game-theoretic value with no depth or time limit.
    /// Positive = side to move wins, 0 = draw, negative = loses.
    pub fn solve(&mut self, board: &Board) -> SearchInfo {
        self.search(board, Limits::solve())
    }
}
