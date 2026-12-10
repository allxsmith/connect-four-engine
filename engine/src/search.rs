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
use crate::clock::{MoveTimer, TM_BASE};
use crate::eval::{EvalWeights, Evaluator};
use crate::nnue::Net;
use crate::solver::{Solver, Wdl};
use crate::time::Instant;
use crate::tt::{Bound, TranspositionTable, NO_MOVE};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::time::Duration;

/// Thinking on the opponent's time (pondering). After the engine moves, it
/// keeps searching while the opponent thinks, into the same transposition
/// table, so its next search starts from deeper results. See
/// [`Engine::ponder_start`] and [`Engine::ponder_slice`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PonderMode {
    /// No pondering (the library default).
    #[default]
    Off,
    /// Search the opponent's position itself, which covers every reply.
    On,
    /// Search the position after the reply the engine expects (the best
    /// move its table holds for the opponent), deeper but on one line only.
    Predict,
    /// Rank the opponent's replies with a short search, then deepen the
    /// positions after the best few in turn, so the engine is ready for
    /// more than one reply.
    Wide,
}

/// With [`PonderMode::Wide`]: the depth the replies are ranked at, and how
/// many of them are searched further. (The browser's slices search the
/// opponent's position as [`PonderMode::On`] does.)
#[cfg(not(target_arch = "wasm32"))]
const WIDE_RANK_DEPTH: u32 = 6;
pub const WIDE_REPLIES: usize = 3;

impl PonderMode {
    /// `off`, `on` or `predict`.
    pub fn parse(s: &str) -> Result<PonderMode, String> {
        match s {
            "off" | "0" | "false" | "no" => Ok(PonderMode::Off),
            "on" | "1" | "true" | "yes" | "reply" => Ok(PonderMode::On),
            "predict" => Ok(PonderMode::Predict),
            "wide" => Ok(PonderMode::Wide),
            _ => Err(format!(
                "--ponder takes off, on, predict or wide, not '{s}'"
            )),
        }
    }
}

impl std::fmt::Display for PonderMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            PonderMode::Off => "off",
            PonderMode::On => "on",
            PonderMode::Predict => "predict",
            PonderMode::Wide => "wide",
        })
    }
}

/// What pondering has done since the engine was made or last cleared.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PonderStats {
    /// Times the engine pondered (each opponent turn, or each slice in the browser).
    pub ponders: u64,
    /// Nodes searched while pondering.
    pub nodes: u64,
    /// With [`PonderMode::Predict`] or [`PonderMode::Wide`]: searches that
    /// started on a position the ponder had searched.
    pub hits: u64,
    /// The same, for searches that started anywhere else.
    pub misses: u64,
}

/// What a ponder thread hands back: its engine (to reuse next time), what
/// its search found, and the positions it searched with a full window.
#[cfg(not(target_arch = "wasm32"))]
type PonderResult = (Box<Engine>, SearchInfo, Vec<u64>);

/// A ponder search running on its own thread.
#[cfg(not(target_arch = "wasm32"))]
struct PonderJob {
    abort: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<PonderResult>>,
}

/// An engine dropped while it ponders tells the ponder thread to stop.
#[cfg(not(target_arch = "wasm32"))]
impl Drop for PonderJob {
    fn drop(&mut self) {
        self.abort.store(true, Relaxed);
    }
}

/// Score of a win on the next ply is `MATE - (plies + 1)`: wins are scored by
/// the absolute ply they happen on, so they are stable in the transposition table.
pub const MATE: i32 = 1_000_000;
pub const INF: i32 = MATE + 1;
const MATE_BOUND: i32 = MATE - 1000;
/// Size of the endgame solver's table (smaller in the browser).
#[cfg(not(target_arch = "wasm32"))]
const SOLVER_MB: usize = 64;
#[cfg(target_arch = "wasm32")]
const SOLVER_MB: usize = 16;

/// [`SearchOptions::endgame`] value for "each board size's own threshold".
pub const ENDGAME_AUTO: u32 = u32::MAX;

/// The empty-cell count at or below which the endgame solver runs by
/// default on a board, picked by measurement (see the search page).
pub fn endgame_threshold(geo: Geometry) -> u32 {
    match (geo.rows, geo.cols) {
        (10, 10) => 44,
        _ => 36,
    }
}
/// Solver budget for a search limited only by depth.
const DEPTH_ONLY_SOLVER_NODES: u64 = 2_000_000;
/// Depth of the short search when the solver leaves a single move.
const ONE_MOVE_DEPTH: u32 = 8;

/// The moves worth searching when the side to move has no win to play:
/// when the opponent has a win to play, the move that blocks it (even if
/// the opponent then wins on top of it), and none when there are two;
/// otherwise every move that is not right under an opponent's win. In
/// column order.
pub fn safe_moves(b: &Board) -> Vec<usize> {
    let possible = b.playable_cells();
    let opp = b.threats(b.side_to_move().other());
    let forced = possible & opp;
    let cells = if forced != 0 {
        if forced & (forced - 1) != 0 {
            0
        } else {
            forced
        }
    } else {
        possible & !(opp >> 1)
    };
    let geo = b.geometry();
    (0..geo.cols)
        .filter(|&c| cells & geo.column_mask(c) != 0)
        .collect()
}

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

