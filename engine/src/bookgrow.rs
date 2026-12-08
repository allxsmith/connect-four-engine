//! Growing a deep opening book by best-first expansion ("drop-out
//! expansion") with negamax backup.
//!
//! The book grows as a tree of positions, each with a deep fixed-depth
//! search result (its *leaf* value). A position is *expanded* once every
//! reasonable reply has its own search result; its value is then the best of
//! its children's values (negamax), not its own search. So a well-expanded
//! position is worth a search several plies deeper than any single search.
//!
//! Which position to expand next is decided by a *reach cost*: how likely the
//! game is to get there. Every ply costs `ply_cost`, and a move that is worse
//! than the best one at its position costs extra in proportion to how much
//! worse it is (`delta / scale`). The positions with the lowest cost are
//! expanded first, so the book goes deepest along the best lines and still
//! covers sensible deviations, while clearly won or lost lines (beyond
//! `cutoff`) are left alone.
//!
//! The roots reflect BGA's opening rules:
//!
//! * every position after the three swap discs (ply 3) is a root, with a
//!   cost of `|value| / scale + swap_offset`: under the swap rule the
//!   second player takes the better colour, so a strong first player picks a
//!   balanced opening, and balanced openings get the most work;
//! * every position after the first disc (ply 1) is a pie root, with a cost
//!   of `|value| / scale + pie_offset`;
//! * the empty board is the root for games without an opening rule, with a
//!   cost of `standard_offset`.
//!
//! All positions up to ply `full` are expanded first, whatever their cost.
//!
//! The raw search results live in a *state* book, saved after every batch,
//! so a build can be stopped and resumed (or carried on later on a bigger
//! machine). [`backed_up_book`] turns the state into the playing book.
//!
//! Every core stays busy: while one batch's last searches finish, the next
//! batch, picked from the tree as it stood before, is already running. The
//! positions that batch expands are the *pending* list, saved with the state,
//! so a stopped build resumes exactly where it was and gives the same book.
//! Each search is reproducible (the hash table is cleared at the start of
//! each expanded position), so a build gives the same book on any number of
//! threads.

use crate::board::{Board, Geometry};
use crate::book::{canonical_key, engine_score, Book, BookScore, Entry};
use crate::eval::EvalWeights;
use crate::search::{Engine, EvalKind, Limits, MATE};
use crate::time::Instant;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Mutex};

/// Scores beyond this are wins or losses found by the search.
const MATE_BOUND: i32 = MATE - 1000;

#[derive(Clone, Debug)]
pub struct GrowConfig {
    pub geo: Geometry,
    /// Expand every position up to this ply first.
    pub full: u32,
    /// Search depth for each new position.
    pub depth: u32,
    /// Optional node cap per position (deterministic, unlike a time limit).
    pub nodes: Option<u64>,
    pub threads: usize,
    /// Transposition table per thread, in MB.
    pub hash_mb: usize,
    /// Positions expanded per batch (their new children are searched in parallel).
    pub batch: usize,
    /// Stop after this many new positions (searched in this run).
    pub budget: usize,
    /// Stop after this many seconds (checked between batches).
    pub seconds: Option<f64>,
    /// Never expand positions at or beyond this ply.
    pub max_ply: u32,
    /// Cost of one ply.
    pub ply_cost: f64,
    /// Evaluation units that cost as much as one ply.
    pub scale: f64,
    /// Extra cost of the swap roots (ply 3), on top of `|value| / scale`.
    pub swap_offset: f64,
    /// Extra cost of the pie roots (ply 1), on top of `|value| / scale`.
    pub pie_offset: f64,
    /// Cost of the empty board (games without an opening rule).
    pub standard_offset: f64,
    /// Positions scored beyond this (either way) are not expanded.
    pub cutoff: i32,
    /// Search the children of one expanded position one after another with
    /// one hash table, cleared only between positions, instead of a cleared
    /// table for every child. Siblings share most of their trees, so this
    /// needs fewer nodes.
    pub share_hash: bool,
    /// The evaluation the searches use: the size's built-in network by
    /// default (classic where the size has none), the one the engine plays
    /// with. One state file should be grown with one evaluation throughout.
    pub eval: EvalKind,
}

