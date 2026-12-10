use c4engine::board::{parse_moves, Board, Color, Geometry};
use c4engine::opening::{
    balanced_opening, choose_action, decide_swap, Action, Game, OpeningRule, Outcome, Seat,
};
use c4engine::search::{Engine, Limits, MATE};
use c4engine::selfplay::{play_game, Rng};
use std::collections::HashMap;

// ---------------------------------------------------------------------------
// A deliberately simple array board, used as the reference for the bitboards.
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct Naive {
    rows: usize,
    cols: usize,
    cells: Vec<Option<Color>>, // row-major, row 0 at the bottom
    plies: usize,
}

impl Naive {
    fn new(g: Geometry) -> Naive {
        Naive {
            rows: g.rows,
            cols: g.cols,
            cells: vec![None; g.rows * g.cols],
            plies: 0,
        }
    }
    fn at(&self, r: usize, c: usize) -> Option<Color> {
        self.cells[r * self.cols + c]
    }
    fn height(&self, c: usize) -> usize {
        (0..self.rows)
            .take_while(|&r| self.at(r, c).is_some())
            .count()
    }
    fn legal(&self) -> Vec<usize> {
        (0..self.cols)
            .filter(|&c| self.height(c) < self.rows)
            .collect()
    }
    fn side(&self) -> Color {
        if self.plies.is_multiple_of(2) {
            Color::Red
        } else {
            Color::Yellow
        }
    }
    fn play(&mut self, c: usize) {
        let h = self.height(c);
        let s = self.side();
        self.cells[h * self.cols + c] = Some(s);
        self.plies += 1;
    }
    fn four_through(&self, r: usize, c: usize, who: Color) -> bool {
        for (dr, dc) in [(0i32, 1i32), (1, 0), (1, 1), (1, -1)] {
            let mut n = 1;
            for sign in [-1i32, 1] {
                let (mut rr, mut cc) = (r as i32 + dr * sign, c as i32 + dc * sign);
                while rr >= 0
                    && cc >= 0
                    && (rr as usize) < self.rows
                    && (cc as usize) < self.cols
                    && self.at(rr as usize, cc as usize) == Some(who)
                {
                    n += 1;
                    rr += dr * sign;
                    cc += dc * sign;
                }
            }
            if n >= 4 {
                return true;
            }
        }
        false
    }
    fn won(&self, who: Color) -> bool {
        (0..self.rows).any(|r| {
            (0..self.cols).any(|c| self.at(r, c) == Some(who) && self.four_through(r, c, who))
        })
    }
    /// Empty cells that would complete four for `who`.
    fn threat_cells(&self, who: Color) -> Vec<(usize, usize)> {
        let mut v = vec![];
        for r in 0..self.rows {
            for c in 0..self.cols {
                if self.at(r, c).is_none() && self.four_through(r, c, who) {
                    v.push((r, c));
                }
            }
        }
        v
    }
    fn full(&self) -> bool {
        self.plies == self.rows * self.cols
    }
}

/// Exact value by plain minimax with memo: same scale as the engine
/// (a win on ply k scores MATE - k from the winner's side).
fn naive_value(b: &Naive, memo: &mut HashMap<Vec<Option<Color>>, i32>) -> i32 {
    if let Some(&v) = memo.get(&b.cells) {
        return v;
    }
    if b.full() {
        return 0;
    }
    let me = b.side();
    let mut best = i32::MIN;
    for c in b.legal() {
        let mut nb = b.clone();
        nb.play(c);
        let s = if nb.won(me) {
            MATE - nb.plies as i32
        } else if nb.full() {
            0
        } else {
            -naive_value(&nb, memo)
        };
        best = best.max(s);
    }
    memo.insert(b.cells.clone(), best);
    best
}

fn all_test_sizes() -> Vec<Geometry> {
    let mut v = Geometry::bga_sizes().to_vec();
    v.push(Geometry::new(4, 4).unwrap());
    v.push(Geometry::new(5, 6).unwrap());
    v.push(Geometry::new(10, 7).unwrap());
    v.push(Geometry::new(7, 10).unwrap());
    v
}

// ---------------------------------------------------------------------------
// Board and move generation
// ---------------------------------------------------------------------------

