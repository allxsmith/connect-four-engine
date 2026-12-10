//! Search options: `classic` must reproduce the search as it was before the
//! options existed (issue #22), node for node, so matches against it measure
//! exactly what a change adds.

use c4engine::board::{Board, Geometry};
use c4engine::eval::EvalWeights;
use c4engine::search::{Engine, Limits, SearchOptions};

/// Positions on every BGA size, searched to a fixed depth.
fn cases() -> Vec<(&'static str, Vec<usize>, u32)> {
    vec![
        ("6x7", vec![3, 3, 2], 12),
        ("8x9", vec![4, 4, 3, 5], 10),
        ("9x8", vec![3, 4], 10),
        ("9x9", vec![4, 4, 5, 3, 4, 3], 11),
        ("10x10", vec![4, 5, 5, 4], 10),
    ]
}

/// Best move, score and nodes of two searches in a row on one engine, so the
/// second starts from what the first left in the hash and history tables.
type TwoSearches = (usize, i32, u64, usize, i32, u64);

fn run(opts: SearchOptions) -> Vec<TwoSearches> {
    cases()
        .into_iter()
        .map(|(size, moves, depth)| {
            let geo = Geometry::parse(size).unwrap();
            let b = Board::from_moves(geo, &moves).unwrap();
            let mut e = Engine::with_defaults(geo);
            e.set_options(opts);
            let first = e.search(&b, Limits::depth(depth));
            let mut next = b;
            next.play(first.best_move.unwrap());
            let second = e.search(&next, Limits::depth(depth));
            (
                first.best_move.unwrap(),
                first.score,
                first.nodes,
                second.best_move.unwrap(),
                second.score,
                second.nodes,
            )
        })
        .collect()
}

#[test]
fn classic_matches_the_search_before_options() {
    // Measured on main at abfe20e, before search options existed.
    let before: Vec<TwoSearches> = vec![
        (4, 275, 110_302, 4, -313, 170_984),
        (5, -4, 205_715, 4, 171, 64_233),
        (3, 240, 125_256, 3, -282, 76_000),
        (5, 123, 150_249, 5, -48, 72_329),
        (5, 187, 138_047, 5, -84, 73_957),
    ];
    assert_eq!(run(SearchOptions::classic()), before);
}

#[test]
fn option_specs_parse() {
    assert_eq!(
        SearchOptions::parse("classic").unwrap(),
        SearchOptions::classic()
    );
    assert_eq!(
        SearchOptions::parse("default").unwrap(),
        SearchOptions::default()
    );
    // The default search is classic plus late move reductions, the endgame
    // solver, aspiration windows and playing forced moves at once.
    assert_eq!(
        SearchOptions::parse("classic,lmr=on,endgame=auto,aspiration=50,forced=on").unwrap(),
        SearchOptions::default()
    );
    assert_eq!(
        SearchOptions::parse("default,lmr=off,endgame=off,aspiration=0,forced=off").unwrap(),
        SearchOptions::classic()
    );
    let custom = SearchOptions::parse("default,lmr-moves=5,aspiration=40,killers=on").unwrap();
    assert_eq!(
        (custom.lmr_moves, custom.aspiration, custom.killers),
        (5, 40, true)
    );
    assert!(SearchOptions::parse("fast").is_err());
    assert!(SearchOptions::parse("default,nope=on").is_err());
    let round = SearchOptions::default().to_string();
    assert_eq!(
        SearchOptions::parse(&round).unwrap(),
        SearchOptions::default()
    );
}

#[test]
fn threads_option_parses_and_searches() {
    let o = SearchOptions::parse("default,threads=3").unwrap();
    assert_eq!(o.threads, 3);
    assert_eq!(SearchOptions::parse(&o.to_string()).unwrap(), o);
    assert_eq!(SearchOptions::default().threads, 1);
    // Several threads still find a forced win and play legal moves, search
    // after search, and the table stays shared with the helpers.
    let geo = Geometry::parse("9x9").unwrap();
    let mut e = Engine::new(geo, EvalWeights::tuned(geo), 16);
    e.set_options(o);
    let win = Board::from_moves(geo, &[3, 0, 4, 0, 5]).unwrap();
    let mut b = win;
    b.play(8);
    let info = e.search(&b, Limits::depth(8));
    assert!(info.score > 900_000, "a three in a row on an open row wins");
    for moves in [vec![], vec![4, 4, 3], vec![4, 3, 5, 4, 4]] {
        let b = Board::from_moves(geo, &moves).unwrap();
        let info = e.search(&b, Limits::nodes(200_000));
        assert!(b.can_play(info.best_move.unwrap()));
        assert!(info.depth >= 4);
    }
}