impl GrowConfig {
    pub fn new(geo: Geometry) -> GrowConfig {
        GrowConfig {
            geo,
            full: 3,
            depth: 13,
            nodes: None,
            threads: 1,
            hash_mb: 64,
            batch: 16,
            budget: 1000,
            seconds: None,
            max_ply: 40,
            ply_cost: 1.0,
            scale: 60.0,
            swap_offset: 0.0,
            pie_offset: 3.0,
            standard_offset: 3.0,
            cutoff: 600,
            share_hash: true,
            eval: EvalKind::Net,
        }
    }
}

/// Replies worth booking: none if the side to move wins at once (the game is
/// decided), otherwise every move that does not hand over an immediate win.
/// Centre columns first.
pub fn book_children(b: &Board) -> Vec<(usize, Board)> {
    if b.is_over() {
        return vec![];
    }
    let mut moves = b.legal_moves();
    if moves.iter().any(|&c| b.is_winning_move(c)) {
        return vec![];
    }
    let cols = b.geometry().cols as i32;
    moves.sort_by_key(|&c| ((2 * c as i32 - (cols - 1)).abs(), c));
    moves
        .into_iter()
        .filter_map(|c| {
            let mut child = *b;
            child.play(c);
            if child
                .legal_moves()
                .iter()
                .any(|&r| child.is_winning_move(r))
            {
                None
            } else {
                Some((c, child))
            }
        })
        .collect()
}

/// One position of the tree.
#[derive(Clone, Debug)]
pub struct Node {
    pub board: Board,
    /// The raw search result.
    pub leaf: Entry,
    /// Children (move, canonical key), when every book child is searched.
    pub children: Option<Vec<(usize, u64)>>,
    /// Negamax value for the side to move (engine scale).
    pub value: i32,
    /// Best move in `board`'s own orientation.
    pub best: usize,
    /// Search depth of the leaf this value comes from plus the plies to it.
    pub depth: u32,
    /// Plies of book below this position along the best line.
    pub height: u32,
    /// How likely the game is to get here (lower is likelier).
    pub reach: f64,
}

/// The tree spanned by a state book: every position reachable from the empty
/// board through searched positions.
pub struct Tree {
    pub geo: Geometry,
    pub nodes: HashMap<u64, Node>,
    /// Keys by ply.
    pub by_ply: BTreeMap<u32, Vec<u64>>,
}

impl Tree {
    pub fn build(state: &Book, cfg: &GrowConfig) -> Tree {
        let geo = cfg.geo;
        let mut nodes: HashMap<u64, Node> = HashMap::new();
        let mut by_ply: BTreeMap<u32, Vec<u64>> = BTreeMap::new();
        let root = Board::new(geo);
        let mut frontier = vec![root];
        let mut seen: HashSet<u64> = HashSet::new();
        while let Some(b) = frontier.pop() {
            let (key, _) = canonical_key(&b);
            if !seen.insert(key) {
                continue;
            }
            let Some(leaf) = state.entry(&b) else {
                continue;
            };
            let kids = book_children(&b);
            let mut children = Some(Vec::with_capacity(kids.len()));
            if kids.is_empty() {
                children = None;
            }
            for (c, child) in kids {
                let (ck, _) = canonical_key(&child);
                if state.entry(&child).is_some() {
                    if let Some(v) = children.as_mut() {
                        v.push((c, ck));
                    }
                    frontier.push(child);
                } else {
                    children = None;
                }
            }
            let value = engine_score(leaf.score, b.plies());
            let best = state.probe(&b).map(|m| m.col).unwrap_or(0);
            by_ply.entry(b.plies()).or_default().push(key);
            nodes.insert(
                key,
                Node {
                    board: b,
                    leaf,
                    children,
                    value,
                    best,
                    depth: leaf.depth as u32,
                    height: 0,
                    reach: f64::INFINITY,
                },
            );
        }
        for keys in by_ply.values_mut() {
            keys.sort_unstable();
        }
        let mut tree = Tree { geo, nodes, by_ply };
        tree.back_up();
        tree.reach(cfg);
        tree
    }

