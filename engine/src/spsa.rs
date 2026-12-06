//! SPSA: tune the weights on game results directly.
//!
//! Texel's method ([`crate::tune`]) fits the evaluation to the results of
//! self-play games, which is fast but only a proxy for playing strength.
//! SPSA (simultaneous perturbation stochastic approximation) measures
//! strength itself: every iteration nudges all the weights at once by a
//! random +-`c` each, plays the `+` engine against the `-` engine in a few
//! seat-swapped game pairs, and moves the weights towards whichever side
//! scored better. Over thousands of iterations the noise averages out.
//!
//! Iterations run on several threads at once against a shared set of
//! weights (as distributed testers do), so results are not bit-for-bit
//! reproducible across thread counts.

use crate::board::Geometry;
use crate::eval::{EvalWeights, NW};
use crate::opening::OpeningRule;
use crate::search::{Engine, Limits};
use crate::selfplay::{play_match, Rng};
use std::sync::Mutex;

#[derive(Clone, Debug)]
pub struct SpsaConfig {
    pub geo: Geometry,
    pub rule: OpeningRule,
    pub limits: Limits,
    pub iterations: u32,
    /// Seat-swapped game pairs per iteration.
    pub pairs: u32,
    pub random_plies: u32,
    pub threads: usize,
    pub seed: u64,
    /// Perturbation of each weight: `max(c_min, c_frac * |start weight|)`.
    pub c_frac: f64,
    pub c_min: f64,
    /// Step size: a weight moves by `lr * c * (score difference)` per
    /// iteration, decaying as `(1 + A) / (k + A)` with `A` a tenth of the run.
    pub lr: f64,
    /// Weights to tune (indices into the [`NW`] weights); all when empty.
    pub params: Vec<usize>,
    pub hash_mb: usize,
}

impl SpsaConfig {
    pub fn new(geo: Geometry) -> SpsaConfig {
        SpsaConfig {
            geo,
            rule: OpeningRule::Swap,
            limits: Limits::nodes(8000),
            iterations: 1000,
            pairs: 2,
            random_plies: 4,
            threads: 1,
            seed: 1,
            c_frac: 0.1,
            c_min: 3.0,
            lr: 1.0,
            params: vec![],
            hash_mb: 8,
        }
    }
}

#[derive(Clone, Debug)]
pub struct SpsaReport {
    /// The tuned weights before rounding.
    pub theta: [f64; NW],
    pub games: u64,
    /// Games won by the `+` side minus games won by the `-` side, summed.
    pub plus_minus: i64,
}

/// Run SPSA from `start`. `log` sees the iteration number and the current
/// weights after each finished iteration.
pub fn spsa(
    start: EvalWeights,
    cfg: &SpsaConfig,
    log: impl Fn(u32, &[f64; NW]) + Sync,
) -> (EvalWeights, SpsaReport) {
    let params: Vec<usize> = if cfg.params.is_empty() {
        (0..NW).collect()
    } else {
        cfg.params.clone()
    };
    let c: Vec<f64> = (0..NW)
        .map(|i| (cfg.c_frac * start.0[i].abs() as f64).max(cfg.c_min))
        .collect();
    let big_a = (cfg.iterations as f64 / 10.0).max(1.0);
    struct State {
        theta: [f64; NW],
        next: u32,
        done: u32,
        games: u64,
        plus_minus: i64,
    }
    let state = Mutex::new(State {
        theta: start.0.map(|v| v as f64),
        next: 0,
        done: 0,
        games: 0,
        plus_minus: 0,
    });
    let round = |t: &[f64; NW]| EvalWeights(t.map(|x| x.round() as i32));
    std::thread::scope(|s| {
        for _ in 0..cfg.threads.max(1) {
            let state = &state;
            let params = &params;
            let c = &c;
            let log = &log;
            s.spawn(move || {
                let mut plus = Engine::new(cfg.geo, start, cfg.hash_mb);
                let mut minus = Engine::new(cfg.geo, start, cfg.hash_mb);
                loop {
                    let (k, delta, wp, wm) = {
                        let mut st = state.lock().unwrap();
                        if st.next >= cfg.iterations {
                            break;
                        }
                        let k = st.next;
                        st.next += 1;
                        let mut rng =
                            Rng::new(cfg.seed.wrapping_mul(7_777_777).wrapping_add(k as u64));
                        let mut delta = [0.0; NW];
                        for &i in params.iter() {
                            delta[i] = if rng.next_u64() & 1 == 0 { 1.0 } else { -1.0 };
                        }
                        let mut tp = st.theta;
                        let mut tm = st.theta;
                        for i in 0..NW {
                            tp[i] += c[i] * delta[i];
                            tm[i] -= c[i] * delta[i];
                        }
                        (k, delta, round(&tp), round(&tm))
                    };
                    plus.set_weights(wp);
                    minus.set_weights(wm);
                    let res = play_match(
                        &mut plus,
                        &mut minus,
                        cfg.geo,
                        cfg.rule,
                        cfg.limits,
                        cfg.pairs,
                        cfg.random_plies,
                        cfg.seed ^ (k as u64).wrapping_mul(0x9E37_79B9),
                        |_, _, _| {},
                    );
                    let games = res.games().max(1) as f64;
                    let r = (res.a_wins as f64 - res.b_wins as f64) / games;
                    let mut st = state.lock().unwrap();
                    let step = cfg.lr * (1.0 + big_a) / (k as f64 + 1.0 + big_a);
                    for &i in params.iter() {
                        st.theta[i] += step * c[i] * r * delta[i];
                    }
                    st.games += res.games() as u64;
                    st.plus_minus += res.a_wins as i64 - res.b_wins as i64;
                    st.done += 1;
                    let (d, t) = (st.done, st.theta);
                    drop(st);
                    log(d, &t);
                }
            });
        }
    });
    let st = state.into_inner().unwrap();
    (
        round(&st.theta),
        SpsaReport {
            theta: st.theta,
            games: st.games,
            plus_minus: st.plus_minus,
        },
    )
}