#[test]
fn perft_classic_board_matches_known_counts() {
    let b = Board::new(Geometry::classic());
    let known = [7u64, 49, 343, 2401, 16807, 117649, 823536, 5673234];
    for (d, &n) in known.iter().enumerate() {
        assert_eq!(c4engine::perft(&b, d as u32 + 1), n, "perft {}", d + 1);
    }
}

#[test]
fn bitboard_agrees_with_reference_on_random_games_for_every_size() {
    let mut rng = Rng::new(2026);
    for geo in all_test_sizes() {
        for _ in 0..300 {
            let mut b = Board::new(geo);
            let mut n = Naive::new(geo);
            loop {
                let legal = b.legal_moves();
                assert_eq!(legal, n.legal(), "{geo} legal moves");
                for who in [Color::Red, Color::Yellow] {
                    let mut ours: Vec<(usize, usize)> = vec![];
                    let t = b.threats(who);
                    for r in 0..geo.rows {
                        for c in 0..geo.cols {
                            if t & geo.bit(r, c) != 0 {
                                ours.push((r, c));
                            }
                        }
                    }
                    assert_eq!(ours, n.threat_cells(who), "{geo} threat cells\n{b}");
                }
                if legal.is_empty() {
                    break;
                }
                let c = legal[rng.below(legal.len())];
                assert_eq!(b.is_winning_move(c), {
                    let mut x = n.clone();
                    x.play(c);
                    x.won(n.side())
                });
                b.play(c);
                n.play(c);
                assert_eq!(b.has_won(Color::Red), n.won(Color::Red), "{geo}\n{b}");
                assert_eq!(b.has_won(Color::Yellow), n.won(Color::Yellow), "{geo}\n{b}");
                if b.winner().is_some() {
                    break;
                }
            }
        }
    }
}

#[test]
fn hash_is_incremental_and_mirror_symmetric() {
    let geo = Geometry::new(9, 9).unwrap();
    let a = Board::from_moves(geo, &[4, 3, 2, 8]).unwrap();
    let b = Board::from_moves(geo, &[2, 8, 4, 3]).unwrap(); // same discs, other order
    assert_eq!(a.hash(), b.hash());
    let m = Board::from_moves(geo, &[4, 5, 6, 0]).unwrap(); // mirror of a
    assert_eq!(a.mirrored().hash(), m.hash());
    assert_eq!(a.symmetric_hash(), m.symmetric_hash());
    assert_ne!(a.hash(), m.hash());
}

#[test]
fn parse_sizes_and_moves() {
    assert_eq!(
        Geometry::parse("6x7").unwrap(),
        Geometry { rows: 6, cols: 7 }
    );
    assert_eq!(
        Geometry::parse("10X10").unwrap(),
        Geometry { rows: 10, cols: 10 }
    );
    assert!(Geometry::parse("11x7").is_err());
    assert_eq!(parse_moves("4455").unwrap(), vec![3, 3, 4, 4]);
    assert_eq!(parse_moves("10, 1,5").unwrap(), vec![9, 0, 4]);
    assert!(parse_moves("40").is_err());
}

// ---------------------------------------------------------------------------
// Search correctness
// ---------------------------------------------------------------------------

#[test]
fn search_matches_exact_minimax_on_endgames() {
    let mut rng = Rng::new(99);
    let geo = Geometry::classic();
    let mut engine = Engine::new(geo, Default::default(), 8);
    let mut checked = 0;
    while checked < 120 {
        // Random game down to 8-13 empty cells, with nobody having won.
        let target = geo.cells() - 8 - rng.below(6);
        let mut b = Board::new(geo);
        let mut n = Naive::new(geo);
        let mut ok = true;
        while (b.plies() as usize) < target {
            let legal = b.legal_moves();
            let c = legal[rng.below(legal.len())];
            b.play(c);
            n.play(c);
            if b.winner().is_some() {
                ok = false;
                break;
            }
        }
        if !ok {
            continue;
        }
        let exact = naive_value(&n, &mut HashMap::new());
        engine.clear();
        let info = engine.solve(&b);
        assert_eq!(info.score, exact, "position:\n{b}");
        assert!(info.solved);
        // The chosen move must achieve the value.
        let mv = info.best_move.unwrap();
        let mut after = n.clone();
        after.play(mv);
        let got = if after.won(n.side()) {
            MATE - after.plies as i32
        } else if after.full() {
            0
        } else {
            -naive_value(&after, &mut HashMap::new())
        };
        assert_eq!(
            got,
            exact,
            "best move {} does not keep the value\n{b}",
            mv + 1
        );
        checked += 1;
    }
}

