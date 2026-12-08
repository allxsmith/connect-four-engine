//! The swap table: measured results of the positions where the second
//! player decides whether to switch colours, under pie and swap.
//!
//! The opening book scores those positions with the evaluation, and before
//! this table the engine switched exactly when that score was below zero and,
//! as the first player, chose the opening the book scored closest to zero.
//! But an evaluation of zero is not the same as an even game: the side to
//! move, the shape of the opening and the evaluation's own blind spots all
//! push the real result one way or the other. So this table holds what
//! happened when the engine played those positions out, many times each,
//! against itself with and without the book:
//!
//! * `pos` lines: Red's and the engine's results from one decision position.
//! * `calib` lines: per size and rule, a logistic fit from the book's score
//!   to Red's expected result, for positions with few or no games, and the
//!   weight (in games) the fit gets when it is combined with measured games.
//! * `opening` lines: the first player's opening per size and rule, the
//!   measured position closest to an even game.
//!
//! The second player switches when Red's expected result is above one half.
//! A proven book result always wins over the table.
//!
//! The table is built with `c4 swap measure` and `c4 swap build`; see the
//! Swap table page of the docs site.

use crate::board::{Board, Color, Geometry};
use crate::book::{canonical_key, Book, BookScore};
use crate::opening::OpeningRule;
use crate::search::{Engine, Limits};
use crate::selfplay::Rng;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};

/// Results from one decision position, in half points (a win is 2, a draw
/// 1, a loss 0): Red's, and the engine's own. The engine (with its book)
/// plays half the games as Red and half as Yellow against an opponent
/// without the book, so Red's score is the colour's edge with the seats
/// balanced, and the engine's own score says how well it plays the position.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Measured {
    pub games: u32,
    pub red_half_points: u32,
    pub our_half_points: u32,
}

impl Measured {
    pub fn red_score(&self) -> f64 {
        if self.games == 0 {
            0.5
        } else {
            self.red_half_points as f64 / (2.0 * self.games as f64)
        }
    }
    pub fn our_score(&self) -> f64 {
        if self.games == 0 {
            0.5
        } else {
            self.our_half_points as f64 / (2.0 * self.games as f64)
        }
    }
    pub fn add(&mut self, red_half_points: u32, our_half_points: u32) {
        self.games += 1;
        self.red_half_points += red_half_points;
        self.our_half_points += our_half_points;
    }
}

/// Logistic fit from a book or search score (Red's view) to Red's expected
/// result: `1 / (1 + exp(-(a + b * score)))`. `weight` is how many games the
/// fit is worth when combined with a position's own measured games.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Calibration {
    pub a: f64,
    pub b: f64,
    pub weight: f64,
}

impl Calibration {
    pub fn red_score(&self, red_eval: i32) -> f64 {
        let x = self.a + self.b * red_eval.clamp(-2000, 2000) as f64;
        1.0 / (1.0 + (-x).exp())
    }
    /// The score at which the fit says the game is even.
    pub fn even_at(&self) -> f64 {
        if self.b.abs() < 1e-12 {
            0.0
        } else {
            -self.a / self.b
        }
    }
}

type SizeKey = (u8, u8);

fn size_key(geo: Geometry) -> SizeKey {
    (geo.rows as u8, geo.cols as u8)
}

#[derive(Clone, Debug, Default)]
pub struct SwapTable {
    positions: HashMap<(SizeKey, u64), (Vec<usize>, Measured)>,
    calibrations: HashMap<(SizeKey, OpeningRule), Calibration>,
    openings: HashMap<(SizeKey, OpeningRule), Vec<usize>>,
    /// The fingerprint of the book the results were measured with, per size
    /// and rule. With another book the table stands aside for that size and
    /// rule, because the engine then plays those positions differently.
    books: HashMap<(SizeKey, OpeningRule), u64>,
}

static BUILTIN: OnceLock<Arc<SwapTable>> = OnceLock::new();

/// Parse a comma-separated list of 1-based columns ("2,2,5" or "10").
pub fn parse_list(s: &str) -> Result<Vec<usize>, String> {
    s.split(',')
        .filter(|t| !t.is_empty())
        .map(|t| match t.trim().parse::<usize>() {
            Ok(n) if n > 0 => Ok(n - 1),
            _ => Err(format!("bad column '{t}'")),
        })
        .collect()
}

