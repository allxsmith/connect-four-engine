//! Tests for the feature evaluation, the tuned weights and the tuner.

use c4engine::board::{Board, Color, Geometry};
use c4engine::eval::{red_good_parity, EvalWeights, Evaluator, FEATURE_NAMES, NF};
use c4engine::search::{Engine, Limits};
use c4engine::selfplay::{random_opening, MatchResult, Rng};
use c4engine::tune::{self, Dataset, FitConfig, GenConfig, Sample};

/// The stage 1 evaluation, copied verbatim in spirit: windows, threats with
/// a parity bonus, a stacked bonus and a divisor for undercut threats, centre.
fn stage1_eval_red(b: &Board) -> i32 {
    let geo = b.geometry();
    let (window, threat, good_parity, stacked, undercut, centre) =
        ([0, 1, 4, 0], 20, 45, 150, 4, 2);
    let red = b.stones(Color::Red);
    let yel = b.stones(Color::Yellow);
    let mut s = 0;
    let dirs: [(i32, i32); 4] = [(0, 1), (1, 0), (1, 1), (-1, 1)];
    for r in 0..geo.rows as i32 {
        for c in 0..geo.cols as i32 {
            for &(dr, dc) in &dirs {
                let cells: Vec<(i32, i32)> = (0..4).map(|k| (r + dr * k, c + dc * k)).collect();
                if cells.iter().any(|&(rr, cc)| {
                    rr < 0 || cc < 0 || rr >= geo.rows as i32 || cc >= geo.cols as i32
                }) {
                    continue;
                }
                let (mut nr, mut ny) = (0, 0);
                for &(rr, cc) in &cells {
                    match b.cell(rr as usize, cc as usize) {
                        Some(Color::Red) => nr += 1,
                        Some(Color::Yellow) => ny += 1,
                        None => {}
                    }
                }
                if nr > 0 && ny == 0 {
                    s += window[nr.min(3)];
                } else if ny > 0 && nr == 0 {
                    s -= window[ny.min(3)];
                }
            }
        }
    }
    let threat_score = |own: u128, opp: u128, red_side: bool| {
        let mut t = 0;
        for col in 0..geo.cols {
            for row in 0..geo.rows {
                let cell = geo.bit(row, col);
                if own & cell == 0 {
                    continue;
                }
                let mut v = threat;
                if red_good_parity(geo, row) == red_side {
                    v += good_parity;
                }
                if row > 0 && own & geo.bit(row - 1, col) != 0 {
                    v += stacked;
                }
                if (0..row).any(|r| opp & geo.bit(r, col) != 0) {
                    v /= undercut;
                }
                t += v;
            }
        }
        t
    };
    let tr = b.threats(Color::Red);
    let ty = b.threats(Color::Yellow);
    s += threat_score(tr, ty, true);
    s -= threat_score(ty, tr, false);
    for c in 0..geo.cols {
        let d2 = (2 * c as i32 - (geo.cols as i32 - 1)).abs();
        let cw = geo.cols as i32 - d2;
        let diff = (0..geo.rows)
            .map(|r| match b.cell(r, c) {
                Some(Color::Red) => 1,
                Some(Color::Yellow) => -1,
                None => 0,
            })
            .sum::<i32>();
        s += diff * cw * centre;
    }
    s
}

fn random_positions(geo: Geometry, n: usize, seed: u64) -> Vec<Board> {
    let mut rng = Rng::new(seed);
    let mut out = vec![];
    while out.len() < n {
        let mut b = Board::new(geo);
        while !b.is_over() {
            out.push(b);
            let moves = b.legal_moves();
            b.play(moves[rng.below(moves.len())]);
        }
    }
    out
}

#[test]
fn handmade_weights_reproduce_the_stage1_evaluation() {
    for geo in Geometry::bga_sizes() {
        let ev = Evaluator::new(geo, EvalWeights::handmade());
        for b in random_positions(geo, 3000, 11) {
            assert_eq!(ev.evaluate_red(&b), stage1_eval_red(&b), "{geo}\n{b}");
        }
    }
}

#[test]
fn evaluation_is_the_dot_product_of_features_and_is_colour_symmetric() {
    for geo in Geometry::bga_sizes() {
        let w = EvalWeights::tuned(geo);
        let ev = Evaluator::new(geo, w);
        for b in random_positions(geo, 500, 5) {
            let f = ev.features(&b);
            let dot: i32 = (0..NF).map(|i| f[i] * w.0[i]).sum();
            assert_eq!(dot, ev.evaluate_red(&b));
            // Mirror image: every feature is left-right symmetric.
            assert_eq!(ev.features(&b.mirrored()), f, "{geo}\n{b}");
        }
    }
}

#[test]
fn tuned_weights_exist_for_every_bga_size_and_differ_from_handmade() {
    for geo in Geometry::bga_sizes() {
        let w = EvalWeights::tuned(geo);
        assert_ne!(w, EvalWeights::handmade(), "{geo} has no tuned weights");
        assert_eq!(Engine::with_defaults(geo).weights(), w);
    }
}