/// Search features that can be switched on and off, so a change to the
/// search can be measured against the search without it in one binary
/// (`c4 match --a-search ... --b-search ...`). [`SearchOptions::classic`] is
/// the search as it was before these options existed (issue #22).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SearchOptions {
    /// Late move reductions: quiet moves late in the list are searched with
    /// less depth first, and again at full depth only if they beat alpha.
    pub lmr: bool,
    /// Depth left from which a move can be reduced (at least 2).
    pub lmr_depth: u32,
    /// Moves before this place in the list are never reduced.
    pub lmr_moves: u32,
    /// Aspiration windows: each iteration from depth 4 starts with a window
    /// of this many points around the last score (0 = off).
    pub aspiration: i32,
    /// Two killer moves per ply, ordered just after threat-making moves.
    pub killers: bool,
    /// Two entries per hash table bucket (deepest and newest).
    pub two_way_hash: bool,
    /// Search threads sharing one hash table (lazy SMP). The first thread's
    /// result is played; the others fill the table, half of them one ply
    /// deeper. Ignored in WebAssembly, which runs on one thread.
    pub threads: u32,
    /// Endgame solver: with this many empty cells or fewer, the weak solver
    /// ([`crate::solver`]) first proves the position within part of the
    /// move's budget, and the search then chooses only among the moves that
    /// keep the proven result (0 = off, [`ENDGAME_AUTO`] = the board
    /// size's own threshold, see [`endgame_threshold`]).
    pub endgame: u32,
    /// Smart time use on a clock (a search with a soft limit, see
    /// [`crate::clock`]): more time when the best move keeps changing or
    /// the score falls, less when the best move has stood for several
    /// iterations, and no iteration started that the hard limit would cut.
    /// Off: stop starting iterations at 60% of the soft limit.
    pub time_manager: bool,
    /// With `time_manager`, the share of the soft limit (in percent) after
    /// which no new iteration starts on a move of normal difficulty.
    pub tm_base: u32,
    /// Forced moves: when only one move does not lose at once (the block of
    /// the opponent's one win, or the one move not right under an opponent's
    /// win), search only that move, and on a clock or a node budget only to
    /// a short depth, so it is played at once. Off: every legal move gets
    /// the whole think.
    pub forced: bool,
}

impl SearchOptions {
    /// The search before issue #22: no reductions, full windows, no killers,
    /// one hash entry per slot.
    pub fn classic() -> SearchOptions {
        SearchOptions {
            lmr: false,
            lmr_depth: 3,
            lmr_moves: 3,
            aspiration: 0,
            killers: false,
            two_way_hash: false,
            threads: 1,
            endgame: 0,
            time_manager: false,
            tm_base: TM_BASE,
            forced: false,
        }
    }

    /// `classic` or `default`, then any of `lmr`, `killers`, `two-way-hash`
    /// (`on`/`off`), `lmr-depth`, `lmr-moves`, `aspiration`, `threads`, `endgame` (numbers),
    /// `tm` and `forced` (`on`/`off`) and `tm-base` (percent), as
    /// `name=value` after commas: `default,lmr=off`.
    pub fn parse(spec: &str) -> Result<SearchOptions, String> {
        let mut parts = spec.split(',').map(str::trim);
        let mut o = match parts.next().unwrap_or("") {
            "classic" => SearchOptions::classic(),
            "default" | "" => SearchOptions::default(),
            other => return Err(format!("unknown search '{other}' (classic or default)")),
        };
        for part in parts {
            let (name, value) = part
                .split_once('=')
                .ok_or_else(|| format!("search option '{part}' needs name=value"))?;
            let on = || match value {
                "on" | "1" | "true" => Ok(true),
                "off" | "0" | "false" => Ok(false),
                _ => Err(format!(
                    "search option {name} takes on or off, not '{value}'"
                )),
            };
            let num = || {
                value
                    .parse::<i64>()
                    .map_err(|_| format!("search option {name} takes a number, not '{value}'"))
            };
            match name {
                "lmr" => o.lmr = on()?,
                "lmr-depth" => o.lmr_depth = num()?.max(2) as u32,
                "lmr-moves" => o.lmr_moves = num()?.max(1) as u32,
                "aspiration" => o.aspiration = num()?.max(0) as i32,
                "killers" => o.killers = on()?,
                "two-way-hash" => o.two_way_hash = on()?,
                "threads" => o.threads = num()?.clamp(1, 256) as u32,
                "tm" => o.time_manager = on()?,
                "tm-base" => o.tm_base = num()?.clamp(10, 300) as u32,
                "forced" => o.forced = on()?,
                "endgame" => {
                    o.endgame = match value {
                        "auto" => ENDGAME_AUTO,
                        "off" => 0,
                        _ => num()?.clamp(0, 200) as u32,
                    }
                }
                _ => return Err(format!("unknown search option '{name}'")),
            }
        }
        Ok(o)
    }
}