/// Write columns as a comma-separated 1-based list.
pub fn show_list(m: &[usize]) -> String {
    m.iter()
        .map(|c| (c + 1).to_string())
        .collect::<Vec<_>>()
        .join(",")
}
static BUILTIN_TEXT: &str = include_str!("../book/swap.txt");

/// The rule whose decision happens after `plies` opening discs.
pub fn rule_at(plies: u32) -> Option<OpeningRule> {
    match plies {
        1 => Some(OpeningRule::Pie),
        3 => Some(OpeningRule::Swap),
        _ => None,
    }
}

/// A fingerprint of what a book says at the decision positions of one size
/// and rule (FNV-1a over each position's key, score and whether it is in the
/// book), so a table can tell whether the book changed since it was measured.
pub fn book_fingerprint(book: &Book, geo: Geometry, rule: OpeningRule) -> u64 {
    let mut entries: Vec<(u64, i64)> = decision_positions(geo, rule)
        .iter()
        .map(|(_, b)| {
            let v = match book.probe(b) {
                Some(m) => {
                    crate::book::engine_score(m.score, b.plies()) as i64 * 2
                        + m.score.is_proven() as i64
                }
                None => i64::MIN,
            };
            (canonical_key(b).0, v)
        })
        .collect();
    entries.sort_unstable();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for (k, v) in entries {
        for byte in k.to_le_bytes().into_iter().chain(v.to_le_bytes()) {
            h ^= byte as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    h
}

/// Red's score from a book score at a decision position (Yellow to move).
pub fn red_eval_of_book(yellow: BookScore, plies: u32) -> i32 {
    -crate::book::engine_score(yellow, plies)
}

impl SwapTable {
    pub fn new() -> SwapTable {
        SwapTable::default()
    }

    /// The table compiled into the binary (`book/swap.txt`).
    pub fn builtin() -> Arc<SwapTable> {
        BUILTIN
            .get_or_init(|| {
                Arc::new(SwapTable::parse(BUILTIN_TEXT).expect("built-in swap table is valid"))
            })
            .clone()
    }

    pub fn load(path: &str) -> Result<SwapTable, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))?;
        SwapTable::parse(&text).map_err(|e| format!("{path}: {e}"))
    }

    pub fn parse(text: &str) -> Result<SwapTable, String> {
        let mut t = SwapTable::new();
        for (n, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let f: Vec<&str> = line.split_whitespace().collect();
            let err = |m: &str| format!("line {}: {m}: {line}", n + 1);
            let num = |s: &str| -> Result<f64, String> { s.parse().map_err(|_| err("bad number")) };
            match f.as_slice() {
                ["pos", size, moves, games, hp, ours] => {
                    let geo = Geometry::parse(size).map_err(|e| err(&e))?;
                    let moves = parse_list(moves).map_err(|e| err(&e))?;
                    let m = Measured {
                        games: games.parse().map_err(|_| err("bad games"))?,
                        red_half_points: hp.parse().map_err(|_| err("bad half points"))?,
                        our_half_points: ours.parse().map_err(|_| err("bad half points"))?,
                    };
                    t.add_position(geo, &moves, m).map_err(|e| err(&e))?;
                }
                ["calib", size, rule, a, b, w] => {
                    let geo = Geometry::parse(size).map_err(|e| err(&e))?;
                    let rule = OpeningRule::parse(rule).map_err(|e| err(&e))?;
                    t.calibrations.insert(
                        (size_key(geo), rule),
                        Calibration {
                            a: num(a)?,
                            b: num(b)?,
                            weight: num(w)?,
                        },
                    );
                }
                ["book", size, rule, fp] => {
                    let geo = Geometry::parse(size).map_err(|e| err(&e))?;
                    let rule = OpeningRule::parse(rule).map_err(|e| err(&e))?;
                    let fp = u64::from_str_radix(fp, 16).map_err(|_| err("bad fingerprint"))?;
                    t.books.insert((size_key(geo), rule), fp);
                }
                ["opening", size, rule, moves] => {
                    let geo = Geometry::parse(size).map_err(|e| err(&e))?;
                    let rule = OpeningRule::parse(rule).map_err(|e| err(&e))?;
                    let moves = parse_list(moves).map_err(|e| err(&e))?;
                    if moves.len() as u32 != rule.opening_drops() {
                        return Err(err("wrong number of opening discs"));
                    }
                    Board::from_moves(geo, &moves).map_err(|e| err(&e))?;
                    t.openings.insert((size_key(geo), rule), moves);
                }
                _ => return Err(err("cannot read this line")),
            }
        }
        Ok(t)
    }

    /// Add measured games to a position (merging with what is there).
    pub fn add_position(
        &mut self,
        geo: Geometry,
        moves: &[usize],
        m: Measured,
    ) -> Result<(), String> {
        let b = Board::from_moves(geo, moves)?;
        if rule_at(b.plies()).is_none() {
            return Err("not a pie (1 disc) or swap (3 disc) position".into());
        }
        let (key, _) = canonical_key(&b);
        let e = self
            .positions
            .entry((size_key(geo), key))
            .or_insert_with(|| (moves.to_vec(), Measured::default()));
        e.1.games += m.games;
        e.1.red_half_points += m.red_half_points;
        e.1.our_half_points += m.our_half_points;
        Ok(())
    }

    pub fn set_calibration(&mut self, geo: Geometry, rule: OpeningRule, c: Calibration) {
        self.calibrations.insert((size_key(geo), rule), c);
    }

    pub fn set_opening(&mut self, geo: Geometry, rule: OpeningRule, moves: Vec<usize>) {
        self.openings.insert((size_key(geo), rule), moves);
    }

    pub fn measured(&self, b: &Board) -> Option<Measured> {
        let (key, _) = canonical_key(b);
        self.positions
            .get(&(size_key(b.geometry()), key))
            .map(|(_, m)| *m)
    }

    pub fn calibration(&self, geo: Geometry, rule: OpeningRule) -> Option<Calibration> {
        self.calibrations.get(&(size_key(geo), rule)).copied()
    }

    pub fn opening(&self, geo: Geometry, rule: OpeningRule) -> Option<&[usize]> {
        self.openings
            .get(&(size_key(geo), rule))
            .map(|v| v.as_slice())
    }

    /// Every measured position of one size and rule, with its moves.
    pub fn positions_of(&self, geo: Geometry, rule: OpeningRule) -> Vec<(Vec<usize>, Measured)> {
        let mut v: Vec<(Vec<usize>, Measured)> = self
            .positions
            .iter()
            .filter(|((s, _), (moves, _))| {
                *s == size_key(geo) && moves.len() as u32 == rule.opening_drops()
            })
            .map(|(_, (moves, m))| (moves.clone(), *m))
            .collect();
        v.sort_by(|a, b| a.0.cmp(&b.0));
        v
    }

    /// Red's expected result at a decision position: the calibrated score
    /// (when `red_eval` is given and the size has a fit) combined with the
    /// position's own measured games. `None` when the table knows nothing.
    pub fn red_score(&self, b: &Board, red_eval: Option<i32>) -> Option<f64> {
        let rule = rule_at(b.plies())?;
        let measured = self.measured(b);
        let prior = match (red_eval, self.calibration(b.geometry(), rule)) {
            (Some(s), Some(c)) => Some((c.red_score(s), c.weight)),
            _ => None,
        };
        match (measured, prior) {
            (None, None) => None,
            (Some(m), None) => Some(m.red_score()),
            (None, Some((p, _))) => Some(p),
            (Some(m), Some((p, w))) => {
                Some((p * w + m.red_half_points as f64 / 2.0) / (w + m.games as f64))
            }
        }
    }

    /// Record the book the results for this size and rule were measured with.
    pub fn set_book(&mut self, geo: Geometry, rule: OpeningRule, book: &Book) {
        self.books
            .insert((size_key(geo), rule), book_fingerprint(book, geo, rule));
    }

    /// Whether the table speaks for this size and rule with this book: yes
    /// when it records no book there, or the same book.
    pub fn applies(&self, book: Option<&Book>, geo: Geometry, rule: OpeningRule) -> bool {
        match self.books.get(&(size_key(geo), rule)) {
            None => true,
            Some(fp) => book.is_some_and(|b| book_fingerprint(b, geo, rule) == *fp),
        }
    }

    pub fn to_text(&self) -> String {
        let mut out = String::from(
            "# Swap table: built by `c4 swap build`, read by the engine at the pie and\n\
             # swap decisions. Sizes are rows x columns, moves are 1-based columns.\n\
             # book SIZE RULE FINGERPRINT     the book the results were measured with\n\
             # opening SIZE RULE MOVES        the first player's opening\n\
             # calib SIZE RULE A B WEIGHT      Red's result = 1/(1+exp(-(A + B*score)))\n\
             # pos SIZE MOVES GAMES RED_HP OUR_HP  results from the position: half points\n\
             #   for Red and for the engine, which played half the games as each colour\n",
        );
        let mut sizes: Vec<SizeKey> = self
            .positions
            .keys()
            .map(|(s, _)| *s)
            .chain(self.openings.keys().map(|(s, _)| *s))
            .chain(self.calibrations.keys().map(|(s, _)| *s))
            .chain(self.books.keys().map(|(s, _)| *s))
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        sizes.sort();
        let show = show_list;
        for s in sizes {
            let geo = Geometry::new(s.0 as usize, s.1 as usize).expect("valid size");
            for rule in [OpeningRule::Pie, OpeningRule::Swap] {
                if let Some(fp) = self.books.get(&(s, rule)) {
                    out.push_str(&format!("book {geo} {rule} {fp:016x}\n"));
                }
                if let Some(o) = self.openings.get(&(s, rule)) {
                    out.push_str(&format!("opening {geo} {rule} {}\n", show(o)));
                }
                if let Some(c) = self.calibrations.get(&(s, rule)) {
                    out.push_str(&format!(
                        "calib {geo} {rule} {:.5} {:.7} {:.1}\n",
                        c.a, c.b, c.weight
                    ));
                }
                for (moves, m) in self.positions_of(geo, rule) {
                    out.push_str(&format!(
                        "pos {geo} {} {} {} {}\n",
                        show(&moves),
                        m.games,
                        m.red_half_points,
                        m.our_half_points
                    ));
                }
            }
        }
        out
    }
}

