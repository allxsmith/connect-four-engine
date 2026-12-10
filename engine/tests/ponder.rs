//! Thinking on the opponent's time (pondering).

use c4engine::board::parse_moves;
use c4engine::opening::{Game, OpeningRule};
use c4engine::search::{Engine, Limits, PonderMode};
use c4engine::selfplay::{play_game, Timing};
use c4engine::{Board, EvalWeights, Geometry};
use std::time::Duration;

fn board(geo: Geometry, moves: &str) -> Board {
    let mut b = Board::new(geo);
    for c in parse_moves(moves).unwrap() {
        b.play(c);
    }
    b
}

fn engine(geo: Geometry) -> Engine {
    Engine::new(geo, EvalWeights::tuned(geo), 16)
}

#[test]
fn modes_parse_and_print() {
    for (s, m) in [
        ("off", PonderMode::Off),
        ("on", PonderMode::On),
        ("predict", PonderMode::Predict),
        ("wide", PonderMode::Wide),
    ] {
        assert_eq!(PonderMode::parse(s), Ok(m));
        assert_eq!(m.to_string(), s);
    }
    assert!(PonderMode::parse("maybe").is_err());
    assert_eq!(PonderMode::default(), PonderMode::Off);
}

#[test]
fn off_by_default_and_when_off_nothing_runs() {
    let geo = Geometry::new(9, 9).unwrap();
    let mut e = engine(geo);
    assert_eq!(e.ponder_mode(), PonderMode::Off);
    let b = board(geo, "5,4,5");
    e.ponder_start(&b);
    assert!(!e.is_pondering());
    assert!(e.ponder_stop().is_none());
    assert!(e.ponder_slice(&b, Limits::seconds(0.01)).is_none());
}

#[test]
fn pondering_makes_the_next_search_deeper() {
    let geo = Geometry::new(9, 9).unwrap();
    // Red has played; Yellow (the opponent) is to move. Yellow's expected
    // reply must leave Red more than one safe move, or Red's search is a
    // short forced-move search either way.
    let opp = board(geo, "5,5,4,6,3");
    let budget = Limits::nodes(20_000);

    let mut p = engine(geo);
    p.set_ponder(PonderMode::On);
    p.ponder_start(&opp);
    assert!(p.is_pondering());
    std::thread::sleep(Duration::from_millis(300));
    let info = p.ponder_stop().expect("a ponder search ran");
    assert!(info.depth >= 6, "pondered only to depth {}", info.depth);
    assert!(!p.is_pondering());
    // The opponent plays the reply the ponder search expected.
    let mut reply = opp;
    reply.play(info.best_move.unwrap());
    let warm = p.search(&reply, budget);
    let cold = engine(geo).search(&reply, budget);
    assert!(
        warm.depth >= cold.depth + 2,
        "after pondering depth {}, without {}",
        warm.depth,
        cold.depth
    );
    assert_eq!(p.ponder_stats().ponders, 1);
    assert!(p.ponder_stats().nodes > 0);
}

#[test]
fn wide_covers_the_best_few_replies() {
    let geo = Geometry::new(9, 9).unwrap();
    let opp = board(geo, "5,4,5,4,6,6,3");
    let mut p = engine(geo);
    p.set_ponder(PonderMode::Wide);
    p.ponder_start(&opp);
    std::thread::sleep(Duration::from_millis(300));
    p.ponder_stop().expect("a ponder search ran");
    // Whichever reply comes, the search counts a hit or a miss.
    let mut reply = opp;
    reply.play(3);
    p.search(&reply, Limits::depth(4));
    let s = p.ponder_stats();
    assert_eq!(s.hits + s.misses, 1);
    assert_eq!(s.ponders, 1);
}

#[test]
fn a_search_stops_the_ponder_and_clear_and_drop_do_too() {
    let geo = Geometry::new(10, 10).unwrap();
    let opp = board(geo, "6,5,6");
    let mut e = engine(geo);
    e.set_ponder(PonderMode::On);
    e.ponder_start(&opp);
    let mut b = opp;
    b.play(4);
    let info = e.search(&b, Limits::seconds(0.05));
    assert!(!e.is_pondering());
    assert!(info.best_move.is_some());
    e.ponder_start(&b);
    e.clear();
    assert!(!e.is_pondering());
    assert_eq!(e.ponder_stats().ponders, 0, "clear resets the counts");
    e.ponder_start(&b);
    drop(e); // must not hang or leave a thread searching for ever
}

#[test]
fn predict_counts_hits_and_misses() {
    let geo = Geometry::new(6, 7).unwrap();
    let opp = board(geo, "4,4,3");
    let mut e = engine(geo);
    e.set_ponder(PonderMode::Predict);
    // A search of the opponent's position leaves its best reply in the table.
    let expected = e.search(&opp, Limits::depth(8)).best_move.unwrap();
    e.ponder_start(&opp);
    std::thread::sleep(Duration::from_millis(30));
    let mut hit = opp;
    hit.play(expected);
    e.search(&hit, Limits::depth(4));
    assert_eq!(e.ponder_stats().hits, 1);
    e.ponder_start(&opp);
    let other = (0..7).find(|&c| c != expected).unwrap();
    let mut miss = opp;
    miss.play(other);
    e.search(&miss, Limits::depth(4));
    assert_eq!(e.ponder_stats().misses, 1);
}

#[test]
fn slices_on_one_position_continue_each_other() {
    let geo = Geometry::new(9, 9).unwrap();
    let opp = board(geo, "5,4,5,4,6,6,3");
    let mut e = engine(geo);
    e.set_ponder(PonderMode::On);
    let mut last = 0;
    for _ in 0..6 {
        let info = e.ponder_slice(&opp, Limits::seconds(0.03)).unwrap();
        assert!(
            info.depth >= last,
            "slice went from {last} to {}",
            info.depth
        );
        last = info.depth;
    }
    assert!(last >= 8, "six slices reached only depth {last}");
    assert_eq!(e.ponder_stats().ponders, 1, "one position, one ponder");
    // A game that is over has nothing to ponder.
    let over = board(Geometry::classic(), "1,2,1,2,1,2,1");
    assert!(e.ponder_slice(&over, Limits::seconds(0.01)).is_none());
}

#[test]
fn only_timed_games_ponder() {
    assert!(Timing::from(Limits::seconds(0.1)).is_timed());
    assert!(!Timing::from(Limits::nodes(1000)).is_timed());
    assert!(!Timing::from(Limits::depth(6)).is_timed());
    let clock = c4engine::clock::Clock::parse("5+0.1").unwrap();
    assert!(Timing::from(clock).is_timed());
}

#[test]
fn a_timed_game_with_pondering_plays_to_the_end() {
    let geo = Geometry::new(9, 9).unwrap();
    let mut a = engine(geo);
    let mut b = engine(geo);
    a.set_ponder(PonderMode::On);
    b.set_ponder(PonderMode::Predict);
    let rec = play_game(
        [&mut a, &mut b],
        geo,
        OpeningRule::Swap,
        Limits::seconds(0.02),
        &[4, 3],
    );
    let mut g = Game::new(geo, OpeningRule::Swap);
    for x in &rec.actions {
        g.apply(*x).expect("legal");
    }
    assert!(g.outcome().is_some());
    assert!(!a.is_pondering() && !b.is_pondering());
    assert!(a.ponder_stats().ponders + b.ponder_stats().ponders > 0);
}