    /// Negamax values, deepest ply first.
    fn back_up(&mut self) {
        let plies: Vec<u32> = self.by_ply.keys().rev().copied().collect();
        for ply in plies {
            for key in self.by_ply[&ply].clone() {
                let Some(children) = self.nodes[&key].children.clone() else {
                    continue;
                };
                let mut best: Option<(i32, usize, u32, u32)> = None;
                for (c, ck) in children {
                    let child = &self.nodes[&ck];
                    let v = -child.value;
                    if best.is_none_or(|(bv, _, _, _)| v > bv) {
                        best = Some((v, c, child.depth, child.height));
                    }
                }
                if let Some((v, c, d, h)) = best {
                    let n = self.nodes.get_mut(&key).unwrap();
                    n.value = v;
                    n.best = c;
                    n.depth = d + 1;
                    n.height = h + 1;
                }
            }
        }
    }

    /// Reach costs, shallowest ply first.
    fn reach(&mut self, cfg: &GrowConfig) {
        let plies: Vec<u32> = self.by_ply.keys().copied().collect();
        for ply in plies {
            for key in self.by_ply[&ply].clone() {
                let (value, children) = {
                    let n = self.nodes.get_mut(&key).unwrap();
                    let root = match ply {
                        0 => Some(cfg.standard_offset),
                        1 => Some(cfg.pie_offset),
                        3 => Some(cfg.swap_offset),
                        _ => None,
                    };
                    if let Some(off) = root {
                        let own = off + (n.value.abs().min(cfg.cutoff * 4) as f64) / cfg.scale;
                        n.reach = n.reach.min(own);
                    }
                    (n.value, n.children.clone())
                };
                let reach = self.nodes[&key].reach;
                let Some(children) = children else {
                    continue;
                };
                for (_, ck) in children {
                    let child = self.nodes.get_mut(&ck).unwrap();
                    let delta = (value - -child.value).clamp(0, cfg.cutoff * 4) as f64;
                    let r = reach + cfg.ply_cost + delta / cfg.scale;
                    if r < child.reach {
                        child.reach = r;
                    }
                }
            }
        }
    }

    /// Whether a position may be expanded.
    fn expandable(&self, n: &Node, cfg: &GrowConfig) -> bool {
        n.children.is_none()
            && n.board.plies() < cfg.max_ply
            && n.value.abs() <= cfg.cutoff
            && n.value.abs() < MATE_BOUND
            && !book_children(&n.board).is_empty()
    }

    /// Unexpanded positions with ply below `full`.
    fn unexpanded_below(&self, full: u32) -> Vec<Board> {
        let mut out = vec![];
        for (&ply, keys) in self.by_ply.range(..full) {
            let _ = ply;
            for k in keys {
                let n = &self.nodes[k];
                if n.children.is_none()
                    && n.value.abs() < MATE_BOUND
                    && !book_children(&n.board).is_empty()
                {
                    out.push(n.board);
                }
            }
        }
        out
    }

    /// The `k` cheapest expandable positions, leaving out `skip`.
    fn cheapest(&self, k: usize, cfg: &GrowConfig, skip: &HashSet<u64>) -> Vec<(f64, u64)> {
        let mut leaves: Vec<(f64, u64)> = self
            .nodes
            .iter()
            .filter(|(key, n)| {
                n.reach.is_finite() && self.expandable(n, cfg) && !skip.contains(key)
            })
            .map(|(&key, n)| (n.reach, key))
            .collect();
        leaves.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        leaves.truncate(k);
        leaves
    }

    /// The position at the end of `moves`, if it is in the tree.
    pub fn node(&self, b: &Board) -> Option<&Node> {
        self.nodes.get(&canonical_key(b).0)
    }
}

#[derive(Clone, Debug, Default)]
pub struct GrowStats {
    pub searched: usize,
    pub expanded: usize,
    pub batches: usize,
}

/// The search result for one position: best move, score and depth.
type Found = (usize, BookScore, u32);

