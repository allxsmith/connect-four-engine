//! Self-play tuning of the evaluation weights (Texel's method).
//!
//! 1. [`generate`]: the engine plays itself from random openings. Every quiet
//!    position (no immediate win for either side) is stored with its feature
//!    counts and the final result of the game.
//! 2. [`fit`]: because the evaluation is a weighted sum of features, the
//!    expected result of a position is modelled as `sigmoid(k * eval)`. First
//!    `k` is fitted for the starting weights, then every weight is fitted by
//!    gradient descent (Adam) on the mean squared error against the results.
//!
//! The fitted weights then play the old ones in matches ([`crate::selfplay`]),
//! and new games are generated with them for another round.

use crate::board::{Board, Color, Geometry};
use crate::eval::{EvalWeights, Evaluator, NF, NW};
use crate::search::{Engine, Limits};
use crate::selfplay::{random_opening, Rng};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::Mutex;

/// One training position (both colours' discs), the game's result and the
/// self-play search's score for it. Positions rather than feature counts are
/// stored, so the same games can be refitted after the features change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sample {
    pub red: u128,
    pub yellow: u128,
    /// Result for Red: 0 loss, 1 draw, 2 win.
    pub result: u8,
    /// The search's score for Red when the engine chose the move here
    /// (`None` for a random exploring move, and in older data files).
    pub score: Option<i32>,
}

impl Sample {
    pub fn target(&self) -> f64 {
        self.result as f64 / 2.0
    }

    /// A blend of the result and the search's score,
    /// `(1 - lambda) * result + lambda * sigmoid(k * score)`. A lost game no
    /// longer marks every one of its positions as lost, only as far as the
    /// search agrees.
    pub fn blended_target(&self, lambda: f64, k: f64) -> f64 {
        match self.score {
            Some(s) if lambda > 0.0 => {
                (1.0 - lambda) * self.target() + lambda * sigmoid(k * s as f64)
            }
            _ => self.target(),
        }
    }

    pub fn board(&self, geo: Geometry) -> Board {
        Board::from_stones(geo, self.red, self.yellow).expect("stored position is legal")
    }
}

#[derive(Clone, Debug)]
pub struct GenConfig {
    pub geo: Geometry,
    pub weights: EvalWeights,
    pub games: u32,
    pub limits: Limits,
    pub threads: usize,
    pub seed: u64,
    /// Random opening length, chosen uniformly in this range for each game.
    pub random_min: u32,
    pub random_max: u32,
    /// Chance of a random (but not immediately losing) move after the opening.
    pub explore: f64,
    pub hash_mb: usize,
}

impl GenConfig {
    pub fn new(geo: Geometry) -> GenConfig {
        GenConfig {
            geo,
            weights: EvalWeights::tuned(geo),
            games: 1000,
            limits: Limits::nodes(20_000),
            threads: 1,
            seed: 1,
            random_min: 2,
            random_max: 8,
            explore: 0.02,
            hash_mb: 16,
        }
    }
}

/// True when neither side can win at once: the evaluation's own territory.
pub fn is_quiet(b: &Board) -> bool {
    let p = b.playable_cells();
    let me = b.side_to_move();
    b.threats(me) & p == 0 && b.threats(me.other()) & p == 0
}

/// A legal move that neither wins at once nor hands the opponent a win.
fn random_safe_move(b: &Board, rng: &mut Rng) -> Option<usize> {
    let safe: Vec<usize> = b
        .legal_moves()
        .into_iter()
        .filter(|&c| {
            let mut nb = *b;
            nb.play(c);
            !nb.legal_moves().iter().any(|&r| nb.is_winning_move(r))
        })
        .collect();
    if safe.is_empty() {
        None
    } else {
        Some(safe[rng.below(safe.len())])
    }
}

/// Play one self-play game and return its quiet positions with the result.
pub fn play_training_game(engine: &mut Engine, cfg: &GenConfig, rng: &mut Rng) -> Vec<Sample> {
    let span = cfg.random_max.saturating_sub(cfg.random_min) + 1;
    let n = cfg.random_min + rng.below(span as usize) as u32;
    let opening = random_opening(cfg.geo, n, rng);
    let mut b = Board::from_moves(cfg.geo, &opening).expect("legal opening");
    engine.clear();
    let mut seen: Vec<(u128, u128, Option<i32>)> = vec![];
    while !b.is_over() {
        let quiet = is_quiet(&b);
        let explore = cfg.explore > 0.0
            && is_quiet(&b)
            && (rng.next_u64() % 1_000_000) as f64 / 1_000_000.0 < cfg.explore;
        let mv = if explore {
            random_safe_move(&b, rng)
        } else {
            None
        };
        let (mv, score) = match mv {
            Some(m) => (m, None),
            None => {
                let info = engine.search(&b, cfg.limits);
                let red = if b.side_to_move() == Color::Red {
                    info.score
                } else {
                    -info.score
                };
                (info.best_move.expect("game not over"), Some(red))
            }
        };
        if quiet {
            seen.push((b.stones(Color::Red), b.stones(Color::Yellow), score));
        }
        b.play(mv);
    }
    let result = match b.winner() {
        Some(Color::Red) => 2,
        Some(Color::Yellow) => 0,
        None => 1,
    };
    seen.into_iter()
        .map(|(red, yellow, score)| Sample {
            red,
            yellow,
            result,
            score,
        })
        .collect()
}

