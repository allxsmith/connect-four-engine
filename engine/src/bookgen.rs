//! Building the opening book by deep offline search.
//!
//! For one board size the builder:
//!
//! 1. stores **every** position up to `full` plies (by default 3). That covers
//!    the first move, the pie decision (ply 1) and the swap decision (ply 3),
//!    and lets the first player pick a balanced pie or swap opening from book
//!    scores alone;
//! 2. grows a **both-sides tree** from the empty board to `tree` plies: where
//!    a side is "us", only the book move is followed, and every reply of the
//!    other side is stored. Doing that for both colours covers the book for
//!    whichever colour the engine plays;
//! 3. grows the same kind of tree after the engine's own pie and swap
//!    openings (from the book), to `plan_tree` plies, so the lines that follow
//!    its own openings are deeper than the rest.
//!
//! Each position gets a fixed-depth search with a cleared transposition table
//! (or, with `solve_nodes`, a win/draw/loss proof first), so a book built with
//! the same settings is the same whatever the number of threads.

use crate::board::{Board, Color, Geometry};
use crate::book::{canonical_key, Book, BookScore};
use crate::eval::EvalWeights;
use crate::opening::OpeningRule;
use crate::search::{Engine, Limits};
use crate::solver::{Solver, Wdl};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::Instant;

#[derive(Clone, Debug)]
pub struct GenConfig {
    pub geo: Geometry,
    /// Store every position up to this ply.
    pub full: u32,
    /// Both-sides tree from the empty board up to this ply.
    pub tree: u32,
    /// Both-sides tree after the book's own pie and swap openings, up to this ply.
    pub plan_tree: u32,
    /// Search depth for each position.
    pub depth: u32,
    /// Optional node cap per position (deterministic, unlike a time limit).
    pub nodes: Option<u64>,
    pub threads: usize,
    /// Transposition table per thread, in MB.
    pub hash_mb: usize,
    /// Try to prove each position won, drawn or lost within this many nodes
    /// before searching (worth it on 6x7).
    pub solve_nodes: Option<u64>,
}