#[test]
fn solves_small_boards_like_brute_force() {
    // Full solves from the empty board: 4x4 and 4x5 (rows x columns).
    for (r, c) in [(4, 4), (4, 5), (5, 4)] {
        let geo = Geometry::new(r, c).unwrap();
        let exact = naive_value(&Naive::new(geo), &mut HashMap::new());
        let mut e = Engine::new(geo, Default::default(), 16);
        let info = e.solve(&Board::new(geo));
        assert_eq!(info.score, exact, "{geo}");
        assert_eq!(exact, 0, "{geo} is a known draw");
    }
}

#[test]
fn takes_an_immediate_win() {
    let geo = Geometry::classic();
    let b = Board::from_moves(geo, &parse_moves("121212").unwrap()).unwrap();
    let info = Engine::with_defaults(geo).search(&b, Limits::depth(4));
    assert_eq!(info.best_move, Some(0));
    assert_eq!(info.score, MATE - 7);
}

#[test]
fn blocks_an_immediate_threat() {
    let geo = Geometry::new(9, 9).unwrap();
    // Red has three in column 1; Yellow must block.
    let b = Board::from_moves(geo, &parse_moves("15191").unwrap()).unwrap();
    assert_eq!(b.side_to_move(), Color::Yellow);
    let info = Engine::with_defaults(geo).search(&b, Limits::depth(6));
    assert_eq!(info.best_move, Some(0));
}

#[test]
fn finds_the_bottom_row_double_threat() {
    // 4,4,5,5: Red plays 3 (or 6) and threatens both ends of the bottom row.
    let geo = Geometry::classic();
    let b = Board::from_moves(geo, &parse_moves("4455").unwrap()).unwrap();
    let info = Engine::with_defaults(geo).search(&b, Limits::seconds(1.0));
    assert!(
        matches!(info.best_move, Some(2) | Some(5)),
        "{:?}",
        info.best_move
    );
    assert_eq!(info.score, MATE - 7);
    assert!(info.solved);
}

#[test]
fn engine_beats_random_play_on_big_boards() {
    let mut rng = Rng::new(5);
    for geo in [Geometry::new(9, 9).unwrap(), Geometry::new(10, 10).unwrap()] {
        let mut e = Engine::new(geo, Default::default(), 16);
        for game in 0..6 {
            let mut b = Board::new(geo);
            let engine_side = if game % 2 == 0 {
                Color::Red
            } else {
                Color::Yellow
            };
            while !b.is_over() {
                let c = if b.side_to_move() == engine_side {
                    e.search(&b, Limits::depth(4)).best_move.unwrap()
                } else {
                    let l = b.legal_moves();
                    l[rng.below(l.len())]
                };
                b.play(c);
            }
            assert_eq!(b.winner(), Some(engine_side), "{geo}\n{b}");
        }
    }
}

// ---------------------------------------------------------------------------
// Opening rules
// ---------------------------------------------------------------------------

#[test]
fn pie_rule_flow() {
    let mut g = Game::new(Geometry::classic(), OpeningRule::Pie);
    assert_eq!(g.seat_to_act(), Seat::First);
    g.apply(Action::Drop(3)).unwrap();
    assert!(g.decision_pending());
    assert_eq!(g.seat_to_act(), Seat::Second);
    assert!(g.apply(Action::Drop(3)).is_err());
    g.apply(Action::Swap).unwrap();
    // Second seat now holds Red; Yellow (first seat) moves next.
    assert_eq!(g.color_of(Seat::Second), Color::Red);
    assert_eq!(g.board.side_to_move(), Color::Yellow);
    assert_eq!(g.seat_to_act(), Seat::First);
}