/// Generate training positions on `cfg.threads` threads. `progress` is called
/// after every game with the number of games done and positions so far.
pub fn generate(cfg: &GenConfig, progress: impl Fn(u32, usize) + Sync) -> Vec<Sample> {
    // Each game's positions go in its own slot, so the file lists them in
    // game order whatever thread played which game.
    let out: Mutex<Vec<Vec<Sample>>> = Mutex::new(vec![Vec::new(); cfg.games as usize]);
    let total = AtomicUsize::new(0);
    let done = AtomicU32::new(0);
    let next = AtomicU32::new(0);
    std::thread::scope(|s| {
        for t in 0..cfg.threads.max(1) {
            let out = &out;
            let total = &total;
            let done = &done;
            let next = &next;
            let progress = &progress;
            s.spawn(move || {
                let mut engine = Engine::new(cfg.geo, cfg.weights, cfg.hash_mb);
                loop {
                    let g = next.fetch_add(1, Ordering::Relaxed);
                    if g >= cfg.games {
                        break;
                    }
                    // One generator per game, so the data does not depend on threads.
                    let mut rng = Rng::new(cfg.seed.wrapping_mul(1_000_003).wrapping_add(g as u64));
                    let samples = play_training_game(&mut engine, cfg, &mut rng);
                    let n = samples.len();
                    out.lock().unwrap()[g as usize] = samples;
                    let total = total.fetch_add(n, Ordering::Relaxed) + n;
                    let d = done.fetch_add(1, Ordering::Relaxed) + 1;
                    progress(d, total);
                }
                let _ = t;
            });
        }
    });
    out.into_inner().unwrap().concat()
}

const DATA_MAGIC: &[u8; 8] = b"C4TUNE03";
/// The format before search scores were stored, still read.
const DATA_MAGIC_02: &[u8; 8] = b"C4TUNE02";
const REC: usize = 37;
const REC_02: usize = 33;
/// Stored for a sample with no search score.
const NO_SCORE: i32 = i32::MIN;

/// Save samples: magic, rows u8, cols u8, count u64, then per sample Red's
/// and Yellow's discs (little-endian u128 each), a result byte and the
/// search score for Red (little-endian i32, `i32::MIN` for none).
pub fn save(path: &str, geo: Geometry, samples: &[Sample]) -> Result<(), String> {
    let mut buf = Vec::with_capacity(18 + samples.len() * REC);
    buf.extend_from_slice(DATA_MAGIC);
    buf.push(geo.rows as u8);
    buf.push(geo.cols as u8);
    buf.extend_from_slice(&(samples.len() as u64).to_le_bytes());
    for s in samples {
        buf.extend_from_slice(&s.red.to_le_bytes());
        buf.extend_from_slice(&s.yellow.to_le_bytes());
        buf.push(s.result);
        buf.extend_from_slice(&s.score.unwrap_or(NO_SCORE).to_le_bytes());
    }
    let mut f = std::fs::File::create(path).map_err(|e| format!("{path}: {e}"))?;
    f.write_all(&buf).map_err(|e| format!("{path}: {e}"))
}

/// Load samples saved by [`save`], checking the board size and every position.
pub fn load(path: &str, geo: Geometry) -> Result<Vec<Sample>, String> {
    let mut raw = vec![];
    std::fs::File::open(path)
        .and_then(|mut f| f.read_to_end(&mut raw))
        .map_err(|e| format!("{path}: {e}"))?;
    let rec = match raw.get(..8) {
        Some(m) if m == DATA_MAGIC => REC,
        Some(m) if m == DATA_MAGIC_02 => REC_02,
        _ => return Err(format!("{path}: not a tuning data file")),
    };
    if raw.len() < 18 {
        return Err(format!("{path}: truncated"));
    }
    if raw[8] as usize != geo.rows || raw[9] as usize != geo.cols {
        return Err(format!(
            "{path}: data is for {}x{}, not {geo}",
            raw[8], raw[9]
        ));
    }
    let n = u64::from_le_bytes(raw[10..18].try_into().unwrap()) as usize;
    if raw.len() != 18 + n * rec {
        return Err(format!("{path}: truncated"));
    }
    let mut out = Vec::with_capacity(n);
    for chunk in raw[18..].chunks_exact(rec) {
        let score = if rec == REC {
            Some(i32::from_le_bytes(chunk[33..37].try_into().unwrap())).filter(|&v| v != NO_SCORE)
        } else {
            None
        };
        let s = Sample {
            red: u128::from_le_bytes(chunk[..16].try_into().unwrap()),
            yellow: u128::from_le_bytes(chunk[16..32].try_into().unwrap()),
            result: chunk[32],
            score,
        };
        if s.result > 2 {
            return Err(format!("{path}: bad result byte"));
        }
        Board::from_stones(geo, s.red, s.yellow).map_err(|e| format!("{path}: {e}"))?;
        out.push(s);
    }
    Ok(out)
}