impl Default for SearchOptions {
    /// The engine's search: `classic` plus every feature that won its own
    /// match (issue #22). So far that is late move reductions, from the
    /// fourth move in the list with at least 3 plies left, the endgame
    /// solver at each size's own threshold (issue #26), which only ever
    /// narrows the choice to moves that keep a proven result, aspiration
    /// windows of 50 points, which won on 9x9 and 10x10 once the search used
    /// the networks. Killers and two-entry buckets did not win their matches
    /// and stay off, and so does the smart time manager
    /// ([`crate::clock::MoveTimer`], `tm=on`): it won before aspiration
    /// windows but lost about 21 Elo on 9x9 alongside them. Forced moves are
    /// played at once (`forced`), so they leave the clock for real choices.
    fn default() -> SearchOptions {
        SearchOptions {
            lmr: true,
            aspiration: 50,
            endgame: ENDGAME_AUTO,
            forced: true,
            ..SearchOptions::classic()
        }
    }
}

impl std::fmt::Display for SearchOptions {
    /// The full spec, which [`SearchOptions::parse`] reads back.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let on = |b: bool| if b { "on" } else { "off" };
        write!(
            f,
            "classic,lmr={},lmr-depth={},lmr-moves={},aspiration={},killers={},two-way-hash={},threads={},endgame={},tm={},tm-base={},forced={}",
            on(self.lmr),
            self.lmr_depth,
            self.lmr_moves,
            self.aspiration,
            on(self.killers),
            on(self.two_way_hash),
            self.threads,
            if self.endgame == ENDGAME_AUTO {
                "auto".to_string()
            } else {
                self.endgame.to_string()
            },
            on(self.time_manager),
            self.tm_base,
            on(self.forced)
        )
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
    /// The result the endgame solver proved for the side to move, when it
    /// ran and finished in time (see [`SearchOptions::endgame`]).
    pub proven: Option<Wdl>,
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
    tt: Arc<TranspositionTable>,
    eval: Evaluator,
    history: [[u32; MAX_COLS]; 2],
    /// Two killer moves per ply (absolute disc count), `NO_MOVE` when empty.
    killers: Vec<[u8; 2]>,
    options: SearchOptions,
    nodes: u64,
    stop: bool,
    deadline: Option<Instant>,
    node_limit: Option<u64>,
    book: Option<Arc<Book>>,
    swap_table: Option<Arc<crate::swaptable::SwapTable>>,
    /// Print one line per completed iteration to stderr.
    pub verbose: bool,
    /// Helper threads' engines for lazy SMP, sharing `tt` (none in WebAssembly).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    helpers: Vec<Engine>,
    /// Set when a helper should stop (the main thread has finished).
    abort: Option<Arc<AtomicBool>>,
    /// Plies a helper searches beyond each iteration's depth.
    depth_offset: u32,
    /// False while threads share the table: the main thread starts the
    /// search's age once, before the helpers start.
    own_age: bool,
    /// The endgame solver, made on first use and kept between moves.
    solver: Option<Solver>,
    /// Root moves the main thread may choose from (set by the endgame solver).
    root_filter: Option<Vec<usize>>,
    /// Which evaluation scores positions (see [`EvalKind`]).
    eval_kind: EvalKind,
    /// Whether and how the engine thinks on the opponent's time.
    ponder_mode: PonderMode,
    /// The running ponder search (native builds; the browser uses slices).
    #[cfg(not(target_arch = "wasm32"))]
    ponder_job: Option<PonderJob>,
    /// The engine that ponders, kept between turns.
    #[cfg(not(target_arch = "wasm32"))]
    ponder_engine: Option<Box<Engine>>,
    /// The position the last ponder searched, and the depth it reached.
    ponder_target: Option<(u64, u32)>,
    /// The positions the last ponder searched for our next move (for the
    /// hit counts).
    ponder_covered: Vec<u64>,
    ponder_stats: PonderStats,
    /// The next search keeps the table's age, so what pondering stored is
    /// not the first thing to be replaced.
    keep_age: bool,
    /// The first iteration's depth (a ponder slice picks up where the last
    /// one stopped).
    start_depth: u32,
    /// The next search uses all of its time limit: a ponder slice does not
    /// stop early to save time for later moves.
    full_slice: bool,
    /// The plies and score of the last search on this engine, for the smart
    /// time manager to see whether the score is falling.
    last_search: Option<(u32, i32)>,
}

/// The evaluation an engine plays with.
#[derive(Clone, Debug, Default)]
pub enum EvalKind {
    /// The weighted features of [`crate::eval`].
    #[default]
    Classic,
    /// The board size's built-in network ([`crate::nnue::builtin`]), or the
    /// classic evaluation on a size without one.
    Net,
    /// A network loaded from a file, for its own board size only.
    NetFile(Arc<Net>),
}

