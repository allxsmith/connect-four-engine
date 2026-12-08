//! Engine-vs-engine games and matches, used for testing and (later) tuning.

use crate::board::Geometry;
use crate::clock::Clock;
use crate::opening::{choose_action, Action, Game, OpeningRule, Outcome, Seat};
use crate::search::{Engine, Limits};
use std::time::{Duration, Instant};

/// How long each move may take: fixed limits, or a game clock per player.
#[derive(Clone, Copy, Debug)]
pub enum Timing {
    Fixed(Limits),
    Clock(Clock),
}

impl From<Limits> for Timing {
    fn from(l: Limits) -> Timing {
        Timing::Fixed(l)
    }
}

impl From<Clock> for Timing {
    fn from(c: Clock) -> Timing {
        Timing::Clock(c)
    }
}

impl Timing {
    /// True when moves are limited by time (a clock, or a time limit with no
    /// node or depth limit). Only then do engines ponder in a game: with node
    /// or depth limits, games stay exactly reproducible.
    pub fn is_timed(&self) -> bool {
        match self {
            Timing::Clock(_) => true,
            Timing::Fixed(l) => {
                (l.time.is_some() || l.soft.is_some()) && l.nodes.is_none() && l.depth.is_none()
            }
        }
    }
}

/// Small, dependency-free xorshift generator for reproducible random openings.
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }
}

#[derive(Clone, Debug)]
pub struct GameRecord {
    pub outcome: Outcome,
    pub actions: Vec<Action>,
    pub plies: u32,
    /// The seat whose clock ran out (it lost the game), if any.
    pub flagged: Option<Seat>,
    /// Thinking time each seat used.
    pub time_used: [Duration; 2],
}

/// A random but sane opening: `n` random drops that do not win or hand over a win.
pub fn random_opening(geo: Geometry, n: u32, rng: &mut Rng) -> Vec<usize> {
    'retry: loop {
        let mut b = crate::board::Board::new(geo);
        let mut moves = vec![];
        for _ in 0..n {
            let legal: Vec<usize> = b
                .legal_moves()
                .into_iter()
                .filter(|&c| {
                    if b.is_winning_move(c) {
                        return false;
                    }
                    let mut nb = b;
                    nb.play(c);
                    !nb.legal_moves().iter().any(|&r| nb.is_winning_move(r))
                })
                .collect();
            if legal.is_empty() {
                continue 'retry;
            }
            let c = legal[rng.below(legal.len())];
            b.play(c);
            moves.push(c);
        }
        return moves;
    }
}

/// Play one game. `engines[0]` sits in the first seat (starts as Red).
/// `forced_opening` drops are played first, in place of the opener's own choice.
/// With a clock, each seat has its own; a seat that runs out of time loses.
/// In timed games an engine with pondering on ([`Engine::set_ponder`])
/// thinks on its opponent's time, on a second thread.
pub fn play_game(
    engines: [&mut Engine; 2],
    geo: Geometry,
    rule: OpeningRule,
    timing: impl Into<Timing>,
    forced_opening: &[usize],
) -> GameRecord {
    let timing = timing.into();
    let [a, b] = engines;
    let mut game = Game::new(geo, rule);
    for &c in forced_opening {
        if game.decision_pending() || game.outcome().is_some() {
            break;
        }
        game.apply(Action::Drop(c)).expect("legal opening move");
    }
    let mut clocks = match timing {
        Timing::Clock(c) => Some([c, c]),
        Timing::Fixed(_) => None,
    };
    let mut flagged = None;
    let mut time_used = [Duration::ZERO; 2];
    while game.outcome().is_none() {
        let seat = game.seat_to_act();
        let engine: &mut Engine = match seat {
            Seat::First => &mut *a,
            Seat::Second => &mut *b,
        };
        let limits = match (timing, &clocks) {
            (Timing::Fixed(l), _) => l,
            (_, Some(c)) => c[seat.index()].limits(&game.board, Duration::ZERO),
            _ => unreachable!(),
        };
        let t = Instant::now();
        let choice = choose_action(engine, &game, limits);
        let used = t.elapsed();
        time_used[seat.index()] += used;
        if let Some(c) = clocks.as_mut() {
            if !c[seat.index()].charge(used) {
                flagged = Some(seat);
                break;
            }
        }
        game.apply(choice.action)
            .expect("engine chose a legal action");
        if timing.is_timed() && game.outcome().is_none() {
            engine.ponder_start(&game.board);
        }
    }
    a.ponder_stop();
    b.ponder_stop();
    GameRecord {
        outcome: match flagged {
            Some(seat) => Outcome::Win(seat.other()),
            None => game.outcome().unwrap(),
        },
        plies: game.board.plies(),
        actions: game.log,
        flagged,
        time_used,
    }
}

