//! The swap table: measured pie and swap results deciding the colour switch
//! and the first player's opening.

use c4engine::board::{Board, Geometry};
use c4engine::book::{Book, BookScore};
use c4engine::opening::{choose_action, Action, Game, OpeningRule};
use c4engine::search::{Engine, Limits};
use c4engine::selfplay::play_game;
use c4engine::swaptable::{decision_positions, Calibration, Measured, SwapTable};
use std::sync::Arc;

fn engine_with(geo: Geometry, book: Option<Book>, table: SwapTable) -> Engine {
    let mut e = Engine::with_defaults(geo);
    e.set_book(book.map(Arc::new));
    e.set_swap_table(Some(Arc::new(table)));
    e
}

fn pie_game(geo: Geometry, col: usize) -> Game {
    let mut g = Game::new(geo, OpeningRule::Pie);
    g.apply(Action::Drop(col)).unwrap();
    assert!(g.decision_pending());
    g
}

#[test]
fn measured_results_overrule_the_book_score() {
    let geo = Geometry::new(9, 9).unwrap();
    let pos = Board::from_moves(geo, &[4]).unwrap();
    // The book says Yellow is worse off (-30 for Yellow), which alone would
    // mean switching; but Red scored only 30% in the measured games.
    let mut book = Book::new();
    book.insert(&pos, 4, BookScore::Eval(-30), 15, true);
    let mut table = SwapTable::new();
    table
        .add_position(
            geo,
            &[4],
            Measured {
                games: 100,
                red_half_points: 60,
                our_half_points: 100,
            },
        )
        .unwrap();
    let mut e = engine_with(geo, Some(book.clone()), table);
    let c = choose_action(&mut e, &pie_game(geo, 4), Limits::depth(4));
    assert_eq!(c.action, Action::Keep, "{}", c.note);
    assert!(c.note.contains("swap table"), "{}", c.note);

    // And the other way round: Red scored 70%, so switch to Red.
    let mut table = SwapTable::new();
    table
        .add_position(
            geo,
            &[4],
            Measured {
                games: 100,
                red_half_points: 140,
                our_half_points: 100,
            },
        )
        .unwrap();
    let mut book = Book::new();
    book.insert(&pos, 4, BookScore::Eval(30), 15, true);
    let mut e = engine_with(geo, Some(book), table);
    let c = choose_action(&mut e, &pie_game(geo, 4), Limits::depth(4));
    assert_eq!(c.action, Action::Swap, "{}", c.note);
}

#[test]
fn a_proven_book_result_beats_the_table() {
    let geo = Geometry::new(9, 9).unwrap();
    let pos = Board::from_moves(geo, &[4]).unwrap();
    let mut book = Book::new();
    // Proven: Yellow (to move) wins, so the second player keeps Yellow.
    book.insert(&pos, 4, BookScore::Win(Some(30)), 127, true);
    let mut table = SwapTable::new();
    table
        .add_position(
            geo,
            &[4],
            Measured {
                games: 100,
                red_half_points: 190,
                our_half_points: 100,
            },
        )
        .unwrap();
    let mut e = engine_with(geo, Some(book), table);
    let c = choose_action(&mut e, &pie_game(geo, 4), Limits::depth(4));
    assert_eq!(c.action, Action::Keep, "{}", c.note);
}

#[test]
fn calibration_moves_the_switch_point() {
    let geo = Geometry::new(9, 9).unwrap();
    let pos = Board::from_moves(geo, &[4]).unwrap();
    // Book: +20 for Yellow (-20 for Red), which alone means keeping Yellow.
    let mut book = Book::new();
    book.insert(&pos, 4, BookScore::Eval(20), 15, true);
    // A fit that says the game is even at -50 for Red: at -20 Red is ahead.
    let mut table = SwapTable::new();
    table.set_calibration(
        geo,
        OpeningRule::Pie,
        Calibration {
            a: 0.5,
            b: 0.01,
            weight: 20.0,
        },
    );
    let mut e = engine_with(geo, Some(book.clone()), table);
    let c = choose_action(&mut e, &pie_game(geo, 4), Limits::depth(4));
    assert_eq!(c.action, Action::Swap, "{}", c.note);
    // Without a table the book's sign decides.
    let mut e = Engine::with_defaults(geo);
    e.set_book(Some(Arc::new(book)));
    let c = choose_action(&mut e, &pie_game(geo, 4), Limits::depth(4));
    assert_eq!(c.action, Action::Keep, "{}", c.note);
}

#[test]
fn the_first_player_opens_with_the_tables_opening() {
    let geo = Geometry::new(9, 9).unwrap();
    let mut table = SwapTable::new();
    table.set_opening(geo, OpeningRule::Swap, vec![1, 7, 2]);
    let mut e = engine_with(geo, Some((*Book::builtin()).clone()), table);
    let mut g = Game::new(geo, OpeningRule::Swap);
    for want in [1, 7, 2] {
        let c = choose_action(&mut e, &g, Limits::depth(4));
        assert_eq!(c.action, Action::Drop(want), "{}", c.note);
        g.apply(c.action).unwrap();
    }
    assert!(g.decision_pending());
    // From the mirror image of the first disc it plays the mirrored plan.
    let mut g = Game::new(geo, OpeningRule::Swap);
    g.apply(Action::Drop(7)).unwrap();
    let c = choose_action(&mut e, &g, Limits::depth(4));
    assert_eq!(c.action, Action::Drop(1), "{}", c.note);
    // Off the plan (a first disc it would not play), it falls back.
    let mut g = Game::new(geo, OpeningRule::Swap);
    g.apply(Action::Drop(4)).unwrap();
    let c = choose_action(&mut e, &g, Limits::depth(4));
    assert!(!c.note.contains("swap table"), "{}", c.note);
}