fn search_one(engine: &mut Engine, b: &Board, cfg: &GrowConfig) -> Found {
    let info = engine.search(
        b,
        Limits {
            depth: Some(cfg.depth),
            nodes: cfg.nodes,
            time: None,
            soft: None,
        },
    );
    (
        info.best_move.expect("position is not over"),
        BookScore::from_search(info.score, b.plies(), info.solved),
        info.depth,
    )
}

/// Search one group of positions (the children of one expanded position):
/// with `share_hash`, one after another in one hash table, cleared first;
/// otherwise each in a cleared table.
fn search_group(engine: &mut Engine, group: &[Board], cfg: &GrowConfig) -> Vec<Found> {
    engine.clear();
    group
        .iter()
        .map(|b| {
            if !cfg.share_hash {
                engine.clear();
            }
            search_one(engine, b, cfg)
        })
        .collect()
}

/// One unit of work for the pool: a group of positions in a batch.
struct Task {
    batch: usize,
    index: usize,
    group: Vec<Board>,
}

/// Groups of positions the state lacks, one group per expanded position,
/// leaving out positions already searched, queued or in an earlier group.
fn new_groups(state: &Book, parents: &[Board], queued: &mut HashSet<u64>) -> Vec<Vec<Board>> {
    parents
        .iter()
        .map(|p| {
            book_children(p)
                .into_iter()
                .map(|(_, c)| c)
                .filter(|c| state.entry(c).is_none() && queued.insert(canonical_key(c).0))
                .collect::<Vec<Board>>()
        })
        .filter(|g| !g.is_empty())
        .collect()
}

/// A pool of search threads, fed groups and answering with their results.
struct Pool<'a> {
    tasks: mpsc::Sender<Task>,
    results: mpsc::Receiver<(usize, usize, Vec<Found>)>,
    _stop: std::marker::PhantomData<&'a AtomicBool>,
}

impl<'a> Pool<'a> {
    fn start<'s>(
        scope: &'s std::thread::Scope<'s, '_>,
        cfg: &'s GrowConfig,
        stop: &'a AtomicBool,
    ) -> Pool<'a>
    where
        'a: 's,
    {
        let (task_tx, task_rx) = mpsc::channel::<Task>();
        let (res_tx, res_rx) = mpsc::channel();
        let task_rx = std::sync::Arc::new(Mutex::new(task_rx));
        for _ in 0..cfg.threads.max(1) {
            let task_rx = std::sync::Arc::clone(&task_rx);
            let res_tx = res_tx.clone();
            scope.spawn(move || {
                let mut engine = Engine::new(cfg.geo, EvalWeights::tuned(cfg.geo), cfg.hash_mb);
                engine.set_eval(cfg.eval.clone());
                loop {
                    let task = match task_rx.lock().unwrap().recv() {
                        Ok(t) => t,
                        Err(_) => break,
                    };
                    if stop.load(Ordering::Relaxed) {
                        continue;
                    }
                    let found = search_group(&mut engine, &task.group, cfg);
                    if res_tx.send((task.batch, task.index, found)).is_err() {
                        break;
                    }
                }
            });
        }
        Pool {
            tasks: task_tx,
            results: res_rx,
            _stop: std::marker::PhantomData,
        }
    }
}

/// A batch of expansions in flight.
struct Batch {
    id: usize,
    /// The expanded positions (keys and reach costs).
    picks: Vec<(f64, u64)>,
    groups: Vec<Vec<Board>>,
    found: Vec<Option<Vec<Found>>>,
    left: usize,
}

/// Search every position in `todo` that the state lacks, on the pool's
/// threads, grouped by parent, and wait for all of them.
fn search_all(state: &mut Book, parents: &[Board], cfg: &GrowConfig) -> usize {
    let mut queued = HashSet::new();
    let groups = new_groups(state, parents, &mut queued);
    if groups.is_empty() {
        return 0;
    }
    let stop = AtomicBool::new(false);
    let mut found: Vec<Option<Vec<Found>>> = vec![None; groups.len()];
    std::thread::scope(|s| {
        let pool = Pool::start(s, cfg, &stop);
        for (index, g) in groups.iter().enumerate() {
            pool.tasks
                .send(Task {
                    batch: 0,
                    index,
                    group: g.clone(),
                })
                .unwrap();
        }
        for _ in 0..groups.len() {
            let (_, i, f) = pool.results.recv().unwrap();
            found[i] = Some(f);
        }
        drop(pool);
    });
    insert_found(state, &groups, found)
}