/// Every distinct position after the opening discs of `rule` (a position and
/// its mirror image count once), with one move order that reaches it.
pub fn decision_positions(geo: Geometry, rule: OpeningRule) -> Vec<(Vec<usize>, Board)> {
    let n = rule.opening_drops();
    let mut out = vec![];
    let mut seen = HashSet::new();
    let mut stack: Vec<(Vec<usize>, Board)> = vec![(vec![], Board::new(geo))];
    while let Some((seq, pos)) = stack.pop() {
        if seq.len() as u32 == n {
            if seen.insert(canonical_key(&pos).0) {
                out.push((seq, pos));
            }
            continue;
        }
        for c in pos.legal_moves() {
            if pos.is_winning_move(c) {
                continue;
            }
            let mut p = pos;
            p.play(c);
            let mut s = seq.clone();
            s.push(c);
            stack.push((s, p));
        }
    }
    // Lowest move order first, so the representative is stable.
    out.sort_by(|a, b| a.0.cmp(&b.0));
    let mut firsts: HashMap<u64, usize> = HashMap::new();
    let mut kept = vec![];
    for (seq, pos) in out {
        let k = canonical_key(&pos).0;
        if let std::collections::hash_map::Entry::Vacant(e) = firsts.entry(k) {
            e.insert(kept.len());
            kept.push((seq, pos));
        }
    }
    kept
}