#[test]
fn swap_rule_flow() {
    let mut g = Game::new(Geometry::new(9, 9).unwrap(), OpeningRule::Swap);
    for c in [4, 4, 3] {
        assert_eq!(g.seat_to_act(), Seat::First);
        g.apply(Action::Drop(c)).unwrap();
    }
    assert!(g.decision_pending());
    assert_eq!(g.seat_to_act(), Seat::Second);
    g.apply(Action::Keep).unwrap();
    assert_eq!(g.color_of(Seat::Second), Color::Yellow);
    assert_eq!(g.seat_to_act(), Seat::Second);
    assert!(g.apply(Action::Swap).is_err());
}

#[test]
fn swap_decision_takes_the_better_side() {
    let geo = Geometry::new(9, 9).unwrap();
    let mut e = Engine::with_defaults(geo);
    // Any swap-rule position: the decision must follow the sign of the score.
    let pos = Board::from_moves(geo, &[4, 0, 3]).unwrap();
    let c = decide_swap(&mut e, &pos, Limits::depth(8));
    let score = c.info.unwrap().score;
    if score < 0 {
        assert_eq!(c.action, Action::Swap);
    } else {
        assert_eq!(c.action, Action::Keep);
    }
    // And a won position is always taken.
    let won = Board::from_moves(geo, &[3, 0, 4, 8, 5]).unwrap(); // Red open three; Yellow to move
    assert_eq!(won.side_to_move(), Color::Yellow);
    let c = decide_swap(&mut e, &won, Limits::depth(6));
    assert_eq!(c.action, Action::Swap, "{}", c.note);
}

#[test]
fn balanced_openings_are_legal_and_not_lost() {
    for geo in Geometry::bga_sizes() {
        let mut e = Engine::new(geo, Default::default(), 16);
        let b = Board::new(geo);
        let c = balanced_opening(&mut e, &b, 3, Limits::seconds(0.3));
        assert!(
            matches!(c.action, Action::Drop(col) if col < geo.cols),
            "{geo}: {:?}",
            c.action
        );
        assert!(!c.note.contains("win in"), "{geo}: {}", c.note);
    }
}

#[test]
fn full_games_finish_under_every_rule_and_size() {
    for geo in Geometry::bga_sizes() {
        for rule in [OpeningRule::Standard, OpeningRule::Pie, OpeningRule::Swap] {
            let mut a = Engine::new(geo, Default::default(), 8);
            let mut b = Engine::new(geo, Default::default(), 8);
            let rec = play_game([&mut a, &mut b], geo, rule, Limits::depth(3), &[]);
            let mut g = Game::new(geo, rule);
            for x in &rec.actions {
                g.apply(*x).unwrap();
            }
            assert_eq!(g.outcome(), Some(rec.outcome));
            if let Outcome::Win(_) = rec.outcome {
                assert!(g.board.winner().is_some());
            }
        }
    }
}

#[test]
fn choose_action_handles_every_phase() {
    let geo = Geometry::new(8, 9).unwrap();
    let mut e = Engine::with_defaults(geo);
    let mut g = Game::new(geo, OpeningRule::Swap);
    let lim = Limits::seconds(0.1);
    for _ in 0..6 {
        let c = choose_action(&mut e, &g, lim);
        assert!(g.legal_actions().contains(&c.action), "{:?}", c.action);
        g.apply(c.action).unwrap();
    }
}

// ---------------------------------------------------------------------------
// Win/draw/loss solver
// ---------------------------------------------------------------------------

#[test]
fn solver_matches_exact_minimax_on_endgames() {
    use c4engine::solver::{Solver, Wdl};
    let mut rng = Rng::new(1234);
    let geo = Geometry::classic();
    let mut solver = Solver::new(8);
    let mut checked = 0;
    while checked < 150 {
        let target = geo.cells() - 8 - rng.below(8);
        let mut b = Board::new(geo);
        let mut n = Naive::new(geo);
        let mut ok = true;
        while (b.plies() as usize) < target {
            let legal = b.legal_moves();
            let c = legal[rng.below(legal.len())];
            b.play(c);
            n.play(c);
            if b.winner().is_some() {
                ok = false;
                break;
            }
        }
        if !ok {
            continue;
        }
        let exact = naive_value(&n, &mut HashMap::new());
        let want = match exact.signum() {
            1 => Wdl::Win,
            0 => Wdl::Draw,
            _ => Wdl::Loss,
        };
        solver.clear();
        let sol = solver.solve(&b, None).unwrap();
        assert_eq!(sol.value, want, "position:\n{b}");
        if want != Wdl::Loss {
            let mut after = n.clone();
            after.play(sol.best);
            let got = if after.won(n.side()) {
                1
            } else if after.full() {
                0
            } else {
                -naive_value(&after, &mut HashMap::new()).signum()
            };
            assert_eq!(
                got,
                exact.signum(),
                "move {} loses the value\n{b}",
                sol.best + 1
            );
        }
        checked += 1;
    }
}