/// Training and validation samples: every `every`-th sample validates.
pub fn split_samples(samples: &[Sample], every: usize) -> (Vec<Sample>, Vec<Sample>) {
    let (mut a, mut b) = (vec![], vec![]);
    for (i, s) in samples.iter().enumerate() {
        if every > 0 && i % every == every - 1 {
            b.push(*s);
        } else {
            a.push(*s);
        }
    }
    (a, b)
}

#[inline]
fn sigmoid(x: f64) -> f64 {
    1.0 / (1.0 + (-x).exp())
}

/// Features as floats, laid out for fast passes.
pub struct Dataset {
    pub x: Vec<[f64; NW]>,
    pub y: Vec<f64>,
}

impl Dataset {
    /// Tuning features of every sample, as `eval` counts them.
    pub fn new(samples: &[Sample], eval: &Evaluator) -> Dataset {
        let geo = eval.geometry();
        Dataset {
            x: samples
                .iter()
                .map(|s| eval.tuning_features(&s.board(geo)))
                .collect(),
            y: samples.iter().map(|s| s.target()).collect(),
        }
    }

    pub fn len(&self) -> usize {
        self.y.len()
    }

    pub fn is_empty(&self) -> bool {
        self.y.is_empty()
    }

    /// Split off every `every`-th sample as a validation set.
    pub fn split(samples: &[Sample], every: usize, eval: &Evaluator) -> (Dataset, Dataset) {
        let (a, b) = split_samples(samples, every);
        (Dataset::new(&a, eval), Dataset::new(&b, eval))
    }

    /// Replace the targets with [`Sample::blended_target`] (same order as
    /// the samples the set was made from).
    pub fn blend(&mut self, samples: &[Sample], lambda: f64, k: f64) {
        assert_eq!(samples.len(), self.len());
        self.y = samples
            .iter()
            .map(|s| s.blended_target(lambda, k))
            .collect();
    }

    /// Mean squared error of `sigmoid(k * w.x)` against the results.
    pub fn mse(&self, w: &[f64; NW], k: f64) -> f64 {
        if self.is_empty() {
            return 0.0;
        }
        let mut e = 0.0;
        for (x, &y) in self.x.iter().zip(&self.y) {
            let s: f64 = x.iter().zip(w).map(|(a, b)| a * b).sum();
            let d = sigmoid(k * s) - y;
            e += d * d;
        }
        e / self.len() as f64
    }