impl EvalKind {
    /// `classic`, `net` or a network file's path.
    pub fn parse(spec: &str) -> Result<EvalKind, String> {
        match spec {
            "classic" => Ok(EvalKind::Classic),
            "net" => Ok(EvalKind::Net),
            path => {
                let raw = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
                Ok(EvalKind::NetFile(Arc::new(
                    Net::from_bytes(&raw).map_err(|e| format!("{path}: {e}"))?,
                )))
            }
        }
    }

    fn net_for(&self, geo: Geometry) -> Option<Arc<Net>> {
        match self {
            EvalKind::Classic => None,
            EvalKind::Net => crate::nnue::builtin(geo).map(|n| Arc::new(n.clone())),
            EvalKind::NetFile(n) => (n.geo == geo).then(|| Arc::clone(n)),
        }
    }
}

impl Engine {
    pub fn new(geo: Geometry, weights: EvalWeights, hash_mb: usize) -> Engine {
        let mut e = Engine::bare(geo, weights, hash_mb);
        e.set_options(SearchOptions::default());
        e
    }

    fn bare(geo: Geometry, weights: EvalWeights, hash_mb: usize) -> Engine {
        Engine {
            tt: Arc::new(TranspositionTable::new(hash_mb)),
            eval: Evaluator::new(geo, weights),
            history: [[0; MAX_COLS]; 2],
            killers: vec![[NO_MOVE; 2]; geo.cells() + 2],
            options: SearchOptions::classic(),
            nodes: 0,
            stop: false,
            deadline: None,
            node_limit: None,
            book: None,
            swap_table: None,
            verbose: false,
            helpers: vec![],
            abort: None,
            depth_offset: 0,
            own_age: true,
            solver: None,
            root_filter: None,
            eval_kind: EvalKind::Classic,
            ponder_mode: PonderMode::Off,
            #[cfg(not(target_arch = "wasm32"))]
            ponder_job: None,
            #[cfg(not(target_arch = "wasm32"))]
            ponder_engine: None,
            ponder_target: None,
            ponder_covered: Vec::new(),
            ponder_stats: PonderStats::default(),
            keep_age: false,
            start_depth: 1,
            full_slice: false,
            last_search: None,
        }
    }

    /// Switch search features on or off (see [`SearchOptions`]). Changing the
    /// hash table layout clears the table.
    pub fn set_options(&mut self, options: SearchOptions) {
        self.options = options;
        self.tt.set_two_way(options.two_way_hash);
    }