#[derive(Clone, Debug, Default)]
pub struct MatchResult {
    pub a_wins: u32,
    pub b_wins: u32,
    pub draws: u32,
    pub first_seat_wins: u32,
    pub second_seat_wins: u32,
    pub total_plies: u64,
    /// Games lost on time by A and by B.
    pub a_flagged: u32,
    pub b_flagged: u32,
    /// Game pairs by A's score in the pair, in half points: `pairs[k]` pairs
    /// where A scored `k / 2` of 2 (the "pentanomial" counts used by
    /// [`Sprt`]). Only pairs played in full are counted.
    pub pairs: [u32; 5],
}

impl MatchResult {
    pub fn games(&self) -> u32 {
        self.a_wins + self.b_wins + self.draws
    }
    /// A's score as a fraction (win 1, draw 0.5).
    pub fn a_score(&self) -> f64 {
        (self.a_wins as f64 + 0.5 * self.draws as f64) / self.games().max(1) as f64
    }

    /// Add one game: `a_first` when A sat in the first seat.
    pub fn add_game(&mut self, rec: &GameRecord, a_first: bool) {
        match rec.outcome {
            Outcome::Draw => self.draws += 1,
            Outcome::Win(seat) => {
                if seat == Seat::First {
                    self.first_seat_wins += 1;
                } else {
                    self.second_seat_wins += 1;
                }
                if (seat == Seat::First) == a_first {
                    self.a_wins += 1;
                } else {
                    self.b_wins += 1;
                }
            }
        }
        self.total_plies += rec.plies as u64;
        if let Some(seat) = rec.flagged {
            if (seat == Seat::First) == a_first {
                self.a_flagged += 1;
            } else {
                self.b_flagged += 1;
            }
        }
    }

    /// Add a seat-swapped pair: the game with A first, then with A second.
    pub fn add_pair(&mut self, games: &[GameRecord; 2]) {
        let mut half_points = 0;
        for (rec, a_first) in games.iter().zip([true, false]) {
            self.add_game(rec, a_first);
            half_points += match rec.outcome {
                Outcome::Draw => 1,
                Outcome::Win(seat) if (seat == Seat::First) == a_first => 2,
                Outcome::Win(_) => 0,
            };
        }
        self.pairs[half_points] += 1;
    }

    /// Add up two results.
    pub fn merge(&mut self, o: &MatchResult) {
        self.a_wins += o.a_wins;
        self.b_wins += o.b_wins;
        self.draws += o.draws;
        self.first_seat_wins += o.first_seat_wins;
        self.second_seat_wins += o.second_seat_wins;
        self.total_plies += o.total_plies;
        self.a_flagged += o.a_flagged;
        self.b_flagged += o.b_flagged;
        for k in 0..5 {
            self.pairs[k] += o.pairs[k];
        }
    }

    /// A's Elo difference from its score, and the half-width of a 95%
    /// confidence interval (from the spread of the per-game scores).
    pub fn elo(&self) -> (f64, f64) {
        let n = self.games() as f64;
        if n == 0.0 {
            return (0.0, 0.0);
        }
        let p = self.a_score();
        let var = (self.a_wins as f64 * (1.0 - p).powi(2)
            + self.draws as f64 * (0.5 - p).powi(2)
            + self.b_wins as f64 * p.powi(2))
            / n;
        let se = (var / n).sqrt();
        let lo = elo_of_score(p - 1.96 * se);
        let hi = elo_of_score(p + 1.96 * se);
        (elo_of_score(p), (hi - lo) / 2.0)
    }
}

/// Elo difference that gives an expected score `p` (logistic model).
pub fn elo_of_score(p: f64) -> f64 {
    let p = p.clamp(1e-3, 1.0 - 1e-3);
    -400.0 * (1.0 / p - 1.0).log10()
}

/// Expected score of a side `elo` points stronger (logistic model).
pub fn score_of_elo(elo: f64) -> f64 {
    1.0 / (1.0 + 10f64.powf(-elo / 400.0))
}

/// Sequential probability ratio test: play until the result says, with the
/// chosen error rates, that A is `elo0` points stronger than B (H0, usually
/// 0: "no better") or `elo1` points stronger (H1: "better"), instead of
/// playing a fixed number of games.
///
/// The log-likelihood ratio is the usual normal approximation of the
/// generalised SPRT on game pairs (as in Fishtest), so the seat-swapped
/// pairs' correlation is accounted for:
/// `LLR = N (s1 - s0) (2 m - s0 - s1) / (2 v)`, with `N` pairs, `m` and `v`
/// the mean and variance of A's score per pair, and `s0`, `s1` the expected
/// scores of `elo0` and `elo1`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sprt {
    pub elo0: f64,
    pub elo1: f64,
    /// Chance of accepting H1 when H0 is true (a false "better").
    pub alpha: f64,
    /// Chance of accepting H0 when H1 is true (a missed improvement).
    pub beta: f64,
}