impl GenConfig {
    pub fn new(geo: Geometry) -> GenConfig {
        GenConfig {
            geo,
            full: 3,
            tree: 0,
            plan_tree: 0,
            depth: 12,
            nodes: None,
            threads: 1,
            hash_mb: 64,
            solve_nodes: None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct GenStats {
    /// Positions searched or solved in this run.
    pub evaluated: usize,
    /// Of those, proven results.
    pub proven: usize,
    /// Positions already in the book deep enough.
    pub reused: usize,
}

const RED: u8 = 1;
const YELLOW: u8 = 2;

fn colour_bit(c: Color) -> u8 {
    match c {
        Color::Red => RED,
        Color::Yellow => YELLOW,
    }
}

#[derive(Clone, Copy)]
struct Node {
    board: Board,
    /// Colours the engine may be playing on the way to this position.
    ours: u8,
    /// Expand children up to this ply.
    horizon: u32,
}

type Levels = BTreeMap<u32, BTreeMap<u64, Node>>;

fn add(levels: &mut Levels, board: Board, ours: u8, horizon: u32) {
    let (key, _) = canonical_key(&board);
    let level = levels.entry(board.plies()).or_default();
    level
        .entry(key)
        .and_modify(|n| {
            n.ours |= ours;
            n.horizon = n.horizon.max(horizon);
        })
        .or_insert(Node {
            board,
            ours,
            horizon,
        });
}

/// One position's book result: move, score, depth.
fn evaluate(
    engine: &mut Engine,
    solver: Option<&mut Solver>,
    b: &Board,
    cfg: &GenConfig,
) -> (usize, BookScore, u32) {
    let limits = Limits {
        depth: Some(cfg.depth),
        nodes: cfg.nodes,
        time: None,
        soft: None,
    };
    let search = |engine: &mut Engine| {
        engine.clear();
        let info = engine.search(b, limits);
        let score = BookScore::from_search(info.score, b.plies(), info.solved);
        (
            info.best_move.expect("position is not over"),
            score,
            info.depth,
        )
    };
    if let (Some(solver), Some(n)) = (solver, cfg.solve_nodes) {
        solver.clear();
        if let Some(sol) = solver.solve(b, Some(n)) {
            return match sol.value {
                Wdl::Win => (sol.best, BookScore::Win(None), 127),
                Wdl::Draw => (sol.best, BookScore::Draw, 127),
                Wdl::Loss => {
                    // Lost anyway: keep the search's most stubborn move.
                    let (col, score, _) = search(engine);
                    let score = if score.is_proven() {
                        score
                    } else {
                        BookScore::Loss(None)
                    };
                    (col, score, 127)
                }
            };
        }
    }
    search(engine)
}

/// Depth at which a stored position counts as done. With a node cap the
/// search may stop an iteration or two short of `depth`; such a result is
/// what the same settings give again, so it is not searched a second time.
fn done_depth(cfg: &GenConfig) -> u32 {
    if cfg.nodes.is_some() {
        cfg.depth.saturating_sub(2)
    } else {
        cfg.depth
    }
}

/// Evaluate every node of some levels that the book lacks, in parallel, as
/// one queue: the threads take positions in order (shallowest ply first, the
/// slowest searches) and none waits for a level to finish while another
/// still has work.
fn evaluate_levels<'a>(
    book: &mut Book,
    levels: impl IntoIterator<Item = &'a BTreeMap<u64, Node>>,
    cfg: &GenConfig,
    stats: &mut GenStats,
    checkpoint: &mut dyn FnMut(&Book),
    log: &mut dyn FnMut(String),
) {
    let mut total = 0;
    let mut todo: Vec<Board> = vec![];
    for nodes in levels {
        total += nodes.len();
        todo.extend(
            nodes
                .values()
                .filter(|n| !book.has(&n.board, done_depth(cfg)))
                .map(|n| n.board),
        );
    }
    stats.reused += total - todo.len();
    if todo.is_empty() {
        return;
    }
    let (lo, hi) = (todo[0].plies(), todo[todo.len() - 1].plies());
    let plies = if lo == hi {
        format!("ply {lo}")
    } else {
        format!("plies {lo}-{hi}")
    };
    log(format!(
        "{} {plies}: {total} positions, {} to evaluate",
        cfg.geo,
        todo.len()
    ));
    let start = Instant::now();
    let next = AtomicUsize::new(0);
    let (tx, rx) = mpsc::channel();
    let threads = cfg.threads.max(1).min(todo.len());
    std::thread::scope(|s| {
        for _ in 0..threads {
            let tx = tx.clone();
            let todo = &todo;
            let next = &next;
            s.spawn(move || {
                let mut engine = Engine::new(cfg.geo, EvalWeights::tuned(cfg.geo), cfg.hash_mb);
                let mut solver = cfg.solve_nodes.map(|_| Solver::new(cfg.hash_mb));
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= todo.len() {
                        break;
                    }
                    let r = evaluate(&mut engine, solver.as_mut(), &todo[i], cfg);
                    if tx.send((i, r)).is_err() {
                        break;
                    }
                }
            });
        }
        drop(tx);
        let mut done = 0;
        for (i, (col, score, depth)) in rx {
            book.insert(&todo[i], col, score, depth, false);
            stats.evaluated += 1;
            if score.is_proven() {
                stats.proven += 1;
            }
            done += 1;
            let every = (todo.len() / 20).max(1);
            if done % every == 0 || done == todo.len() {
                checkpoint(book);
                let el = start.elapsed().as_secs_f64();
                log(format!(
                    "  {done}/{} done, {:.0}s, about {:.0}s left",
                    todo.len(),
                    el,
                    el / done as f64 * (todo.len() - done) as f64
                ));
            }
        }
    });
}

/// Grow the book for one board size. `checkpoint` is called as levels finish
/// (to save progress), `log` with progress lines.
pub fn build(
    book: &mut Book,
    cfg: &GenConfig,
    checkpoint: &mut dyn FnMut(&Book),
    log: &mut dyn FnMut(String),
) -> GenStats {
    let mut stats = GenStats::default();
    let geo = cfg.geo;
    let both = RED | YELLOW;

    // 1. Every position up to `full` plies.
    let mut levels: Levels = BTreeMap::new();
    add(&mut levels, Board::new(geo), both, 0);
    for ply in 0..cfg.full {
        let current: Vec<Board> = levels
            .get(&ply)
            .map(|l| l.values().map(|n| n.board).collect())
            .unwrap_or_default();
        for b in current {
            for c in b.legal_moves() {
                if b.is_winning_move(c) {
                    continue;
                }
                let mut child = b;
                child.play(c);
                add(&mut levels, child, both, 0);
            }
        }
    }
    // These levels do not depend on each other: one queue for all of them.
    evaluate_levels(book, levels.values(), cfg, &mut stats, checkpoint, log);
    let proved = back_up(book, &levels);
    if proved > 0 {
        log(format!(
            "{geo}: {proved} positions proven from their children"
        ));
        stats.proven += proved;
        checkpoint(book);
    }

    // 2 and 3. Both-sides trees from the empty board and from our own openings.
    let mut levels: Levels = BTreeMap::new();
    if cfg.tree > 0 {
        add(&mut levels, Board::new(geo), both, cfg.tree);
    }
    if cfg.plan_tree > 0 {
        for rule in [OpeningRule::Pie, OpeningRule::Swap] {
            if let Some((plan, score)) = book.opening_plan(geo, rule) {
                let b = Board::from_moves(geo, &plan).expect("plan is legal");
                let shown: Vec<String> = plan.iter().map(|c| (c + 1).to_string()).collect();
                log(format!(
                    "{geo} {rule} opening plan {} ({} for Red)",
                    shown.join(","),
                    score
                ));
                add(&mut levels, b, both, cfg.plan_tree);
            }
        }
    }
    let mut ply = 0;
    loop {
        match levels.keys().next_back() {
            Some(&last) if ply <= last => {}
            _ => break,
        }
        let Some(nodes) = levels.get(&ply).cloned() else {
            ply += 1;
            continue;
        };
        evaluate_levels(book, [&nodes], cfg, &mut stats, checkpoint, log);
        for n in nodes.values() {
            if ply >= n.horizon {
                continue;
            }
            let Some(m) = book.probe(&n.board) else {
                continue;
            };
            // A forced result with a known distance is found again by the
            // search in play, so there is no need to book further.
            if matches!(m.score, BookScore::Win(Some(_)) | BookScore::Loss(Some(_))) {
                continue;
            }
            let me = colour_bit(n.board.side_to_move());
            let them = both ^ me;
            for c in n.board.legal_moves() {
                if n.board.is_winning_move(c) {
                    continue;
                }
                let mut child = n.board;
                child.play(c);
                // Skip blunders that hand over an immediate win.
                if child
                    .legal_moves()
                    .iter()
                    .any(|&r| child.is_winning_move(r))
                {
                    continue;
                }
                let mut ours = n.ours & them;
                if c == m.col {
                    ours |= n.ours & me;
                }
                if ours != 0 {
                    add(&mut levels, child, ours, n.horizon);
                }
            }
        }
        ply += 1;
    }
    stats
}

/// Prove positions from proven children, deepest ply first: a position is won
/// if some move wins at once or leaves the opponent a proven loss, and has a
/// proven value if every child does. This is how the 6x7 book gets proven
/// results for the first plies, where the solver alone runs out of nodes.
/// Returns how many positions were newly proven.
fn back_up(book: &mut Book, levels: &Levels) -> usize {
    let mut proved = 0;
    for nodes in levels.values().rev() {
        for n in nodes.values() {
            let b = n.board;
            if book.entry(&b).is_some_and(|e| e.score.is_proven()) {
                continue;
            }
            let cols = b.geometry().cols as i32;
            let mut moves = b.legal_moves();
            moves.sort_by_key(|&c| ((2 * c as i32 - (cols - 1)).abs(), c));
            let mut best: Option<(i32, usize, BookScore)> = None;
            let mut all_proven = true;
            for c in moves {
                let score = if b.is_winning_move(c) {
                    BookScore::Win(Some(1))
                } else {
                    let mut child = b;
                    child.play(c);
                    match book.entry(&child) {
                        Some(e) if e.score.is_proven() => match e.score.flip() {
                            BookScore::Win(Some(d)) => BookScore::Win(Some(d + 1)),
                            BookScore::Loss(Some(d)) => BookScore::Loss(Some(d + 1)),
                            other => other,
                        },
                        _ => {
                            all_proven = false;
                            continue;
                        }
                    }
                };
                let rank = match score {
                    BookScore::Win(_) => 1,
                    BookScore::Draw => 0,
                    _ => -1,
                };
                if best.is_none_or(|(r, _, _)| rank > r) {
                    best = Some((rank, c, score));
                }
            }
            let Some((rank, col, score)) = best else {
                continue;
            };
            if rank == 1 || all_proven {
                // In a lost position keep the search's (most stubborn) move.
                let col = match book.probe(&b) {
                    Some(m) if rank == -1 => m.col,
                    _ => col,
                };
                book.insert(&b, col, score, 127, true);
                proved += 1;
            }
        }
    }
    proved
}

/// Count of positions per ply in a book section, for reports.
pub fn ply_histogram(book: &Book, geo: Geometry) -> BTreeMap<u8, (usize, u8, u8, usize)> {
    // ply -> (entries, min depth, max depth, proven)
    let mut h: BTreeMap<u8, (usize, u8, u8, usize)> = BTreeMap::new();
    if let Some(s) = book.section(geo) {
        for e in &s.entries {
            let v = h.entry(e.ply).or_insert((0, u8::MAX, 0, 0));
            v.0 += 1;
            v.1 = v.1.min(e.depth);
            v.2 = v.2.max(e.depth);
            if e.score.is_proven() {
                v.3 += 1;
            }
        }
    }
    h
}