#[test]
fn solver_proves_small_boards_drawn_and_respects_node_limits() {
    use c4engine::solver::{Solver, Wdl};
    for (r, c) in [(4, 4), (4, 5), (5, 4)] {
        let geo = Geometry::new(r, c).unwrap();
        let exact = naive_value(&Naive::new(geo), &mut HashMap::new());
        let mut s = Solver::new(16);
        let v = s.value(&Board::new(geo), None).unwrap();
        let want = match exact.signum() {
            1 => Wdl::Win,
            0 => Wdl::Draw,
            _ => Wdl::Loss,
        };
        assert_eq!(v, want, "{geo}");
    }
    // The classic board from the start cannot be solved in 10,000 nodes.
    let mut s = Solver::new(8);
    assert_eq!(
        s.value(&Board::new(Geometry::classic()), Some(10_000)),
        None
    );
}

// ---------------------------------------------------------------------------
// Opening book
// ---------------------------------------------------------------------------

mod book {
    use super::*;
    use c4engine::book::{Book, BookScore};
    use c4engine::bookgen::{build, GenConfig};
    use std::sync::Arc;

    fn small_book(geo: Geometry, threads: usize) -> Book {
        let mut cfg = GenConfig::new(geo);
        cfg.full = 2;
        cfg.tree = 4;
        cfg.plan_tree = 5;
        cfg.depth = 5;
        cfg.threads = threads;
        cfg.hash_mb = 4;
        let mut book = Book::new();
        build(&mut book, &cfg, &mut |_| {}, &mut |_| {});
        book
    }

    #[test]
    fn scores_survive_the_file_format() {
        let geo = Geometry::new(9, 9).unwrap();
        let scores = [
            BookScore::Eval(0),
            BookScore::Eval(-321),
            BookScore::Eval(20_000),
            BookScore::Draw,
            BookScore::Win(None),
            BookScore::Loss(None),
            BookScore::Win(Some(7)),
            BookScore::Loss(Some(40)),
        ];
        let mut book = Book::new();
        let mut boards = vec![];
        for (i, &s) in scores.iter().enumerate() {
            let b = Board::from_moves(geo, &[i % 9, (i + 3) % 9, 4]).unwrap();
            book.insert(&b, 2, s, 9, true);
            boards.push((b, s));
        }
        let back = Book::from_bytes(&book.to_bytes()).unwrap();
        assert_eq!(back.len(), book.len());
        for (b, s) in boards {
            let m = back.probe(&b).unwrap();
            assert_eq!(m.score, s);
            assert_eq!(m.depth, 9);
        }
        assert!(Book::from_bytes(b"not a book").is_err());
        let mut truncated = book.to_bytes();
        truncated.pop();
        assert!(Book::from_bytes(&truncated).is_err());
        assert!(Book::from_bytes(&[]).unwrap().is_empty());
    }

    #[test]
    fn mirror_images_share_one_entry() {
        let geo = Geometry::new(9, 9).unwrap();
        let b = Board::from_moves(geo, &[0, 1, 1]).unwrap();
        let m = Board::from_moves(geo, &[8, 7, 7]).unwrap();
        let mut book = Book::new();
        assert!(book.insert(&b, 2, BookScore::Eval(12), 10, false));
        assert_eq!(book.len(), 1);
        // Storing the mirror image again updates the same entry.
        assert!(!book.insert(&m, 6, BookScore::Eval(12), 10, false));
        assert_eq!(book.len(), 1);
        assert_eq!(book.probe(&b).unwrap().col, 2);
        assert_eq!(book.probe(&m).unwrap().col, 6);
        // Other sizes are separate.
        let other = Board::from_moves(Geometry::new(9, 8).unwrap(), &[0, 1, 1]).unwrap();
        assert!(book.probe(&other).is_none());
    }