fn insert_found(state: &mut Book, groups: &[Vec<Board>], found: Vec<Option<Vec<Found>>>) -> usize {
    let mut n = 0;
    for (g, f) in groups.iter().zip(found) {
        for (b, (col, score, depth)) in g.iter().zip(f.expect("every group searched")) {
            state.insert(b, col, score, depth, false);
            n += 1;
        }
    }
    n
}

/// Grow the state book for one board size. `pending` holds the positions
/// that were being expanded when an earlier run stopped (empty to start
/// afresh), and on return those of this run. `checkpoint` is called after
/// each batch with the state and the pending positions (to save both), `log`
/// with progress lines.
pub fn grow(
    state: &mut Book,
    pending: &mut Vec<u64>,
    cfg: &GrowConfig,
    checkpoint: &mut dyn FnMut(&Book, &[u64]),
    log: &mut dyn FnMut(String),
) -> GrowStats {
    let mut stats = GrowStats::default();
    let start = Instant::now();
    let geo = cfg.geo;
    if state.entry(&Board::new(geo)).is_none() {
        let mut engine = Engine::new(geo, EvalWeights::tuned(geo), cfg.hash_mb);
        engine.set_eval(cfg.eval.clone());
        let b = Board::new(geo);
        engine.clear();
        let (col, score, depth) = search_one(&mut engine, &b, cfg);
        state.insert(&b, col, score, depth, false);
        stats.searched += 1;
    }
    // 1. Every position up to `full`.
    loop {
        let tree = Tree::build(state, cfg);
        let todo = tree.unexpanded_below(cfg.full);
        if todo.is_empty() {
            break;
        }
        let kids: usize = todo.iter().map(|b| book_children(b).len()).sum();
        log(format!(
            "{geo}: expanding {} positions below ply {} ({kids} children)",
            todo.len(),
            cfg.full,
        ));
        let t = Instant::now();
        let n = search_all(state, &todo, cfg);
        stats.searched += n;
        stats.expanded += todo.len();
        checkpoint(state, &[]);
        log(format!(
            "  searched {n} in {:.0}s",
            t.elapsed().as_secs_f64()
        ));
    }
    // 2. Best-first expansion, two batches in flight: batch k + 2 is picked
    //    when batch k has finished, from the tree as it then stands, leaving
    //    out batch k + 1's positions.
    if stats.searched >= cfg.budget
        || cfg
            .seconds
            .is_some_and(|s| start.elapsed().as_secs_f64() >= s)
    {
        return stats;
    }
    let stop = AtomicBool::new(false);
    std::thread::scope(|s| {
        let pool = Pool::start(s, cfg, &stop);
        let mut flight: VecDeque<Batch> = VecDeque::new();
        let mut queued: HashSet<u64> = HashSet::new();
        let mut next_id = 0usize;
        let mut send = |state: &Book,
                        tree: &Tree,
                        picks: Vec<(f64, u64)>,
                        flight: &mut VecDeque<Batch>,
                        queued: &mut HashSet<u64>| {
            let parents: Vec<Board> = picks.iter().map(|(_, k)| tree.nodes[k].board).collect();
            let groups = new_groups(state, &parents, queued);
            let id = next_id;
            next_id += 1;
            for (index, g) in groups.iter().enumerate() {
                pool.tasks
                    .send(Task {
                        batch: id,
                        index,
                        group: g.clone(),
                    })
                    .unwrap();
            }
            flight.push_back(Batch {
                id,
                picks,
                found: vec![None; groups.len()],
                left: groups.len(),
                groups,
            });
        };
        // Start: the pending positions (or the cheapest), then the next ones.
        let tree = Tree::build(state, cfg);
        let first: Vec<(f64, u64)> = if pending.is_empty() {
            tree.cheapest(cfg.batch, cfg, &HashSet::new())
        } else {
            pending
                .iter()
                .filter_map(|k| tree.nodes.get(k).map(|n| (n.reach, *k)))
                .filter(|(_, k)| tree.expandable(&tree.nodes[k], cfg))
                .collect()
        };
        if first.is_empty() {
            log(format!("{geo}: nothing left to expand"));
            pending.clear();
            return;
        }
        let skip: HashSet<u64> = first.iter().map(|p| p.1).collect();
        let second = tree.cheapest(cfg.batch, cfg, &skip);
        send(state, &tree, first, &mut flight, &mut queued);
        if !second.is_empty() {
            send(state, &tree, second, &mut flight, &mut queued);
        }
        while let Some(front) = flight.front() {
            let front_id = front.id;
            // Wait for the oldest batch.
            while flight.front().is_some_and(|b| b.left > 0) {
                let (batch, index, found) = pool.results.recv().unwrap();
                let b = flight
                    .iter_mut()
                    .find(|b| b.id == batch)
                    .expect("result for a batch in flight");
                b.found[index] = Some(found);
                b.left -= 1;
            }
            let done = flight.pop_front().unwrap();
            debug_assert_eq!(done.id, front_id);
            let t_batch = start.elapsed().as_secs_f64();
            let n = insert_found(state, &done.groups, done.found);
            for g in &done.groups {
                for b in g {
                    queued.remove(&canonical_key(b).0);
                }
            }
            stats.searched += n;
            stats.expanded += done.picks.len();
            stats.batches += 1;
            *pending = flight
                .iter()
                .flat_map(|b| b.picks.iter().map(|p| p.1))
                .collect();
            checkpoint(state, pending);
            log(format!(
                "{geo} batch {}: cost {:.2}-{:.2}, {} expanded, {n} searched; {} this run, {} in state, {:.0}s",
                stats.batches,
                done.picks[0].0,
                done.picks[done.picks.len() - 1].0,
                done.picks.len(),
                stats.searched,
                state.section(geo).map_or(0, |s| s.entries.len()),
                t_batch
            ));
            if stats.searched >= cfg.budget {
                break;
            }
            if cfg
                .seconds
                .is_some_and(|s| start.elapsed().as_secs_f64() >= s)
            {
                log(format!("{geo}: time limit reached"));
                break;
            }
            let tree = Tree::build(state, cfg);
            let skip: HashSet<u64> = pending.iter().copied().collect();
            let picks = tree.cheapest(cfg.batch, cfg, &skip);
            if !picks.is_empty() {
                send(state, &tree, picks, &mut flight, &mut queued);
            } else if flight.is_empty() {
                log(format!("{geo}: nothing left to expand"));
            }
        }
        stop.store(true, Ordering::Relaxed);
        drop(pool);
    });
    stats
}