/// Play a position out: the engine `us` (which uses its opening book) against
/// `opp`, with `us` as Red when `us_red`. Returns the half points (2 win, 1
/// draw, 0 loss) of Red and of `us`. Every search takes a random number of
/// nodes between half and one and a half times `nodes`, so repeated games
/// from one position differ.
pub fn play_out(
    us: &mut Engine,
    opp: &mut Engine,
    start: &Board,
    us_red: bool,
    nodes: u64,
    rng: &mut Rng,
) -> (u32, u32) {
    us.clear();
    opp.clear();
    let mut b = *start;
    while !b.is_over() {
        let ours = (b.side_to_move() == Color::Red) == us_red;
        let engine: &mut Engine = if ours { &mut *us } else { &mut *opp };
        let n = nodes / 2 + (rng.next_u64() % (nodes + 1));
        let col = match engine.book().and_then(|bk| bk.probe(&b)) {
            Some(m) => m.col,
            None => engine
                .search(&b, Limits::nodes(n.max(1)))
                .best_move
                .expect("game not over"),
        };
        b.play(col);
    }
    let red = match b.winner() {
        Some(Color::Red) => 2,
        Some(Color::Yellow) => 0,
        None => 1,
    };
    (red, if us_red { red } else { 2 - red })
}

/// Fit the calibration of one size and rule from measured positions and
/// their Red scores from the book: a logistic regression weighted by games,
/// then the weight of the fit in games from how far the measured results
/// spread around it beyond their own sampling noise.
pub fn fit_calibration(points: &[(i32, Measured)]) -> Option<Calibration> {
    let total: u32 = points.iter().map(|(_, m)| m.games).sum();
    if points.len() < 3 || total == 0 {
        return None;
    }
    // Newton's method on the binomial log-likelihood (half points as
    // successes out of two per game), with a small ridge on b for stability.
    let (mut a, mut b) = (0.0f64, 0.01f64);
    let scale = 100.0;
    for _ in 0..100 {
        let (mut ga, mut gb, mut haa, mut hab, mut hbb) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for (s, m) in points {
            let x = *s as f64 / scale;
            let p = 1.0 / (1.0 + (-(a + b * scale * x)).exp());
            let n = 2.0 * m.games as f64;
            let y = m.red_half_points as f64;
            ga += y - n * p;
            gb += (y - n * p) * x;
            let w = n * p * (1.0 - p);
            haa += w;
            hab += w * x;
            hbb += w * x * x;
        }
        hbb += 1e-6;
        let det = haa * hbb - hab * hab;
        if det.abs() < 1e-12 {
            break;
        }
        let da = (hbb * ga - hab * gb) / det;
        let db = (haa * gb - hab * ga) / det;
        a += da;
        b += db / scale;
        if da.abs() < 1e-9 && db.abs() < 1e-9 {
            break;
        }
    }
    // Spread of the true scores around the fit: observed squared error
    // minus the binomial noise of each position's own games.
    let (mut excess, mut wsum) = (0.0, 0.0);
    for (s, m) in points {
        if m.games == 0 {
            continue;
        }
        let p = 1.0 / (1.0 + (-(a + b * *s as f64)).exp());
        let obs = m.red_score();
        let n = m.games as f64;
        // A game's half points spread at most like a fair coin's.
        let noise = 0.25 / n;
        excess += n * ((obs - p).powi(2) - noise);
        wsum += n;
    }
    let tau2 = (excess / wsum).max(1e-4);
    // A game is worth about 1/0.2 in precision (draws make it less than a
    // coin), so the fit counts as 0.2 / tau2 games.
    let weight = (0.2 / tau2).clamp(1.0, 400.0);
    Some(Calibration { a, b, weight })
}