    #[test]
    fn deeper_and_proven_results_replace_shallower_ones() {
        let geo = Geometry::new(10, 10).unwrap();
        let b = Board::from_moves(geo, &[4]).unwrap();
        let mut book = Book::new();
        book.insert(&b, 4, BookScore::Eval(5), 10, false);
        assert!(
            !book.insert(&b, 3, BookScore::Eval(9), 8, false),
            "shallower is ignored"
        );
        assert!(
            book.insert(&b, 5, BookScore::Eval(9), 12, false),
            "deeper replaces"
        );
        assert_eq!(book.probe(&b).unwrap().col, 5);
        assert!(
            book.insert(&b, 6, BookScore::Win(None), 3, false),
            "proven replaces"
        );
        assert!(
            !book.insert(&b, 4, BookScore::Eval(0), 40, false),
            "eval never replaces proven"
        );
        assert!(book.has(&b, 100));
    }

    #[test]
    fn engine_plays_the_book_before_searching() {
        let geo = Geometry::new(9, 9).unwrap();
        let mut book = Book::new();
        // A deliberately odd book move, so it cannot be the search's choice by chance.
        book.insert(&Board::new(geo), 0, BookScore::Eval(1), 20, false);
        let mut e = Engine::with_defaults(geo);
        let g = Game::new(geo, OpeningRule::Standard);
        assert_ne!(
            choose_action(&mut e, &g, Limits::depth(4)).action,
            Action::Drop(0)
        );
        e.set_book(Some(Arc::new(book)));
        let c = choose_action(&mut e, &g, Limits::depth(4));
        assert_eq!(c.action, Action::Drop(0));
        assert!(c.info.is_none() && c.note.contains("book"), "{}", c.note);
        // Out of book it searches as usual.
        let mut g2 = g.clone();
        g2.apply(Action::Drop(4)).unwrap();
        assert!(choose_action(&mut e, &g2, Limits::depth(4)).info.is_some());
    }

    #[test]
    fn switch_decision_follows_the_book_score() {
        let geo = Geometry::new(9, 9).unwrap();
        let pos = Board::from_moves(geo, &[4]).unwrap();
        for (score, want) in [
            (BookScore::Eval(-30), Action::Swap),
            (BookScore::Eval(30), Action::Keep),
            (BookScore::Loss(None), Action::Swap),
            (BookScore::Draw, Action::Keep),
        ] {
            let mut book = Book::new();
            book.insert(&pos, 4, score, 15, true);
            let mut e = Engine::with_defaults(geo);
            e.set_book(Some(Arc::new(book)));
            let mut g = Game::new(geo, OpeningRule::Pie);
            g.apply(Action::Drop(4)).unwrap();
            assert!(g.decision_pending());
            assert_eq!(
                choose_action(&mut e, &g, Limits::depth(4)).action,
                want,
                "{score:?}"
            );
        }
    }

    #[test]
    fn building_is_reproducible_and_covers_the_openings() {
        let geo = Geometry::new(5, 6).unwrap();
        let one = small_book(geo, 1);
        let three = small_book(geo, 3);
        assert_eq!(
            one.to_bytes(),
            three.to_bytes(),
            "thread count must not matter"
        );
        // Every position up to two plies is in the book, with a legal move
        // that does not hand over an immediate win when avoidable.
        let mut frontier = vec![Board::new(geo)];
        for _ in 0..=2 {
            let mut next = vec![];
            for b in frontier {
                let m = one.probe(&b).unwrap_or_else(|| panic!("missing:\n{b}"));
                assert!(b.can_play(m.col));
                for c in b.legal_moves() {
                    if !b.is_winning_move(c) {
                        let mut child = b;
                        child.play(c);
                        next.push(child);
                    }
                }
            }
            frontier = next;
        }
        // Both-sides tree: as either colour, following the book and allowing
        // any non-losing reply, every position up to 4 plies is booked.
        for us in [Color::Red, Color::Yellow] {
            let mut stack = vec![Board::new(geo)];
            while let Some(b) = stack.pop() {
                if b.plies() >= 4 {
                    continue;
                }
                let m = one.probe(&b).unwrap_or_else(|| panic!("missing:\n{b}"));
                if matches!(m.score, BookScore::Win(Some(_)) | BookScore::Loss(Some(_))) {
                    continue;
                }
                let moves = if b.side_to_move() == us {
                    vec![m.col]
                } else {
                    b.legal_moves()
                };
                for c in moves {
                    if b.is_winning_move(c) {
                        continue;
                    }
                    let mut child = b;
                    child.play(c);
                    if child
                        .legal_moves()
                        .iter()
                        .any(|&r| child.is_winning_move(r))
                    {
                        continue;
                    }
                    stack.push(child);
                }
            }
        }
    }