/// What the test concluded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SprtVerdict {
    /// A is not `elo1` stronger (H0 accepted).
    H0,
    /// A is at least `elo0` stronger, and likely `elo1` (H1 accepted).
    H1,
    /// No decision yet.
    Continue,
}

impl Sprt {
    pub fn new(elo0: f64, elo1: f64) -> Sprt {
        Sprt {
            elo0,
            elo1,
            alpha: 0.05,
            beta: 0.05,
        }
    }

    /// Parse "elo0,elo1", for example "0,10".
    pub fn parse(s: &str) -> Result<Sprt, String> {
        let (a, b) = s
            .split_once(',')
            .ok_or_else(|| format!("--sprt takes elo0,elo1 (for example 0,10), got {s}"))?;
        let num = |x: &str| {
            x.trim()
                .parse::<f64>()
                .map_err(|_| format!("bad Elo in --sprt {s}"))
        };
        let (elo0, elo1) = (num(a)?, num(b)?);
        if elo1 <= elo0 {
            return Err(format!("--sprt needs elo0 < elo1, got {s}"));
        }
        Ok(Sprt::new(elo0, elo1))
    }

    /// The lower and upper LLR bounds: stop with H0 below the first, H1 above
    /// the second.
    pub fn bounds(&self) -> (f64, f64) {
        (
            (self.beta / (1.0 - self.alpha)).ln(),
            ((1.0 - self.beta) / self.alpha).ln(),
        )
    }

    /// Log-likelihood ratio of H1 against H0 for the pairs played so far.
    pub fn llr(&self, r: &MatchResult) -> f64 {
        let n: u32 = r.pairs.iter().sum();
        if n < 2 {
            return 0.0;
        }
        let nf = n as f64;
        let score = |k: usize| k as f64 / 4.0;
        let mean = (0..5).map(|k| r.pairs[k] as f64 * score(k)).sum::<f64>() / nf;
        let var = (0..5)
            .map(|k| r.pairs[k] as f64 * (score(k) - mean).powi(2))
            .sum::<f64>()
            / nf;
        if var <= 0.0 {
            return 0.0;
        }
        let (s0, s1) = (score_of_elo(self.elo0), score_of_elo(self.elo1));
        nf * (s1 - s0) * (2.0 * mean - s0 - s1) / (2.0 * var)
    }

    pub fn verdict(&self, r: &MatchResult) -> SprtVerdict {
        let llr = self.llr(r);
        let (lo, hi) = self.bounds();
        if llr >= hi {
            SprtVerdict::H1
        } else if llr <= lo {
            SprtVerdict::H0
        } else {
            SprtVerdict::Continue
        }
    }
}

/// Play one seat-swapped pair from `opening`: A first, then B first.
fn play_pair(
    a: &mut Engine,
    b: &mut Engine,
    geo: Geometry,
    rule: OpeningRule,
    timing: Timing,
    opening: &[usize],
) -> [GameRecord; 2] {
    a.clear();
    b.clear();
    let first = play_game([&mut *a, &mut *b], geo, rule, timing, opening);
    a.clear();
    b.clear();
    let second = play_game([&mut *b, &mut *a], geo, rule, timing, opening);
    [first, second]
}

/// The random openings of a match: one per pair, all from one seed, so the
/// games do not depend on how many threads play them.
pub fn match_openings(geo: Geometry, pairs: u32, random_plies: u32, seed: u64) -> Vec<Vec<usize>> {
    let mut rng = Rng::new(seed);
    (0..pairs)
        .map(|_| random_opening(geo, random_plies, &mut rng))
        .collect()
}

/// Play `pairs` pairs of games between A and B. Each pair uses the same random
/// opening with the seats exchanged, so neither side gets the luckier start.
#[allow(clippy::too_many_arguments)]
pub fn play_match(
    a: &mut Engine,
    b: &mut Engine,
    geo: Geometry,
    rule: OpeningRule,
    timing: impl Into<Timing>,
    pairs: u32,
    random_plies: u32,
    seed: u64,
    mut on_game: impl FnMut(u32, &GameRecord, bool),
) -> MatchResult {
    let timing = timing.into();
    let mut res = MatchResult::default();
    let mut game_no = 0;
    for opening in match_openings(geo, pairs, random_plies, seed) {
        let games = play_pair(a, b, geo, rule, timing, &opening);
        res.add_pair(&games);
        for (rec, a_first) in games.iter().zip([true, false]) {
            game_no += 1;
            on_game(game_no, rec, a_first);
        }
    }
    res
}