/// The work of `c4 swap measure`: a queue of (position, game number) items
/// played on `threads` threads. Even-numbered games have the engine with the
/// book as Red, odd ones as Yellow. The opponent is the same engine, with or
/// without the book (`opponent_has_book`). Each game's seed depends only on the
/// position and the game number, so the results do not depend on the thread
/// count. `on_game` gets the job index and the game's half points for Red
/// and for the engine.
#[allow(clippy::too_many_arguments)]
pub fn measure(
    geo: Geometry,
    jobs: &[(Vec<usize>, u32, u32)],
    book: Option<Arc<crate::book::Book>>,
    opponent_has_book: bool,
    nodes: u64,
    threads: usize,
    hash_mb: usize,
    mut on_game: impl FnMut(usize, u32, u32) + Send,
) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc;
    let items: Vec<(usize, u32)> = jobs
        .iter()
        .enumerate()
        .flat_map(|(i, (_, from, to))| (*from..*to).map(move |g| (i, g)))
        .collect();
    let next = AtomicUsize::new(0);
    let make = |with_book: bool| {
        let mut e = Engine::new(geo, crate::eval::EvalWeights::tuned(geo), hash_mb);
        e.set_eval(crate::search::EvalKind::Net);
        if with_book {
            e.set_book(book.clone());
        }
        e
    };
    std::thread::scope(|s| {
        let (tx, rx) = mpsc::channel::<(usize, u32, u32)>();
        for _ in 0..threads.max(1) {
            let tx = tx.clone();
            let (items, next, make) = (&items, &next, &make);
            s.spawn(move || {
                let mut us = make(true);
                let mut opp = make(opponent_has_book);
                loop {
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    if k >= items.len() {
                        break;
                    }
                    let (i, g) = items[k];
                    let moves = &jobs[i].0;
                    let b = Board::from_moves(geo, moves).expect("valid position");
                    let seed = moves
                        .iter()
                        .fold(0x5157_4150u64 ^ opponent_has_book as u64, |h, &c| {
                            h.wrapping_mul(31).wrapping_add(c as u64 + 1)
                        })
                        .wrapping_add((g as u64) << 32);
                    let mut rng = Rng::new(seed);
                    let (red, ours) = play_out(&mut us, &mut opp, &b, g % 2 == 0, nodes, &mut rng);
                    if tx.send((i, red, ours)).is_err() {
                        break;
                    }
                }
            });
        }
        drop(tx);
        for (i, red, ours) in rx {
            on_game(i, red, ours);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decision_positions_count_mirrors_once() {
        let geo = Geometry::classic();
        assert_eq!(decision_positions(geo, OpeningRule::Pie).len(), 4);
        let swap = decision_positions(geo, OpeningRule::Swap);
        // Every one is distinct up to mirroring.
        let keys: HashSet<u64> = swap.iter().map(|(_, b)| canonical_key(b).0).collect();
        assert_eq!(keys.len(), swap.len());
    }

    #[test]
    fn text_round_trip() {
        let geo = Geometry::parse("9x9").unwrap();
        let mut t = SwapTable::new();
        t.add_position(
            geo,
            &[1, 1, 4],
            Measured {
                games: 10,
                red_half_points: 13,
                our_half_points: 11,
            },
        )
        .unwrap();
        // The mirror image is the same position.
        t.add_position(
            geo,
            &[7, 7, 4],
            Measured {
                games: 2,
                red_half_points: 1,
                our_half_points: 2,
            },
        )
        .unwrap();
        t.set_opening(geo, OpeningRule::Swap, vec![1, 1, 4]);
        t.set_calibration(
            geo,
            OpeningRule::Swap,
            Calibration {
                a: 0.1,
                b: 0.01,
                weight: 20.0,
            },
        );
        let back = SwapTable::parse(&t.to_text()).unwrap();
        let b = Board::from_moves(geo, &[7, 7, 4]).unwrap();
        assert_eq!(
            back.measured(&b),
            Some(Measured {
                games: 12,
                red_half_points: 14,
                our_half_points: 13
            })
        );
        assert_eq!(back.opening(geo, OpeningRule::Swap), Some(&[1, 1, 4][..]));
        let p = back.red_score(&b, Some(0)).unwrap();
        let prior = 1.0 / (1.0 + (-0.1f64).exp());
        let want = (prior * 20.0 + 7.0) / 32.0;
        assert!((p - want).abs() < 1e-3, "{p} vs {want}");
    }

    #[test]
    fn calibration_recovers_a_logistic() {
        let mut pts = vec![];
        for s in (-200..=200).step_by(20) {
            let p = 1.0 / (1.0 + (-(0.3 + 0.01 * s as f64)).exp());
            let games = 1000;
            pts.push((
                s,
                Measured {
                    games,
                    red_half_points: (p * 2.0 * games as f64).round() as u32,
                    our_half_points: games,
                },
            ));
        }
        let c = fit_calibration(&pts).unwrap();
        assert!((c.a - 0.3).abs() < 0.02, "{c:?}");
        assert!((c.b - 0.01).abs() < 0.001, "{c:?}");
        assert!((c.even_at() + 30.0).abs() < 3.0);
    }

    #[test]
    fn builtin_table_parses() {
        let _ = SwapTable::builtin();
    }
}