    #[test]
    fn opening_plan_is_the_most_balanced_booked_opening() {
        let geo = Geometry::new(5, 6).unwrap();
        let book = small_book(geo, 2);
        let (plan, red) = book.opening_plan(geo, OpeningRule::Pie).unwrap();
        assert_eq!(plan.len(), 1);
        let best = (0..geo.cols)
            .map(|c| {
                let b = Board::from_moves(geo, &[c]).unwrap();
                book.probe(&b).unwrap().score.flip().rank().abs()
            })
            .min()
            .unwrap();
        assert_eq!(red.rank().abs(), best);
        // The engine opens with that plan under the pie rule.
        let mut e = Engine::with_defaults(geo);
        e.set_book(Some(Arc::new(book)));
        let g = Game::new(geo, OpeningRule::Pie);
        let c = choose_action(&mut e, &g, Limits::depth(3));
        assert_eq!(c.action, Action::Drop(plan[0]), "{}", c.note);
    }

    #[test]
    fn full_games_with_the_book_finish() {
        let geo = Geometry::new(5, 6).unwrap();
        let book = Arc::new(small_book(geo, 2));
        for rule in [OpeningRule::Standard, OpeningRule::Pie, OpeningRule::Swap] {
            let mut a = Engine::new(geo, Default::default(), 4);
            let mut b = Engine::new(geo, Default::default(), 4);
            a.set_book(Some(book.clone()));
            let rec = play_game([&mut a, &mut b], geo, rule, Limits::depth(3), &[]);
            assert!(rec.plies > 0);
        }
    }

    #[test]
    fn built_in_book_knows_the_classic_board_is_won_in_the_centre() {
        let geo = Geometry::classic();
        let m = Book::builtin().probe(&Board::new(geo)).unwrap();
        assert_eq!(m.col, 3, "the winning first move is the middle column");
        assert!(matches!(m.score, BookScore::Win(_)), "{:?}", m.score);
        // Starting on the edge loses (Yellow to move is proven to win).
        let edge = Board::from_moves(geo, &[0]).unwrap();
        let reply = Book::builtin().probe(&edge).unwrap();
        assert!(
            matches!(reply.score, BookScore::Win(_)),
            "{:?}",
            reply.score
        );
    }

