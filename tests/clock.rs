//! Tests for the time manager and clocked games.

use c4engine::board::{Board, Geometry};
use c4engine::clock::Clock;
use c4engine::opening::OpeningRule;
use c4engine::search::Engine;
use c4engine::selfplay::play_game;
use std::time::Duration;

#[test]
fn clocks_parse() {
    let c = Clock::parse("180+5").unwrap();
    assert_eq!(c.remaining, Duration::from_secs(180));
    assert_eq!(c.increment, Duration::from_secs(5));
    assert_eq!(Clock::parse("90").unwrap().increment, Duration::ZERO);
    assert_eq!(
        Clock::parse("0.5+0.25").unwrap().remaining,
        Duration::from_millis(500)
    );
    assert!(Clock::parse("fast").is_err());
    assert!(Clock::parse("-3").is_err());
}

#[test]
fn budgets_fit_inside_the_bank() {
    for geo in Geometry::bga_sizes() {
        let empty = Board::new(geo);
        for (bank, inc) in [
            (300.0, 0.0),
            (60.0, 2.0),
            (5.0, 0.0),
            (0.2, 0.0),
            (0.0, 1.0),
        ] {
            let c = Clock::new(Duration::from_secs_f64(bank), Duration::from_secs_f64(inc));
            let l = c.limits(&empty, Duration::from_millis(100));
            let (soft, hard) = (l.soft.unwrap(), l.time.unwrap());
            assert!(soft <= hard, "{geo} {bank}+{inc}");
            // Never more than the bank plus most of one increment.
            assert!(
                hard.as_secs_f64() <= (bank * 0.3 + inc * 0.9).max(0.01) + 1e-9,
                "{geo} {bank}+{inc}: {hard:?}"
            );
            assert!(hard >= Duration::from_millis(10));
        }
        // More time per move with more time in the bank.
        let small =
            Clock::new(Duration::from_secs(30), Duration::ZERO).limits(&empty, Duration::ZERO);
        let big =
            Clock::new(Duration::from_secs(300), Duration::ZERO).limits(&empty, Duration::ZERO);
        assert!(big.soft.unwrap() > small.soft.unwrap());
    }
}

#[test]
fn charging_adds_the_increment_and_reports_a_fallen_flag() {
    let mut c = Clock::new(Duration::from_secs(10), Duration::from_secs(2));
    assert!(c.charge(Duration::from_secs(3)));
    assert_eq!(c.remaining, Duration::from_secs(9));
    assert!(!c.charge(Duration::from_secs(20)));
    assert_eq!(c.remaining, Duration::ZERO);
}

#[test]
fn clocked_games_finish_without_losing_on_time() {
    let geo = Geometry::new(9, 9).unwrap();
    let clock = Clock::new(Duration::from_secs(3), Duration::from_millis(50));
    let mut a = Engine::with_defaults(geo);
    let mut b = Engine::with_defaults(geo);
    let rec = play_game([&mut a, &mut b], geo, OpeningRule::Swap, clock, &[]);
    assert_eq!(rec.flagged, None);
    // Each side stays within its bank plus increments.
    let moves = rec.plies as f64 / 2.0 + 2.0;
    for used in rec.time_used {
        assert!(used.as_secs_f64() < 3.0 + 0.05 * moves, "{used:?}");
    }
}