#[test]
fn weight_specs_round_trip() {
    let geo = Geometry::new(9, 9).unwrap();
    let w = EvalWeights::from_spec("handmade,centre=7,zugzwang=-3", geo).unwrap();
    assert_eq!(w.get("centre"), Some(7));
    assert_eq!(w.get("zugzwang"), Some(-3));
    assert_eq!(EvalWeights::from_spec(&w.to_spec(), geo).unwrap(), w);
    assert_eq!(
        EvalWeights::from_spec("tuned", geo).unwrap(),
        EvalWeights::tuned(geo)
    );
    assert_eq!(
        EvalWeights::from_spec("default", geo).unwrap(),
        EvalWeights::tuned(geo)
    );
    assert!(EvalWeights::from_spec("nonsense=3", geo).is_err());
    assert_eq!(FEATURE_NAMES.len(), NF);
}

#[test]
fn engine_switches_tuned_weights_with_the_board_size() {
    let small = Geometry::new(6, 7).unwrap();
    let big = Geometry::new(10, 10).unwrap();
    let mut e = Engine::with_defaults(small);
    e.search(&Board::new(big), Limits::depth(2));
    assert_eq!(e.weights(), EvalWeights::tuned(big));
    // Explicit weights stay put.
    let mut e = Engine::new(small, EvalWeights::plain(), 4);
    e.search(&Board::new(big), Limits::depth(2));
    assert_eq!(e.weights(), EvalWeights::plain());
}

#[test]
fn generated_data_is_quiet_reproducible_and_survives_a_round_trip() {
    let geo = Geometry::new(6, 7).unwrap();
    let mut cfg = GenConfig::new(geo);
    cfg.games = 12;
    cfg.limits = Limits::nodes(2000);
    cfg.threads = 3;
    let a = tune::generate(&cfg, |_, _| {});
    cfg.threads = 1;
    let mut b = tune::generate(&cfg, |_, _| {});
    assert!(a.len() > 100);
    // Same games whatever the thread count (order may differ).
    let key = |s: &Sample| (s.f, s.result);
    let mut a2 = a.clone();
    a2.sort_by_key(key);
    b.sort_by_key(key);
    assert_eq!(a2, b);
    assert!(a.iter().all(|s| s.result <= 2));
    let path = std::env::temp_dir().join("c4-tune-test.bin");
    let path = path.to_str().unwrap();
    tune::save(path, geo, &a).unwrap();
    assert_eq!(tune::load(path, geo).unwrap(), a);
    assert!(tune::load(path, Geometry::new(9, 9).unwrap()).is_err());
    let _ = std::fs::remove_file(path);
}

#[test]
fn fitting_recovers_known_weights() {
    // Results drawn from a known logistic model; the fit should find it.
    let mut rng = Rng::new(3);
    let mut truth = [0f64; NF];
    truth[1] = 6.0;
    truth[4] = 40.0;
    truth[9] = 3.0;
    let k = 0.01;
    let mut samples = vec![];
    for _ in 0..40_000 {
        let mut f = [0i16; NF];
        for v in f.iter_mut() {
            *v = rng.below(11) as i16 - 5;
        }
        let s: f64 = (0..NF).map(|i| truth[i] * f[i] as f64).sum();
        let p = 1.0 / (1.0 + (-k * s).exp());
        let u = (rng.next_u64() % 1_000_000) as f64 / 1e6;
        samples.push(Sample {
            f,
            result: if u < p { 2 } else { 0 },
        });
    }
    let (train, valid) = Dataset::split(&samples, 10);
    let mut start = EvalWeights([0; NF]);
    start.0[4] = 40;
    let cfg = FitConfig {
        epochs: 1500,
        lr: 1.0,
        frozen: vec![],
        threads: 2,
    };
    let (_, rep) = tune::fit(&train, &valid, start, &cfg, |_, _, _| {});
    assert!(rep.end_valid < rep.start_valid);
    // k was fitted for the start weights, so the scale differs; compare ratios.
    let w = rep.raw;
    let ratio = w[4] / w[1];
    assert!((ratio - 40.0 / 6.0).abs() < 1.0, "{w:?}");
    let ratio = w[4] / w[9];
    assert!((ratio - 40.0 / 3.0).abs() < 2.0, "{w:?}");
    assert!(w[0].abs() < 0.05 * w[4], "{w:?}");
}

#[test]
fn elo_estimates_are_sane() {
    let even = MatchResult {
        a_wins: 50,
        b_wins: 50,
        draws: 0,
        ..Default::default()
    };
    let (e, m) = even.elo();
    assert!(e.abs() < 1e-9 && m > 50.0 && m < 80.0);
    let better = MatchResult {
        a_wins: 76,
        b_wins: 24,
        draws: 0,
        ..Default::default()
    };
    let (e, _) = better.elo();
    assert!((e - 200.0).abs() < 5.0, "{e}");
}

#[test]
fn random_openings_are_reproducible() {
    let geo = Geometry::new(9, 9).unwrap();
    let a = random_opening(geo, 6, &mut Rng::new(9));
    let b = random_opening(geo, 6, &mut Rng::new(9));
    assert_eq!(a, b);
}