    /// Error and its gradient with respect to the weights, on `threads` threads.
    fn mse_grad(&self, w: &[f64; NW], k: f64, threads: usize) -> (f64, [f64; NW]) {
        let n = self.len();
        let chunk = n.div_ceil(threads.max(1)).max(1);
        let parts: Vec<(f64, [f64; NW])> = std::thread::scope(|s| {
            let handles: Vec<_> = self
                .x
                .chunks(chunk)
                .zip(self.y.chunks(chunk))
                .map(|(xs, ys)| {
                    s.spawn(move || {
                        let mut e = 0.0;
                        let mut g = [0.0; NW];
                        for (x, &y) in xs.iter().zip(ys) {
                            let s: f64 = x.iter().zip(w).map(|(a, b)| a * b).sum();
                            let p = sigmoid(k * s);
                            let d = p - y;
                            e += d * d;
                            let c = 2.0 * d * p * (1.0 - p) * k;
                            for i in 0..NW {
                                g[i] += c * x[i];
                            }
                        }
                        (e, g)
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        });
        let mut e = 0.0;
        let mut g = [0.0; NW];
        for (pe, pg) in parts {
            e += pe;
            for i in 0..NW {
                g[i] += pg[i];
            }
        }
        let inv = 1.0 / n.max(1) as f64;
        (e * inv, g.map(|v| v * inv))
    }
}

/// The scale that best fits the results to the samples' search scores,
/// `sigmoid(k * score)` (golden-section search on log k). The scores are in
/// the self-play engine's units, which need not be the fitted weights'.
pub fn fit_score_k(samples: &[Sample]) -> f64 {
    let scored: Vec<(f64, f64)> = samples
        .iter()
        .filter_map(|s| s.score.map(|v| (v as f64, s.target())))
        .collect();
    golden(|k| {
        scored
            .iter()
            .map(|&(v, y)| (sigmoid(k * v) - y).powi(2))
            .sum::<f64>()
            / scored.len().max(1) as f64
    })
}

fn golden(f: impl Fn(f64) -> f64) -> f64 {
    let (mut lo, mut hi) = ((1e-6f64).ln(), (1.0f64).ln());
    let phi = (5f64.sqrt() - 1.0) / 2.0;
    let f = |lk: f64| f(lk.exp());
    let mut a = hi - phi * (hi - lo);
    let mut b = lo + phi * (hi - lo);
    let (mut fa, mut fb) = (f(a), f(b));
    for _ in 0..60 {
        if fa < fb {
            hi = b;
            b = a;
            fb = fa;
            a = hi - phi * (hi - lo);
            fa = f(a);
        } else {
            lo = a;
            a = b;
            fa = fb;
            b = lo + phi * (hi - lo);
            fb = f(b);
        }
    }
    ((lo + hi) / 2.0).exp()
}

/// The `k` that best fits the results with the weights held fixed
/// (golden-section search on log k).
pub fn fit_k(data: &Dataset, w: &[f64; NW]) -> f64 {
    golden(|k| data.mse(w, k))
}

#[derive(Clone, Debug)]
pub struct FitConfig {
    pub epochs: u32,
    /// Adam step size, in weight units of the starting weights.
    pub lr: f64,
    /// Features (indices into [`crate::eval::FEATURE_NAMES`]) whose opening
    /// and endgame weights stay at their starting values.
    pub frozen: Vec<usize>,
    /// Keep each feature's opening and endgame weights equal (a flat fit).
    pub tied: bool,
    pub threads: usize,
    /// The sigmoid scale, when fixed beforehand (fitted to `start` otherwise).
    pub k: Option<f64>,
}

impl Default for FitConfig {
    fn default() -> Self {
        FitConfig {
            epochs: 3000,
            lr: 0.5,
            frozen: vec![],
            tied: false,
            threads: 4,
            k: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct FitReport {
    pub k: f64,
    pub start_train: f64,
    pub start_valid: f64,
    pub end_train: f64,
    pub end_valid: f64,
    /// Fitted weights before rounding.
    pub raw: [f64; NW],
}

/// Fit the weights to the results, starting from `start`. The sigmoid scale
/// `k` is fitted once for `start` and then held fixed, so the fitted weights
/// stay in the same units as the starting ones and can be rounded to integers.
pub fn fit(
    train: &Dataset,
    valid: &Dataset,
    start: EvalWeights,
    cfg: &FitConfig,
    mut log: impl FnMut(u32, f64, f64),
) -> (EvalWeights, FitReport) {
    let mut w = start.0.map(|v| v as f64);
    let k = cfg.k.unwrap_or_else(|| fit_k(train, &w));
    let start_train = train.mse(&w, k);
    let start_valid = valid.mse(&w, k);
    let (b1, b2, eps) = (0.9, 0.999, 1e-12);
    let mut m = [0.0; NW];
    let mut v = [0.0; NW];
    let mut best = (start_valid, w);
    for t in 1..=cfg.epochs {
        let (e, mut g) = train.mse_grad(&w, k, cfg.threads);
        if cfg.tied {
            for i in 0..NF {
                let s = g[i] + g[NF + i];
                g[i] = s;
                g[NF + i] = s;
            }
        }
        for i in 0..NW {
            if cfg.frozen.contains(&(i % NF)) {
                continue;
            }
            m[i] = b1 * m[i] + (1.0 - b1) * g[i];
            v[i] = b2 * v[i] + (1.0 - b2) * g[i] * g[i];
            let mh = m[i] / (1.0 - b1.powi(t as i32));
            let vh = v[i] / (1.0 - b2.powi(t as i32));
            w[i] -= cfg.lr * mh / (vh.sqrt() + eps);
        }
        if t % 100 == 0 || t == cfg.epochs {
            let ve = valid.mse(&w, k);
            if valid.is_empty() || ve < best.0 {
                best = (ve, w);
            }
            log(t, e, ve);
        }
    }
    let raw = if valid.is_empty() { w } else { best.1 };
    let rounded = EvalWeights(raw.map(|x| x.round() as i32));
    let rw = rounded.0.map(|x| x as f64);
    let report = FitReport {
        k,
        start_train,
        start_valid,
        end_train: train.mse(&rw, k),
        end_valid: valid.mse(&rw, k),
        raw,
    };
    (rounded, report)
}

/// Multiply every weight by `factor` (for finer integer resolution).
pub fn scaled(w: EvalWeights, factor: i32) -> EvalWeights {
    EvalWeights(w.0.map(|v| v * factor))
}
