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

mod smart_time {
    use c4engine::board::Geometry;
    use c4engine::clock::{Clock, MoveTimer};
    use c4engine::opening::OpeningRule;
    use c4engine::search::{Engine, SearchOptions};
    use c4engine::selfplay::play_game;
    use std::time::Duration;

    fn ms(x: u64) -> Duration {
        Duration::from_millis(x)
    }

    /// Iterations finishing at 1, 2, 4, ... ms; returns the depth at which the
    /// timer stops, with the best move from `best(depth)`.
    fn stop_depth(t: &mut MoveTimer, best: impl Fn(u32) -> usize, score: i32) -> u32 {
        for depth in 1..40 {
            let elapsed = ms(1 << (depth - 1));
            if !t.keep_going(depth, best(depth), score, elapsed, 7) {
                return depth;
            }
        }
        40
    }

    #[test]
    fn an_unsettled_move_gets_more_time_than_a_settled_one() {
        let soft = ms(2000);
        let hard = Some(ms(20_000));
        let mut settled = MoveTimer::new(soft, hard, 60, None);
        let mut unsettled = MoveTimer::new(soft, hard, 60, None);
        let a = stop_depth(&mut settled, |_| 3, 0);
        let b = stop_depth(&mut unsettled, |d| (d % 2) as usize, 0);
        assert!(b > a, "unsettled {b} vs settled {a}");
    }

    #[test]
    fn a_falling_score_gets_more_time() {
        let t = MoveTimer::new(ms(1000), None, 60, Some(100));
        assert!(t.factor(-200) > t.factor(100));
        assert!(t.factor(400) < 1.0);
        assert!(t.factor(-100_000) <= 2.5);
    }

    #[test]
    fn no_iteration_starts_that_the_hard_limit_would_cut() {
        // Soft limit far away, hard limit close: stop once the next iteration
        // (about twice the last) would not fit.
        let mut t = MoveTimer::new(ms(100_000), Some(ms(100)), 60, None);
        let d = stop_depth(&mut t, |_| 0, 0);
        assert!((1u64 << (d - 1)) * 3 < 100 * 2, "stopped at depth {d}");
        assert!(d >= 5, "stopped too early at depth {d}");
    }

    #[test]
    fn a_single_legal_move_is_played_after_a_short_search() {
        let mut t = MoveTimer::new(ms(100_000), None, 60, None);
        let mut depth = 1;
        while t.keep_going(depth, 2, 0, ms(depth as u64), 1) {
            depth += 1;
        }
        assert_eq!(depth, 8);
    }

    #[test]
    fn the_option_parses_and_prints() {
        let o = SearchOptions::parse("default,tm=on,tm-base=75").unwrap();
        assert!(o.time_manager);
        assert_eq!(o.tm_base, 75);
        assert_eq!(SearchOptions::parse(&o.to_string()).unwrap(), o);
        assert!(SearchOptions::parse("default,tm=maybe").is_err());
    }

    #[test]
    fn clocked_games_with_smart_time_finish_without_losing_on_time() {
        let geo = Geometry::new(10, 10).unwrap();
        let clock = Clock::new(Duration::from_secs(3), Duration::from_millis(50));
        let opts = SearchOptions::parse("default,tm=on").unwrap();
        let mut a = Engine::with_defaults(geo);
        let mut b = Engine::with_defaults(geo);
        a.set_options(opts);
        b.set_options(opts);
        let rec = play_game([&mut a, &mut b], geo, OpeningRule::Swap, clock, &[]);
        assert_eq!(rec.flagged, None);
    }
}