/// The playing book section for `cfg.geo` from a state book: every position
/// of the tree, with its negamax value and best move.
pub fn backed_up_book(state: &Book, cfg: &GrowConfig) -> Book {
    let tree = Tree::build(state, cfg);
    let mut out = Book::new();
    for keys in tree.by_ply.values() {
        for k in keys {
            let n = &tree.nodes[k];
            let score = BookScore::from_search(n.value, n.board.plies(), false);
            let score = if n.children.is_none() {
                n.leaf.score
            } else {
                score
            };
            out.insert(&n.board, n.best, score, n.depth, true);
        }
    }
    out
}

/// Summary lines for reports: positions, expanded positions and the deepest
/// book line, per ply.
pub fn describe(state: &Book, cfg: &GrowConfig) -> Vec<String> {
    let tree = Tree::build(state, cfg);
    let mut lines = vec![];
    let expanded = tree.nodes.values().filter(|n| n.children.is_some()).count();
    let deepest = tree.by_ply.keys().next_back().copied().unwrap_or(0);
    lines.push(format!(
        "{}: {} positions, {} expanded, deepest ply {}",
        cfg.geo,
        tree.nodes.len(),
        expanded,
        deepest
    ));
    let root = &tree.nodes[&canonical_key(&Board::new(cfg.geo)).0];
    lines.push(format!(
        "empty board: value {:+}, best move {}, book line {} plies deep",
        root.value,
        root.best + 1,
        root.height
    ));
    lines
}