    #[test]
    fn built_in_book_covers_the_big_board_openings() {
        let book = Book::builtin();
        for (r, c) in [(9, 9), (10, 10)] {
            let geo = Geometry::new(r, c).unwrap();
            assert!(
                book.section(geo).is_some(),
                "no {geo} section in the built-in book"
            );
            // Every position up to the swap decision (3 discs).
            let mut frontier = vec![Board::new(geo)];
            for _ in 0..=3 {
                let mut next = vec![];
                for b in frontier {
                    assert!(book.probe(&b).is_some(), "{geo} book misses:\n{b}");
                    for c in b.legal_moves() {
                        if !b.is_winning_move(c) {
                            let mut child = b;
                            child.play(c);
                            next.push(child);
                        }
                    }
                }
                frontier = next;
            }
            for rule in [OpeningRule::Pie, OpeningRule::Swap] {
                assert!(book.opening_plan(geo, rule).is_some(), "{geo} {rule}");
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Bottom-row threats on every BGA size, and forced moves played at once.
// ---------------------------------------------------------------------------

/// Red's three on the bottom row with one end shut: Red 2, 3, 4, Yellow
/// twice in column 1. Yellow must block at 5.
const BOTTOM_THREE: &str = "2,1,3,1,4";
/// A split three: Red 2, 3 and 5, Yellow twice in column 1. Yellow must fill 4.
const BOTTOM_SPLIT_THREE: &str = "2,1,3,1,5";

#[test]
fn blocks_bottom_row_threes_on_every_bga_size_at_once() {
    for geo in Geometry::bga_sizes() {
        for (moves, block) in [(BOTTOM_THREE, 4), (BOTTOM_SPLIT_THREE, 3)] {
            let b = Board::from_moves(geo, &parse_moves(moves).unwrap()).unwrap();
            assert_eq!(b.side_to_move(), Color::Yellow);
            assert_eq!(
                c4engine::search::safe_moves(&b),
                vec![block],
                "{geo} {moves}"
            );
            let mut e = Engine::with_defaults(geo);
            // A clock-sized budget: the forced block must not use it up.
            let limits = Limits {
                time: Some(std::time::Duration::from_secs(20)),
                soft: Some(std::time::Duration::from_secs(10)),
                ..Default::default()
            };
            let info = e.search(&b, limits);
            assert_eq!(info.best_move, Some(block), "{geo} {moves}");
            assert!(info.depth <= 8, "{geo} {moves}: depth {}", info.depth);
            assert!(
                info.elapsed < std::time::Duration::from_secs(2),
                "{geo} {moves}: took {:?}",
                info.elapsed
            );
            // And through the game layer, under each opening rule's moves.
            let mut game = Game::new(geo, OpeningRule::Standard);
            for c in parse_moves(moves).unwrap() {
                game.apply(Action::Drop(c)).unwrap();
            }
            let c = choose_action(&mut e, &game, Limits::seconds(5.0));
            assert_eq!(c.action, Action::Drop(block), "{geo} {moves}");
        }
    }
}

#[test]
fn stops_an_open_two_on_the_bottom_row_on_every_bga_size() {
    // Red 4 and 5 on the bottom row, Yellow once in column 1: unless Yellow
    // takes 3 or 6, Red makes an open three and wins.
    for geo in Geometry::bga_sizes() {
        let b = Board::from_moves(geo, &parse_moves("4,1,5").unwrap()).unwrap();
        let info = Engine::with_defaults(geo).search(&b, Limits::seconds(0.5));
        assert!(
            matches!(info.best_move, Some(2) | Some(5)),
            "{geo}: {:?}",
            info.best_move
        );
    }
}

#[test]
fn safe_moves_are_the_block_or_the_moves_that_do_not_lose_at_once() {
    // Against brute force: the one block of an opponent's win, or else the
    // moves after which the opponent has no win to play. Positions where the
    // side to move can win are skipped.
    let mut rng = Rng::new(11);
    for geo in Geometry::bga_sizes() {
        let mut checked = 0;
        while checked < 300 {
            let mut b = Board::new(geo);
            let plies = 4 + rng.below(geo.cells() / 2);
            for _ in 0..plies {
                let legal = b.legal_moves();
                let c = legal[rng.below(legal.len())];
                let mut t = b;
                t.play(c);
                if t.is_over() {
                    break;
                }
                b = t;
            }
            if b.legal_moves().iter().any(|&c| b.is_winning_move(c)) {
                continue;
            }
            // The opponent's wins if it were to move now.
            let opp_wins: Vec<usize> = b
                .legal_moves()
                .into_iter()
                .filter(|&c| {
                    let cell = b.drop_cell(c);
                    b.threats(b.side_to_move().other()) & cell != 0
                })
                .collect();
            let brute: Vec<usize> = match opp_wins.len() {
                // One win to block: blocking is the move, even if the
                // opponent then wins on top of it.
                1 => opp_wins,
                0 => b
                    .legal_moves()
                    .into_iter()
                    .filter(|&c| {
                        let mut t = b;
                        t.play(c);
                        !t.legal_moves().iter().any(|&d| t.is_winning_move(d))
                    })
                    .collect(),
                _ => vec![],
            };
            assert_eq!(c4engine::search::safe_moves(&b), brute, "{geo}\n{b}");
            checked += 1;
        }
    }
}
