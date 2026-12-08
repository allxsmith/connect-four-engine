//! Tests for engine-vs-engine matches: the shared queue of game pairs and the
//! sequential test (SPRT) that stops a match early.

use c4engine::board::Geometry;
use c4engine::eval::EvalWeights;
use c4engine::opening::OpeningRule;
use c4engine::search::{Engine, Limits};
use c4engine::selfplay::{
    play_match, play_match_parallel, MatchConfig, MatchResult, Sprt, SprtVerdict,
};

fn engines(geo: Geometry) -> Result<(Engine, Engine), String> {
    Ok((
        Engine::new(geo, EvalWeights::tuned(geo), 4),
        Engine::new(geo, EvalWeights::plain(), 4),
    ))
}

fn config(geo: Geometry, pairs: u32, threads: usize, sprt: Option<Sprt>) -> MatchConfig {
    MatchConfig {
        geo,
        rule: OpeningRule::Swap,
        timing: Limits::nodes(2000).into(),
        pairs,
        random_plies: 4,
        openings: vec![],
        seed: 11,
        threads,
        sprt,
    }
}

/// Every game, in order: who won it and how long it was.
fn run(cfg: &MatchConfig) -> (MatchResult, Option<SprtVerdict>, Vec<(u32, bool, u32)>) {
    let mut log = vec![];
    let out = play_match_parallel(
        cfg,
        || engines(cfg.geo),
        |n, rec, a_first| log.push((n, a_first, rec.plies)),
    )
    .unwrap();
    (out.result, out.verdict, log)
}

#[test]
fn a_match_plays_the_same_games_on_any_number_of_threads() {
    let geo = Geometry::new(6, 7).unwrap();
    let (one, _, log1) = run(&config(geo, 8, 1, None));
    let (three, _, log3) = run(&config(geo, 8, 3, None));
    assert_eq!(log1, log3);
    assert_eq!(one.pairs, three.pairs);
    assert_eq!(one.games(), 16);
    assert_eq!(
        (one.a_wins, one.b_wins, one.draws),
        (three.a_wins, three.b_wins, three.draws)
    );
    // And the same as the plain one-thread match.
    let (mut a, mut b) = engines(geo).unwrap();
    let serial = play_match(
        &mut a,
        &mut b,
        geo,
        OpeningRule::Swap,
        Limits::nodes(2000),
        8,
        4,
        11,
        |_, _, _| {},
    );
    assert_eq!(serial.pairs, one.pairs);
    assert_eq!(serial.total_plies, one.total_plies);
}

#[test]
fn sprt_stops_at_the_same_pair_on_any_number_of_threads() {
    let geo = Geometry::new(6, 7).unwrap();
    // Tuned weights against the plain baseline: a large gap, decided quickly.
    let sprt = Some(Sprt::new(0.0, 50.0));
    let (one, v1, log1) = run(&config(geo, 300, 1, sprt));
    let (four, v4, log4) = run(&config(geo, 300, 4, sprt));
    assert_eq!(v1, Some(SprtVerdict::H1));
    assert_eq!(v1, v4);
    assert_eq!(log1, log4);
    assert_eq!(one.pairs, four.pairs);
    assert!(
        one.games() < 600,
        "stopped early, after {} games",
        one.games()
    );
}

#[test]
fn sprt_bounds_and_verdicts() {
    let t = Sprt::new(0.0, 10.0);
    let (lo, hi) = t.bounds();
    assert!(
        (lo + 2.944).abs() < 0.01 && (hi - 2.944).abs() < 0.01,
        "{lo} {hi}"
    );
    let with_pairs = |pairs: [u32; 5]| MatchResult {
        pairs,
        ..Default::default()
    };
    // Too few pairs, or no spread at all: no information yet.
    assert_eq!(t.llr(&with_pairs([0, 0, 1, 0, 0])), 0.0);
    assert_eq!(t.llr(&with_pairs([0, 0, 40, 0, 0])), 0.0);
    // A wins far more pairs than it loses: H1.
    assert_eq!(t.verdict(&with_pairs([20, 0, 100, 0, 80])), SprtVerdict::H1);
    // Even over many pairs: H0 (A is not 10 Elo stronger).
    assert_eq!(
        t.verdict(&with_pairs([1500, 0, 2000, 0, 1500])),
        SprtVerdict::H0
    );
    // A short, even start: keep playing.
    assert_eq!(
        t.verdict(&with_pairs([3, 0, 4, 0, 3])),
        SprtVerdict::Continue
    );
    assert!(Sprt::parse("0,10").is_ok());
    assert!(Sprt::parse("10,0").is_err());
    assert!(Sprt::parse("10").is_err());
}

#[test]
fn pairs_are_counted_by_a_score() {
    let geo = Geometry::new(6, 7).unwrap();
    let (r, _, _) = run(&config(geo, 6, 2, None));
    assert_eq!(r.pairs.iter().sum::<u32>(), 6);
    let half_points: u32 = (0..5).map(|k| k as u32 * r.pairs[k]).sum();
    assert_eq!(half_points, 2 * r.a_wins + r.draws);
}