    pub fn options(&self) -> SearchOptions {
        self.options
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

    /// Give the engine a swap table (or take it away with `None`): measured
    /// results that [`crate::opening::choose_action`] uses for the pie and
    /// swap decisions and the first player's opening.
    pub fn set_swap_table(&mut self, table: Option<Arc<crate::swaptable::SwapTable>>) {
        self.swap_table = table;
    }

    pub fn swap_table(&self) -> Option<&crate::swaptable::SwapTable> {
        self.swap_table.as_deref()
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
        let net = self.eval.net().cloned();
        self.eval = Evaluator::new(self.eval.geometry(), w);
        self.eval.set_net(net);
        self.clear();
    }

    /// Choose the evaluation: the weights or a network.
    pub fn set_eval(&mut self, kind: EvalKind) {
        self.eval.set_net(kind.net_for(self.eval.geometry()));
        self.eval_kind = kind;
        self.clear();
    }

    /// True when a network scores this engine's positions.
    pub fn uses_net(&self) -> bool {
        self.eval.net().is_some()
    }

    /// Forget everything learned in earlier searches.
    pub fn clear(&mut self) {
        self.ponder_stop();
        self.ponder_target = None;
        self.ponder_stats = PonderStats::default();
        self.keep_age = false;
        self.tt.clear();
        self.history = [[0; MAX_COLS]; 2];
        self.killers.iter_mut().for_each(|k| *k = [NO_MOVE; 2]);
        if let Some(s) = &mut self.solver {
            s.clear();
        }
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
            self.eval.set_net(self.eval_kind.net_for(geo));
            self.killers = vec![[NO_MOVE; 2]; geo.cells() + 2];
            self.solver = None;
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
        self.ponder_stop();
        self.ponder_target = None;
        let covered = std::mem::take(&mut self.ponder_covered);
        if !covered.is_empty() {
            if covered.contains(&board.hash()) {
                self.ponder_stats.hits += 1;
            } else {
                self.ponder_stats.misses += 1;
            }
        }
        let start = Instant::now();
        self.ensure_geometry(board.geometry());
        let endgame = self.endgame(board, &limits);
        let mut limits = limits;
        // The solver's time comes off the search's, whether or not it
        // proved the position: the clock has paid for it either way.
        let spent = start.elapsed();
        limits.time = limits.time.map(|t| t.saturating_sub(spent));
        limits.soft = limits.soft.map(|t| t.saturating_sub(spent));
        if let Some((_, moves, used)) = &endgame {
            limits.nodes = limits.nodes.map(|n| n.saturating_sub(*used).max(1));
            if moves.len() == 1 {
                // Nothing to choose: a short search for the score and line.
                limits.depth = Some(
                    limits
                        .depth
                        .map_or(ONE_MOVE_DEPTH, |d| d.min(ONE_MOVE_DEPTH)),
                );
            }
            self.root_filter = Some(moves.clone());
        }
        #[cfg(not(target_arch = "wasm32"))]
        let mut info = if self.options.threads > 1 && !board.is_over() {
            self.search_smp(board, limits)
        } else {
            self.search_thread(board, limits)
        };
        #[cfg(target_arch = "wasm32")]
        let mut info = self.search_thread(board, limits);
        self.root_filter = None;
        if let Some((value, _, nodes)) = endgame {
            info.proven = Some(value);
            info.nodes += nodes;
            info.elapsed = start.elapsed();
        }
        info
    }

    /// The endgame solver's part of a search: with few enough empty cells,
    /// prove the position within part of the budget and return its result,
    /// the moves that keep it (every legal move when it is lost) and the
    /// solver's nodes. `None` when it is off, not needed or out of budget.
    fn endgame(&mut self, board: &Board, limits: &Limits) -> Option<(Wdl, Vec<usize>, u64)> {
        let n = match self.options.endgame {
            ENDGAME_AUTO => endgame_threshold(board.geometry()),
            n => n,
        };
        let empties = board.geometry().cells() as u32 - board.plies();
        if n == 0 || empties > n || board.is_over() {
            return None;
        }
        let me = board.side_to_move();
        if board.threats(me) & board.playable_cells() != 0 {
            return None; // the search plays the win at once
        }
        let unlimited = limits.time.is_none() && limits.nodes.is_none() && limits.soft.is_none();
        if unlimited && limits.depth.is_none() {
            return None; // a full solve: the search proves it itself
        }
        // Half of the move's time and nodes; a search limited only by depth
        // gets a fixed node budget.
        let budget = limits.soft.or(limits.time).map(|t| t / 2);
        let nodes = match limits.nodes {
            Some(n) => Some(n / 2),
            None if budget.is_none() => Some(DEPTH_ONLY_SOLVER_NODES),
            None => None,
        };
        let solver = self.solver.get_or_insert_with(|| Solver::new(SOLVER_MB));
        solver.set_deadline(budget.map(|t| Instant::now() + t));
        let found = solver.best_moves(board, nodes);
        solver.set_deadline(None);
        found
    }

    /// Lazy SMP: helper threads search the same position into the shared
    /// table until the main thread, which keeps the limits, has finished.
    #[cfg(not(target_arch = "wasm32"))]
    fn search_smp(&mut self, board: &Board, limits: Limits) -> SearchInfo {
        self.ensure_geometry(board.geometry());
        let helpers = self.options.threads as usize - 1;
        let options = SearchOptions {
            threads: 1,
            ..self.options
        };
        let stale = self.helpers.len() != helpers
            || self.helpers.iter().any(|h| {
                !Arc::ptr_eq(&h.tt, &self.tt)
                    || h.eval.geometry() != self.eval.geometry()
                    || h.eval.weights != self.eval.weights
                    || h.eval.net().map(Arc::as_ptr) != self.eval.net().map(Arc::as_ptr)
                    || h.options != options
            });
        if stale {
            self.helpers = (0..helpers)
                .map(|i| {
                    let mut h = Engine::bare(self.eval.geometry(), self.eval.weights, 1);
                    h.eval.set_net(self.eval.net().cloned());
                    h.tt = Arc::clone(&self.tt);
                    h.options = options;
                    h.depth_offset = (i as u32 + 1) & 1;
                    h.own_age = false;
                    h
                })
                .collect();
        }
        let abort = Arc::new(AtomicBool::new(false));
        let mut helpers = std::mem::take(&mut self.helpers);
        if !std::mem::take(&mut self.keep_age) {
            self.tt.new_search();
        }
        self.own_age = false;
        let mut info = std::thread::scope(|s| {
            for h in helpers.iter_mut() {
                h.abort = Some(Arc::clone(&abort));
                s.spawn(move || {
                    h.search_thread(board, Limits::default());
                });
            }
            let info = self.search_thread(board, limits);
            abort.store(true, Relaxed);
            info
        });
        self.own_age = true;
        for h in helpers.iter_mut() {
            info.nodes += h.nodes;
            h.abort = None;
        }
        self.helpers = helpers;
        info
    }

    /// The search on this thread alone.
    fn search_thread(&mut self, board: &Board, limits: Limits) -> SearchInfo {
        let start = Instant::now();
        self.ensure_geometry(board.geometry());
        if self.own_age && !std::mem::take(&mut self.keep_age) {
            self.tt.new_search();
        }
        for side in self.history.iter_mut() {
            for h in side.iter_mut() {
                *h /= 4;
            }
        }
        if self.options.killers {
            self.killers.iter_mut().for_each(|k| *k = [NO_MOVE; 2]);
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
            proven: None,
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
        // A forced move (the one block of an opponent's win, or the one move
        // that is not right under an opponent's win) is the only move
        // searched, so even a search stopped early plays it, and on a clock
        // it gets a short search for its score and line, not a long think.
        // With no such move the game is lost, and a short search says so.
        let safe = if self.options.forced {
            Some(safe_moves(board))
        } else {
            None
        };
        let mut limits = limits;
        let timed = limits.time.is_some() || limits.soft.is_some() || limits.nodes.is_some();
        if safe.as_ref().is_some_and(|m| m.len() <= 1) && timed && limits.depth.is_none() {
            limits.depth = Some(ONE_MOVE_DEPTH);
        }
        let max_depth = limits.depth.unwrap_or(empties).clamp(1, empties);

        // Root order: centre first; refined after each iteration.
        let geo = board.geometry();
        let mut root_moves = legal.clone();
        if let Some(keep) = &self.root_filter {
            root_moves.retain(|m| keep.contains(m));
            if root_moves.is_empty() {
                root_moves = legal.clone();
            }
        }
        if let Some(m) = safe.filter(|m| m.len() == 1) {
            root_moves = m;
        }
        root_moves.sort_by_key(|&c| (2 * c as i32 - (geo.cols as i32 - 1)).abs());
        info.best_move = Some(root_moves[0]);
        let prev_score = self
            .last_search
            .and_then(|(p, s)| (p + 2 == plies).then_some(s));
        let mut timer = match limits.soft {
            Some(soft) if self.options.time_manager && limits.depth.is_none() => Some(
                MoveTimer::new(soft, limits.time, self.options.tm_base, prev_score),
            ),
            _ => None,
        };

        let first = std::mem::replace(&mut self.start_depth, 1).clamp(1, max_depth);
        let full_slice = std::mem::take(&mut self.full_slice);
        for depth in first..=max_depth {
            let depth = (depth + self.depth_offset).min(max_depth);
            let (score, mv, complete) = self.aspiration(board, depth, &mut root_moves, &info);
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
            if let Some(t) = timer.as_mut().filter(|_| !full_slice) {
                if !t.keep_going(depth, mv, score, info.elapsed, root_moves.len()) {
                    break;
                }
            } else if limits.depth.is_none() && !full_slice {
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
        if info.depth > 0 && !full_slice {
            self.last_search = Some((plies, info.score));
        }
        info
    }

    /// One iteration, inside an aspiration window around the last score when
    /// that option is on, widened and searched again whenever the score falls
    /// outside it.
    fn aspiration(
        &mut self,
        b: &Board,
        depth: u32,
        moves: &mut Vec<usize>,
        last: &SearchInfo,
    ) -> (i32, usize, bool) {
        let w = self.options.aspiration;
        if w <= 0 || depth < 4 || last.depth == 0 || is_mate_score(last.score) {
            return self.root(b, depth, moves, -INF, INF);
        }
        let mut delta = w;
        let mut alpha = (last.score - delta).max(-INF);
        let mut beta = (last.score + delta).min(INF);
        loop {
            let (score, mv, complete) = self.root(b, depth, moves, alpha, beta);
            if !complete {
                return (score, mv, false);
            }
            if score <= alpha && alpha > -INF {
                delta *= 4;
                alpha = if delta >= 64 * w {
                    -INF
                } else {
                    (score - delta).max(-INF)
                };
            } else if score >= beta && beta < INF {
                delta *= 4;
                beta = if delta >= 64 * w {
                    INF
                } else {
                    (score + delta).min(INF)
                };
            } else {
                return (score, mv, true);
            }
        }
    }

    fn root(
        &mut self,
        b: &Board,
        depth: u32,
        moves: &mut Vec<usize>,
        mut alpha: i32,
        beta: i32,
    ) -> (i32, usize, bool) {
        let alpha_orig = alpha;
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
            if alpha >= beta {
                break; // only inside an aspiration window
            }
        }
        if let Some(pos) = moves.iter().position(|&m| m == best_move) {
            let m = moves.remove(pos);
            moves.insert(0, m);
        }
        let bound = if best_score <= alpha_orig {
            Bound::Upper
        } else if best_score >= beta {
            Bound::Lower
        } else {
            Bound::Exact
        };
        self.tt
            .store(b.hash(), best_score, depth, bound, Some(best_move));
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
            if self.abort.as_ref().is_some_and(|a| a.load(Relaxed)) {
                self.stop = true;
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
        let opts = self.options;
        let ply = plies as usize;
        let killers = if opts.killers {
            self.killers[ply]
        } else {
            [NO_MOVE; 2]
        };
        let threats_now = if opts.lmr {
            winning_cells(mine, mask, full, stride).count_ones() as i64
        } else {
            0
        };
        // (ordering key, column, quiet: makes no new threat and is not the
        // hash or a killer move, so it may be reduced)
        let mut list = [(0i64, 0usize, false); MAX_COLS];
        let mut n = 0;
        let mut bits = candidates;
        while bits != 0 {
            let cell = 1u128 << bits.trailing_zeros();
            bits ^= cell;
            let col = geo.col_of(cell.trailing_zeros() as usize);
            let (key, quiet) = if col as u8 == tt_move {
                (1i64 << 50, false)
            } else {
                let threats =
                    winning_cells(mine | cell, mask | cell, full, stride).count_ones() as i64;
                let centre = geo.cols as i64 - (2 * col as i64 - (geo.cols as i64 - 1)).abs();
                let killer = if col as u8 == killers[0] {
                    1i64 << 31
                } else if col as u8 == killers[1] {
                    1i64 << 30
                } else {
                    0
                };
                (
                    (threats << 32)
                        + killer
                        + ((self.history[side][col].min(1 << 24) as i64) << 4)
                        + centre,
                    killer == 0 && threats <= threats_now,
                )
            };
            list[n] = (key, col, quiet);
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
        let reduce_from = if opts.lmr && !single && depth >= opts.lmr_depth {
            opts.lmr_moves as usize
        } else {
            usize::MAX
        };
        for (i, &(_, col, quiet)) in list[..n].iter().enumerate() {
            let mut child = *b;
            child.play(col);
            let s = if i == 0 {
                -self.negamax(&child, child_depth, -beta, -alpha)
            } else {
                // A late quiet move is first searched one ply shallower; only
                // if it beats alpha there does it get the full depth.
                let reduced = i >= reduce_from && quiet;
                let mut s = if reduced {
                    -self.negamax(&child, child_depth - 1, -alpha - 1, -alpha)
                } else {
                    alpha + 1
                };
                if s > alpha && !self.stop {
                    s = -self.negamax(&child, child_depth, -alpha - 1, -alpha);
                }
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
                if opts.killers && col as u8 != tt_move && self.killers[ply][0] != col as u8 {
                    self.killers[ply][1] = self.killers[ply][0];
                    self.killers[ply][0] = col as u8;
                }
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

/// Thinking on the opponent's time.
///
/// Native builds ponder on a background thread: [`Engine::ponder_start`]
/// right after the engine's move, and the engine's next search stops it
/// first. The browser has no threads, so the WebAssembly build calls
/// [`Engine::ponder_slice`] again and again in short slices, letting other
/// messages through between them. Either way the ponder search writes into
/// the engine's own transposition table, and the next search reads its
/// results: when the opponent plays the reply it looked at most, the engine
/// starts several plies deeper.
impl Engine {
    /// Whether and how the engine ponders. The library default is
    /// [`PonderMode::Off`]; the `c4` command line turns it on.
    pub fn set_ponder(&mut self, mode: PonderMode) {
        if mode == PonderMode::Off {
            self.ponder_stop();
        }
        self.ponder_mode = mode;
    }

    pub fn ponder_mode(&self) -> PonderMode {
        self.ponder_mode
    }

    pub fn ponder_stats(&self) -> PonderStats {
        self.ponder_stats
    }

    /// True while a ponder search runs on its own thread.
    pub fn is_pondering(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.ponder_job.is_some()
        }
        #[cfg(target_arch = "wasm32")]
        {
            false
        }
    }

    /// The position a ponder of `board` (the opponent to move) searches:
    /// `board` itself, or with [`PonderMode::Predict`] the position after
    /// the reply the table expects. `None` when there is nothing to ponder.
    /// ([`PonderMode::Wide`] starts from `board` and picks its replies itself.)
    pub fn ponder_target(&mut self, board: &Board) -> Option<Board> {
        if self.ponder_mode == PonderMode::Off || board.is_over() {
            return None;
        }
        self.ensure_geometry(board.geometry());
        let mut target = *board;
        if self.ponder_mode == PonderMode::Predict {
            let predicted = self
                .tt
                .probe(board.hash())
                .map(|e| e.best)
                .filter(|&m| m != NO_MOVE && board.can_play(m as usize));
            if let Some(m) = predicted {
                target.play(m as usize);
                if target.is_over() {
                    return None; // the expected reply ends the game
                }
            }
        }
        Some(target)
    }

    /// Start pondering: WebAssembly has no threads, so this does nothing
    /// there; the browser calls [`Engine::ponder_slice`] instead.
    #[cfg(target_arch = "wasm32")]
    pub fn ponder_start(&mut self, _board: &Board) {}

    /// Start pondering on `board`, the position with the opponent to move
    /// (the engine has just played), on a background thread. Does nothing
    /// when pondering is off or the game is over. The search runs until
    /// [`Engine::ponder_stop`], which the next [`Engine::search`] and
    /// [`Engine::clear`] call first.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn ponder_start(&mut self, board: &Board) {
        self.ponder_stop();
        let Some(target) = self.ponder_target(board) else {
            return;
        };
        let mut p = self.take_ponder_engine();
        let abort = Arc::new(AtomicBool::new(false));
        p.abort = Some(Arc::clone(&abort));
        self.ponder_target = Some((target.hash(), 0));
        self.ponder_stats.ponders += 1;
        let mode = self.ponder_mode;
        let predicted = target.hash() != board.hash();
        let handle = std::thread::Builder::new()
            .name("c4-ponder".into())
            .spawn(move || {
                if mode == PonderMode::Wide {
                    let (info, covered) = p.ponder_wide(&target);
                    return (p, info, covered);
                }
                let info = p.search(&target, Limits::default());
                let covered = if predicted {
                    vec![target.hash()]
                } else {
                    vec![]
                };
                (p, info, covered)
            })
            .expect("start the ponder thread");
        self.ponder_job = Some(PonderJob {
            abort,
            handle: Some(handle),
        });
    }

    /// Stop pondering, if the engine is, and wait for the ponder thread.
    /// Returns what the ponder search had reached.
    pub fn ponder_stop(&mut self) -> Option<SearchInfo> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let mut job = self.ponder_job.take()?;
            job.abort.store(true, Relaxed);
            let (mut p, info, covered) = job.handle.take()?.join().ok()?;
            p.abort = None;
            self.ponder_covered = covered;
            self.ponder_engine = Some(p);
            self.ponder_stats.nodes += info.nodes;
            if let Some((key, _)) = self.ponder_target {
                self.ponder_target = Some((key, info.depth));
            }
            // Keep the table's age: the ponder search's entries count as
            // this search's, so they are not the first to be replaced.
            self.keep_age = true;
            Some(info)
        }
        #[cfg(target_arch = "wasm32")]
        {
            None
        }
    }

    /// Ponder on `board` (the opponent to move) for one slice of at most
    /// `limits`, on this thread. Slices on the same position continue one
    /// another: each starts at the depth the last one completed and keeps
    /// the table's age. This is how the browser ponders; native code can
    /// use it too. Returns `None` when there is nothing to ponder.
    pub fn ponder_slice(&mut self, board: &Board, limits: Limits) -> Option<SearchInfo> {
        self.ponder_stop();
        let target = self.ponder_target(board)?;
        let key = target.hash();
        let mut depth = 0;
        match self.ponder_target {
            Some((k, d)) if k == key => {
                depth = d;
                self.keep_age = true;
            }
            _ => self.ponder_stats.ponders += 1,
        }
        self.start_depth = depth.max(1);
        self.full_slice = true;
        // Searching here must not count as a ponder hit or miss.
        self.ponder_target = None;
        let mut info = self.search(&target, limits);
        self.full_slice = false;
        self.ponder_stats.nodes += info.nodes;
        // The depth pondering has completed on this position so far.
        info.depth = info.depth.max(depth);
        self.ponder_target = Some((key, info.depth));
        self.keep_age = true;
        Some(info)
    }

    /// The engine that ponders: the last one, if it still matches this
    /// engine, or a new one sharing this engine's table.
    #[cfg(not(target_arch = "wasm32"))]
    fn take_ponder_engine(&mut self) -> Box<Engine> {
        // The endgame solver has its own budget and no stop signal: the
        // ponder leaves it to the real search.
        let options = SearchOptions {
            endgame: 0,
            ..self.options
        };
        if let Some(p) = self.ponder_engine.take() {
            if Arc::ptr_eq(&p.tt, &self.tt)
                && p.eval.geometry() == self.eval.geometry()
                && p.eval.weights == self.eval.weights
                && p.eval.net().map(Arc::as_ptr) == self.eval.net().map(Arc::as_ptr)
                && p.options == options
            {
                return p;
            }
        }
        let mut p = Engine::bare(self.eval.geometry(), self.eval.weights, 1);
        p.eval.set_net(self.eval.net().cloned());
        p.tt = Arc::clone(&self.tt);
        p.options = options;
        p.history = self.history;
        Box::new(p)
    }

    /// [`PonderMode::Wide`]: rank the replies to `opp` with a short search
    /// of each, then deepen the best [`WIDE_REPLIES`] one ply at a time in
    /// turn, ranking them again after each round. Returns the deepest
    /// round's last search and the positions it covered.
    #[cfg(not(target_arch = "wasm32"))]
    fn ponder_wide(&mut self, opp: &Board) -> (SearchInfo, Vec<u64>) {
        let aborted = |e: &Engine| e.abort.as_ref().is_some_and(|a| a.load(Relaxed));
        let mut replies: Vec<(i32, Board)> = vec![];
        let mut last = self.search(opp, Limits::depth(1));
        for c in opp.legal_moves() {
            let mut b = *opp;
            b.play(c);
            if b.is_over() {
                continue; // a reply that ends the game needs no answer
            }
            let info = self.search(&b, Limits::depth(WIDE_RANK_DEPTH));
            if aborted(self) {
                return (last, vec![]);
            }
            replies.push((-info.score, b));
            last = info;
        }
        replies.sort_by_key(|r| std::cmp::Reverse(r.0));
        replies.truncate(WIDE_REPLIES);
        let covered: Vec<u64> = replies.iter().map(|r| r.1.hash()).collect();
        let empties = opp.geometry().cells() as u32 - opp.plies();
        for depth in WIDE_RANK_DEPTH + 1..empties {
            for (score, b) in replies.iter_mut() {
                let info = self.search(b, Limits::depth(depth));
                if aborted(self) {
                    return (last, covered);
                }
                *score = -info.score;
                last = info;
            }
            replies.sort_by_key(|r| std::cmp::Reverse(r.0));
        }
        (last, covered)
    }
}
