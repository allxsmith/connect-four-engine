//! Growing the book best-first: backed-up values, coverage, resuming and
//! the same book on any number of threads.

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

fn grown_with(c: &GrowConfig) -> Book {
    let mut state = Book::new();
    grow(&mut state, &mut vec![], c, &mut |_, _| {}, &mut |_| {});
    state
}

fn grown(geo: Geometry, budget: usize) -> Book {
    grown_with(&cfg(geo, budget))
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
    let mut pending = vec![];
    // Stopped twice, with batches in flight each time.
    for budget in [380, 440, 500] {
        let done = state.section(geo).map_or(0, |s| s.entries.len());
        grow(
            &mut state,
            &mut pending,
            &cfg(geo, budget - done),
            &mut |_, _| {},
            &mut |_| {},
        );
        if budget < 500 {
            assert!(!pending.is_empty(), "stopped with nothing in flight");
        }
    }
    assert_eq!(whole.to_bytes(), state.to_bytes());
}

#[test]
fn the_same_book_on_any_number_of_threads() {
    let geo = Geometry::new(9, 9).unwrap();
    for share in [true, false] {
        let mut books = vec![];
        for threads in [1, 3] {
            let mut c = cfg(geo, 450);
            c.threads = threads;
            c.share_hash = share;
            books.push(grown_with(&c).to_bytes());
        }
        assert_eq!(books[0], books[1], "share_hash {share}");
    }
}

#[test]
fn won_positions_are_not_expanded() {
    let geo = Geometry::new(9, 9).unwrap();
    // Red to move with three in a row on the bottom: the game is decided.
    let b = Board::from_moves(geo, &[3, 3, 4, 4, 5, 5]).unwrap();
    assert!(book_children(&b).is_empty());
}

#[test]
fn grows_with_the_network_by_default() {
    use c4engine::search::EvalKind;
    let geo = Geometry::new(9, 9).unwrap();
    let net = cfg(geo, 0);
    assert!(matches!(net.eval, EvalKind::Net));
    let mut classic = cfg(geo, 0);
    classic.eval = EvalKind::Classic;
    // The two evaluations score the opening positions differently.
    assert_ne!(grown_with(&net).to_bytes(), grown_with(&classic).to_bytes());
}
