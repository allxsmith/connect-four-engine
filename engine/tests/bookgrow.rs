//! Growing the book best-first: backed-up values, coverage and resuming.

use c4engine::board::{Board, Geometry};
use c4engine::book::{engine_score, Book};
use c4engine::bookgrow::{backed_up_book, book_children, grow, GrowConfig, Tree};
use c4engine::opening::OpeningRule;

fn cfg(geo: Geometry, budget: usize) -> GrowConfig {
    let mut c = GrowConfig::new(geo);
    c.depth = 4;
    c.threads = 2;
    c.batch = 4;
    c.budget = budget;
    c.hash_mb = 4;
    c.scale = 60.0;
    c
}

fn grown(geo: Geometry, budget: usize) -> Book {
    let mut state = Book::new();
    grow(&mut state, &cfg(geo, budget), &mut |_| {}, &mut |_| {});
    state
}

#[test]
fn every_position_up_to_ply_three_is_expanded() {
    let geo = Geometry::new(9, 9).unwrap();
    let state = grown(geo, 0);
    let tree = Tree::build(&state, &cfg(geo, 0));
    for (&ply, keys) in &tree.by_ply {
        for k in keys {
            let n = &tree.nodes[k];
            if ply < 3 && !book_children(&n.board).is_empty() {
                assert!(n.children.is_some(), "ply {ply} not expanded");
            }
        }
    }
    // Every swap opening (three discs) is in the book, so the first player
    // can choose one and the second player can decide.
    let book = backed_up_book(&state, &cfg(geo, 0));
    assert!(book.opening_plan(geo, OpeningRule::Swap).is_some());
    assert!(book.opening_plan(geo, OpeningRule::Pie).is_some());
}

#[test]
fn expanded_positions_take_the_best_child_value() {
    let geo = Geometry::new(9, 9).unwrap();
    let c = cfg(geo, 600);
    let state = grown(geo, 600);
    let tree = Tree::build(&state, &c);
    let book = backed_up_book(&state, &c);
    let mut deeper = 0;
    for n in tree.nodes.values() {
        let Some(children) = &n.children else {
            continue;
        };
        let best = children
            .iter()
            .map(|(_, ck)| -tree.nodes[ck].value)
            .max()
            .unwrap();
        assert_eq!(n.value, best);
        // The book plays the best child, and stores the backed-up value.
        let m = book.probe(&n.board).unwrap();
        let mut child = n.board;
        child.play(m.col);
        assert_eq!(-tree.node(&child).unwrap().value, n.value);
        assert_eq!(engine_score(m.score, n.board.plies()), n.value);
        if n.board.plies() >= 3 {
            deeper += 1;
        }
    }
    // Best-first expansion went past the swap decision.
    assert!(deeper > 0);
}

#[test]
fn a_stopped_build_resumes_to_the_same_book() {
    let geo = Geometry::new(8, 9).unwrap();
    let whole = grown(geo, 500);
    let mut state = Book::new();
    grow(&mut state, &cfg(geo, 380), &mut |_| {}, &mut |_| {});
    let resumed_budget = 500 - state.section(geo).unwrap().entries.len();
    grow(&mut state, &cfg(geo, resumed_budget), &mut |_| {}, &mut |_| {});
    assert_eq!(whole.to_bytes(), state.to_bytes());
}

#[test]
fn won_positions_are_not_expanded() {
    let geo = Geometry::new(9, 9).unwrap();
    // Red to move with three in a row on the bottom: the game is decided.
    let b = Board::from_moves(geo, &[3, 3, 4, 4, 5, 5]).unwrap();
    assert!(book_children(&b).is_empty());
}