/// Settings for [`play_match_parallel`].
#[derive(Clone, Debug)]
pub struct MatchConfig {
    pub geo: Geometry,
    pub rule: OpeningRule,
    pub timing: Timing,
    /// Pairs to play, or the most to play with an SPRT.
    pub pairs: u32,
    pub random_plies: u32,
    /// Fixed openings to cycle through instead of random ones (pair `i`
    /// plays `openings[i % len]`). Empty means random openings.
    pub openings: Vec<Vec<usize>>,
    pub seed: u64,
    pub threads: usize,
    /// Stop as soon as this test decides.
    pub sprt: Option<Sprt>,
}

/// A finished match: the result and, with an SPRT, its verdict.
#[derive(Clone, Debug)]
pub struct MatchOutcome {
    pub result: MatchResult,
    pub verdict: Option<SprtVerdict>,
}

/// Play a match on `cfg.threads` threads. Every thread takes the next pair
/// from a shared queue (no thread sits idle while others finish a fixed
/// share), and the results are counted in pair order: `on_game` sees the
/// games in the same order as a one-thread match, and the SPRT is checked
/// after each pair in that order. So with node or depth limits the result
/// and the stopping point are exactly the same on any number of threads;
/// with time limits only the timing noise differs.
///
/// `engines` makes each thread's pair of engines (A, B).
pub fn play_match_parallel<E>(
    cfg: &MatchConfig,
    engines: impl Fn() -> Result<(Engine, Engine), E> + Sync,
    mut on_game: impl FnMut(u32, &GameRecord, bool),
) -> Result<MatchOutcome, E>
where
    E: Send,
{
    use std::collections::BTreeMap;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::sync::mpsc;

    let openings = if cfg.openings.is_empty() {
        match_openings(cfg.geo, cfg.pairs, cfg.random_plies, cfg.seed)
    } else {
        (0..cfg.pairs as usize)
            .map(|i| cfg.openings[i % cfg.openings.len()].clone())
            .collect()
    };
    let next = AtomicU32::new(0);
    let stop = AtomicBool::new(false);
    let threads = cfg.threads.clamp(1, cfg.pairs.max(1) as usize);
    let mut res = MatchResult::default();
    let mut verdict = cfg.sprt.map(|_| SprtVerdict::Continue);
    let mut error = None;
    std::thread::scope(|s| {
        let (tx, rx) = mpsc::channel::<Result<(u32, [GameRecord; 2]), E>>();
        for _ in 0..threads {
            let tx = tx.clone();
            let (openings, next, stop, engines) = (&openings, &next, &stop, &engines);
            s.spawn(move || {
                let (mut a, mut b) = match engines() {
                    Ok(e) => e,
                    Err(e) => {
                        stop.store(true, Ordering::Relaxed);
                        let _ = tx.send(Err(e));
                        return;
                    }
                };
                while !stop.load(Ordering::Relaxed) {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= openings.len() as u32 {
                        break;
                    }
                    let games = play_pair(
                        &mut a,
                        &mut b,
                        cfg.geo,
                        cfg.rule,
                        cfg.timing,
                        &openings[i as usize],
                    );
                    if tx.send(Ok((i, games))).is_err() {
                        break;
                    }
                }
            });
        }
        drop(tx);
        // Count finished pairs in order; later pairs wait here until the
        // ones before them are in.
        let mut waiting: BTreeMap<u32, [GameRecord; 2]> = BTreeMap::new();
        let mut counted = 0u32;
        for msg in rx {
            let (i, games) = match msg {
                Ok(x) => x,
                Err(e) => {
                    error.get_or_insert(e);
                    continue;
                }
            };
            if stop.load(Ordering::Relaxed) && verdict != Some(SprtVerdict::Continue) {
                continue; // decided already: pairs still in flight are not counted
            }
            waiting.insert(i, games);
            while let Some(games) = waiting.remove(&counted) {
                res.add_pair(&games);
                for (k, (rec, a_first)) in games.iter().zip([true, false]).enumerate() {
                    on_game(2 * counted + k as u32 + 1, rec, a_first);
                }
                counted += 1;
                if let Some(t) = cfg.sprt {
                    let v = t.verdict(&res);
                    if v != SprtVerdict::Continue {
                        verdict = Some(v);
                        stop.store(true, Ordering::Relaxed);
                        waiting.clear();
                        break;
                    }
                }
            }
        }
    });
    match error {
        Some(e) => Err(e),
        None => Ok(MatchOutcome {
            result: res,
            verdict,
        }),
    }
}
