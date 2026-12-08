//! The endgame solver in play (issue #26): late 9x9 and 10x10 positions from
//! self-play with results the solver proved, where the search alone (100,000
//! nodes, before the solver existed) played a move that threw the result
//! away. With the solver on, the engine must keep it.

use c4engine::board::{parse_moves, Board, Geometry};
use c4engine::search::{Engine, Limits, SearchOptions, ENDGAME_AUTO};
use c4engine::solver::Wdl;
use std::time::{Duration, Instant};

/// (size, moves so far, proven result for the side to move, moves that keep it)
const CASES: [(&str, &str, Wdl, &[usize]); 4] = [
    (
        "9x9",
        "7,9,1,4,9,7,4,4,4,7,7,8,7,7,8,8,6,6,6,8,5,8,8,6,6,4,4,4,3,7,3,7,7,3,4,8,8,1,5,1,3,8,3,3,3",
        Wdl::Draw,
        &[4, 6, 1],
    ),
    (
        "9x9",
        "8,3,9,9,1,4,5,5,4,4,6,7,4,5,5,7,8,7,7,5,3,5,3,5,5,6,6,6,3,3,6,7,7,3,1,4,4",
        Wdl::Win,
        &[5, 6, 3, 7, 1, 9],
    ),
    (
        "10x10",
        "2,8,5,10,4,3,7,6,5,4,5,5,6,6,7,8,7,7,6,6,5,5,8,8,7,7,4,4,6,6,6,1,1,6,6,1,10,10,10,10,2,2,2,2,2,10,2,2,1,1,1,1,1,1,10,10,10,1,10,9",
        Wdl::Win,
        &[5],
    ),
    (
        "10x10",
        "2,8,5,10,4,3,7,6,5,4,5,5,6,6,7,8,7,7,6,6,5,5,8,8,7,7,4,4,6,6,6,1,1,6,6,1,10,10,10,10,2,2,2,2,2,10,2,2,1,1,1,1,1,1,10,10",
        Wdl::Win,
        &[5],
    ),
];

fn board(size: &str, moves: &str) -> Board {
    let geo = Geometry::parse(size).unwrap();
    Board::from_moves(geo, &parse_moves(moves).unwrap()).unwrap()
}

fn with_solver(geo: Geometry, endgame: u32) -> Engine {
    let mut e = Engine::with_defaults(geo);
    e.set_options(SearchOptions {
        endgame,
        ..SearchOptions::default()
    });
    e
}

#[test]
fn the_solver_keeps_proven_results() {
    for (size, moves, value, keep) in CASES {
        let b = board(size, moves);
        let mut e = with_solver(b.geometry(), 60);
        let info = e.search(&b, Limits::nodes(8_000_000));
        assert_eq!(info.proven, Some(value), "{size} {moves}");
        let m = info.best_move.unwrap() + 1;
        assert!(
            keep.contains(&m),
            "{size} {moves}: played {m}, keeps are {keep:?}"
        );
    }
}

#[test]
fn the_solver_stays_off_above_its_threshold_and_when_off() {
    let (size, moves, _, _) = CASES[0];
    let b = board(size, moves);
    let empties = b.geometry().cells() as u32 - b.plies();
    for endgame in [0, empties - 1] {
        let mut e = with_solver(b.geometry(), endgame);
        assert_eq!(e.search(&b, Limits::nodes(50_000)).proven, None);
    }
    let mut e = with_solver(b.geometry(), ENDGAME_AUTO);
    assert_eq!(
        e.search(&b, Limits::nodes(2_000_000)).proven,
        Some(Wdl::Draw)
    );
}

#[test]
fn a_budget_too_small_falls_back_to_the_search() {
    let (size, moves, _, _) = CASES[1];
    let b = board(size, moves);
    let mut e = with_solver(b.geometry(), 60);
    let info = e.search(&b, Limits::nodes(20_000));
    assert_eq!(info.proven, None);
    assert!(info.best_move.is_some());
}

#[test]
fn a_solver_that_gives_up_still_leaves_the_move_on_time() {
    // Too many empty cells to prove in half the budget: the solver gives up
    // and the search must finish inside what is left of the hard limit,
    // not start its own clock afresh.
    let b = board("9x9", "8,3,9,9,1,4,5,5,4,4,6,7,4,5,5,7,8,7,7,5,3,5");
    let mut e = with_solver(b.geometry(), 70);
    let hard = Duration::from_millis(1000);
    let start = Instant::now();
    let info = e.search(
        &b,
        Limits {
            time: Some(hard),
            soft: Some(hard),
            ..Limits::default()
        },
    );
    let took = start.elapsed();
    assert_eq!(info.proven, None);
    assert!(info.best_move.is_some());
    assert!(
        took < hard + Duration::from_millis(150),
        "took {took:?} on a {hard:?} limit"
    );
}

#[test]
fn endgame_option_parses() {
    let o = SearchOptions::parse("default,endgame=auto").unwrap();
    assert_eq!(o.endgame, ENDGAME_AUTO);
    assert_eq!(SearchOptions::parse(&o.to_string()).unwrap(), o);
    assert_eq!(
        SearchOptions::parse("default,endgame=30").unwrap().endgame,
        30
    );
    assert_eq!(
        SearchOptions::parse("default,endgame=off").unwrap().endgame,
        0
    );
    assert_eq!(SearchOptions::classic().endgame, 0);
    assert_eq!(SearchOptions::default().endgame, ENDGAME_AUTO);
}