#[test]
fn the_table_stands_aside_when_the_book_changed() {
    let geo = Geometry::new(9, 9).unwrap();
    let pos = Board::from_moves(geo, &[4]).unwrap();
    let measured = Measured {
        games: 100,
        red_half_points: 60,
        our_half_points: 100,
    };
    let mut book = Book::new();
    book.insert(&pos, 4, BookScore::Eval(-30), 15, true);
    let mut table = SwapTable::new();
    table.add_position(geo, &[4], measured).unwrap();
    table.set_book(geo, OpeningRule::Pie, &book);
    // The fingerprint survives a save and load.
    let table = SwapTable::parse(&table.to_text()).unwrap();
    assert!(table.applies(Some(&book), geo, OpeningRule::Pie));
    assert!(!table.applies(None, geo, OpeningRule::Pie));
    // Another size and rule recorded no book, so the table speaks there.
    assert!(table.applies(None, geo, OpeningRule::Swap));

    // With the book it was measured with, the table keeps Yellow.
    let mut e = engine_with(geo, Some(book.clone()), table.clone());
    let c = choose_action(&mut e, &pie_game(geo, 4), Limits::depth(4));
    assert_eq!(c.action, Action::Keep, "{}", c.note);
    assert!(c.note.contains("swap table"), "{}", c.note);

    // The book changed since: the table stands aside and the book's score
    // (Yellow worse off) decides, so the engine switches.
    let mut changed = Book::new();
    changed.insert(&pos, 4, BookScore::Eval(-31), 15, true);
    assert!(!table.applies(Some(&changed), geo, OpeningRule::Pie));
    let mut e = engine_with(geo, Some(changed), table);
    let c = choose_action(&mut e, &pie_game(geo, 4), Limits::depth(4));
    assert_eq!(c.action, Action::Swap, "{}", c.note);
    assert!(!c.note.contains("swap table"), "{}", c.note);
}

#[test]
fn built_in_table_covers_every_size_and_rule() {
    let t = SwapTable::builtin();
    let book = Book::builtin();
    for geo in Geometry::bga_sizes() {
        for rule in [OpeningRule::Pie, OpeningRule::Swap] {
            let size = (geo.rows, geo.cols);
            // 10x10 has no table: with the regrown book, the table's
            // decisions did worse than the book's against a bookless engine,
            // so the book decides there.
            if size == (10, 10) {
                assert!(t.positions_of(geo, rule).is_empty(), "{geo} {rule}");
                assert!(t.opening(geo, rule).is_none(), "{geo} {rule}");
                continue;
            }
            // The table was measured with the built-in book.
            assert!(t.applies(Some(&book), geo, rule), "{geo} {rule}");
            // An opening of its own, or the book's: where the book proves a
            // draw (6x7 swap), or where the table's opening did worse than
            // the book's in matches (8x9, 9x8, 9x9 swap).
            if let Some(o) = t.opening(geo, rule) {
                assert_eq!(o.len() as u32, rule.opening_drops());
                Board::from_moves(geo, o).unwrap();
            } else {
                let draw = decision_positions(geo, rule)
                    .iter()
                    .any(|(_, b)| book.probe(b).is_some_and(|m| m.score == BookScore::Draw));
                let book_won =
                    geo.rows + geo.cols == 17 || (size == (9, 9) && rule == OpeningRule::Swap);
                assert!(draw || book_won, "{geo} {rule}: no opening in the table");
            }
            // Every unproven decision position has a calibrated answer.
            for (m, b) in decision_positions(geo, rule) {
                let Some(bm) = book.probe(&b) else { continue };
                if bm.score.is_proven() {
                    continue;
                }
                let red = c4engine::swaptable::red_eval_of_book(bm.score, b.plies());
                assert!(t.red_score(&b, Some(red)).is_some(), "{geo} {rule} {m:?}");
            }
        }
    }
}

#[test]
fn full_games_with_the_table_finish() {
    for geo in [Geometry::classic(), Geometry::new(9, 9).unwrap()] {
        for rule in [OpeningRule::Pie, OpeningRule::Swap] {
            let mut a = Engine::with_defaults(geo);
            a.set_book(Some(Book::builtin()));
            a.set_swap_table(Some(SwapTable::builtin()));
            let mut b = Engine::with_defaults(geo);
            let rec = play_game([&mut a, &mut b], geo, rule, Limits::depth(3), &[]);
            assert!(rec.plies > 0);
            let rec = play_game([&mut b, &mut a], geo, rule, Limits::depth(3), &[]);
            assert!(rec.plies > 0);
        }
    }
}
