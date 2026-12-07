//! Tests for the neural-network evaluation (issue #27).

use c4engine::board::{Board, Color, Geometry};
use c4engine::eval::EvalWeights;
use c4engine::nnue::{self, FloatNet, Net, TrainConfig};
use c4engine::search::{Engine, EvalKind, Limits};
use c4engine::selfplay::{random_opening, Rng};
use c4engine::tune::{self, GenConfig};

fn geo(s: &str) -> Geometry {
    Geometry::parse(s).unwrap()
}

#[test]
fn the_built_in_network_is_for_9x9_only() {
    // 10x10 keeps the weighted features: its network did not beat them.
    let n = nnue::builtin(geo("9x9")).expect("no 9x9 network");
    assert_eq!(n.geo, geo("9x9"));
    for s in ["6x7", "8x9", "9x8", "10x10"] {
        assert!(nnue::builtin(geo(s)).is_none(), "{s}");
    }
}

#[test]
fn network_files_are_checked() {
    let g = geo("9x9");
    let raw = FloatNet::new(g, 16, 1).save_quantised(0.004);
    assert!(Net::from_bytes(&raw).is_ok());
    assert!(Net::from_bytes(&raw[..raw.len() - 1]).is_err());
    let mut bad = raw.clone();
    bad[0] ^= 1;
    assert!(Net::from_bytes(&bad).is_err());
    assert!(Net::from_bytes(b"short").is_err());
    assert!(EvalKind::parse("classic").is_ok());
    assert!(EvalKind::parse("net").is_ok());
    assert!(EvalKind::parse("/no/such/file.net").is_err());
}

#[test]
fn the_engine_uses_a_network_only_on_its_own_size() {
    let mut e = Engine::new(geo("9x9"), EvalWeights::tuned(geo("9x9")), 8);
    assert!(!e.uses_net());
    e.set_eval(EvalKind::Net);
    assert!(e.uses_net());
    // Moving to a size without a network falls back to the weights, and back.
    let b = Board::from_moves(geo("6x7"), &[3]).unwrap();
    e.search(&b, Limits::depth(4));
    assert!(!e.uses_net());
    let b10 = Board::from_moves(geo("10x10"), &[4]).unwrap();
    e.search(&b10, Limits::depth(4));
    assert!(!e.uses_net());
    let b9 = Board::from_moves(geo("9x9"), &[4]).unwrap();
    e.search(&b9, Limits::depth(4));
    assert!(e.uses_net());
    // A network from a file serves only the size it was trained for.
    e.search(&b10, Limits::depth(4));
    let raw = FloatNet::new(geo("9x9"), 16, 2).save_quantised(0.004);
    let n = std::sync::Arc::new(Net::from_bytes(&raw).unwrap());
    e.set_eval(EvalKind::NetFile(n));
    assert!(!e.uses_net());
    e.search(&b9, Limits::depth(4));
    assert!(e.uses_net());
}

#[test]
fn the_network_engine_plays_legal_games_and_takes_wins() {
    for s in ["9x9", "10x10"] {
        let g = geo(s);
        let mut e = Engine::new(g, EvalWeights::tuned(g), 8);
        e.set_eval(EvalKind::Net);
        let mut rng = Rng::new(4);
        for _ in 0..3 {
            let mut b = Board::from_moves(g, &random_opening(g, 4, &mut rng)).unwrap();
            while !b.is_over() {
                let m = e.search(&b, Limits::nodes(3000)).best_move.unwrap();
                assert!(b.legal_moves().contains(&m));
                // An immediate win is always taken.
                let wins = b.threats(b.side_to_move()) & b.playable_cells();
                if wins != 0 {
                    let mut c = b;
                    c.play(m);
                    assert!(c.winner().is_some(), "{s}: missed a win\n{b}");
                }
                b.play(m);
            }
        }
    }
}

#[test]
fn the_built_in_network_prefers_the_side_that_is_ahead() {
    // Red with three stacked threats on 9x9 against nothing: Red is winning
    // whoever is to move.
    let g = geo("9x9");
    let n = nnue::builtin(g).unwrap();
    let b = Board::from_moves(g, &[0, 8, 1, 8, 2, 7, 0, 7, 1, 6, 2]).unwrap();
    let t = [b.threats(Color::Red), b.threats(Color::Yellow)];
    let m = b.mirrored();
    let tm = [m.threats(Color::Red), m.threats(Color::Yellow)];
    assert!(n.evaluate_red(&b, t) > 0, "{}", n.evaluate_red(&b, t));
    assert!(n.evaluate_red(&m, tm) > 0);
}

#[test]
fn training_lowers_the_error_and_reproduces() {
    let g = geo("6x7");
    let mut cfg = GenConfig::new(g);
    cfg.games = 40;
    cfg.limits = Limits::nodes(2000);
    cfg.threads = 2;
    let samples = tune::generate(&cfg, |_, _| {});
    let (train, valid) = tune::split_samples(&samples, 10);
    let ks = tune::fit_score_k(&train);
    let tc = TrainConfig {
        hidden: 16,
        epochs: 4,
        batch: 64,
        lr: 0.002,
        lambda: 0.5,
        threads: 2,
        seed: 3,
    };
    let mut first = None;
    let mut last = 0.0;
    let net = nnue::train(g, &train, &valid, ks, &tc, &mut |r| {
        first.get_or_insert(r.valid_error);
        last = r.valid_error;
    });
    assert!(last <= first.unwrap() + 1e-9);
    let again = nnue::train(g, &train, &valid, ks, &tc, &mut |_| {});
    assert_eq!(net.save_quantised(ks), again.save_quantised(ks));
    let q = Net::from_bytes(&net.save_quantised(ks)).unwrap();
    assert_eq!(q.geo, g);
}
