//! BGA opening rules and the game flow around them.
//!
//! * **Standard**: Red simply moves first.
//! * **Pie**: after the first player's first disc, the second player may
//!   switch colours.
//! * **Swap**: the first player places three discs in turn (red, yellow, red),
//!   then the second player may switch colours. Yellow moves next either way.
//!
//! Seats never change; colours can. `Seat::First` is whoever starts as Red.

use crate::board::{Board, Color, Geometry};
use crate::book::BookScore;
use crate::search::{Engine, Limits, SearchInfo};
use crate::time::Instant;
use std::collections::HashSet;
use std::fmt;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OpeningRule {
    Standard,
    Pie,
    Swap,
}

impl OpeningRule {
    pub fn parse(s: &str) -> Result<OpeningRule, String> {
        match s.to_ascii_lowercase().as_str() {
            "none" | "standard" | "normal" => Ok(OpeningRule::Standard),
            "pie" => Ok(OpeningRule::Pie),
            "swap" => Ok(OpeningRule::Swap),
            _ => Err(format!(
                "unknown opening rule '{s}' (use none, pie or swap)"
            )),
        }
    }
    /// Discs the first player drops before the second player may switch colours.
    pub fn opening_drops(self) -> u32 {
        match self {
            OpeningRule::Standard => 0,
            OpeningRule::Pie => 1,
            OpeningRule::Swap => 3,
        }
    }
}

impl fmt::Display for OpeningRule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            OpeningRule::Standard => "none",
            OpeningRule::Pie => "pie",
            OpeningRule::Swap => "swap",
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Seat {
    First = 0,
    Second = 1,
}

impl Seat {
    pub fn other(self) -> Seat {
        match self {
            Seat::First => Seat::Second,
            Seat::Second => Seat::First,
        }
    }
    pub fn index(self) -> usize {
        self as usize
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Drop a disc in a 0-based column.
    Drop(usize),
    /// Second player takes the other colour.
    Swap,
    /// Second player keeps their colour.
    Keep,
}

impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Action::Drop(c) => write!(f, "{}", c + 1),
            Action::Swap => f.write_str("swap"),
            Action::Keep => f.write_str("keep"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Win(Seat),
    Draw,
}

#[derive(Clone, Debug)]
pub struct Game {
    pub board: Board,
    pub rule: OpeningRule,
    /// `None` until the second player has decided (or forever under Standard).
    pub swapped: Option<bool>,
    pub log: Vec<Action>,
}

impl Game {
    pub fn new(geo: Geometry, rule: OpeningRule) -> Game {
        Game {
            board: Board::new(geo),
            rule,
            swapped: None,
            log: vec![],
        }
    }

    pub fn decision_pending(&self) -> bool {
        self.rule != OpeningRule::Standard
            && self.swapped.is_none()
            && self.board.plies() == self.rule.opening_drops()
            && !self.board.is_over()
    }

    /// Which seat plays `color` (after any colour switch).
    pub fn seat_of(&self, color: Color) -> Seat {
        let base = if color == Color::Red {
            Seat::First
        } else {
            Seat::Second
        };
        if self.swapped == Some(true) {
            base.other()
        } else {
            base
        }
    }

    pub fn color_of(&self, seat: Seat) -> Color {
        if self.seat_of(Color::Red) == seat {
            Color::Red
        } else {
            Color::Yellow
        }
    }

    /// Whose turn it is to act (drop a disc or decide on the switch).
    pub fn seat_to_act(&self) -> Seat {
        if self.decision_pending() {
            Seat::Second
        } else if self.board.plies() < self.rule.opening_drops() {
            Seat::First
        } else {
            self.seat_of(self.board.side_to_move())
        }
    }

    pub fn legal_actions(&self) -> Vec<Action> {
        if self.outcome().is_some() {
            vec![]
        } else if self.decision_pending() {
            vec![Action::Swap, Action::Keep]
        } else {
            self.board
                .legal_moves()
                .into_iter()
                .map(Action::Drop)
                .collect()
        }
    }

    pub fn apply(&mut self, a: Action) -> Result<(), String> {
        if self.outcome().is_some() {
            return Err("the game is over".into());
        }
        match a {
            Action::Swap | Action::Keep => {
                if !self.decision_pending() {
                    return Err("there is no colour switch to decide right now".into());
                }
                self.swapped = Some(a == Action::Swap);
            }
            Action::Drop(c) => {
                if self.decision_pending() {
                    return Err("the second player must first decide: swap or keep".into());
                }
                self.board.play_checked(c)?;
            }
        }
        self.log.push(a);
        Ok(())
    }

    pub fn outcome(&self) -> Option<Outcome> {
        if let Some(c) = self.board.winner() {
            Some(Outcome::Win(self.seat_of(c)))
        } else if self.board.is_full() {
            Some(Outcome::Draw)
        } else {
            None
        }
    }
}

/// What the engine decided, with the search behind it.
#[derive(Clone, Debug)]
pub struct Choice {
    pub action: Action,
    pub info: Option<SearchInfo>,
    pub note: String,
}

/// Pick the engine's action for the seat to act, under any opening rule.
///
/// The engine's opening book, if it has one, is consulted first: for the
/// switch decision, for the first player's opening discs, and for moves.
///
/// A ponder search the engine is running stops first (see
/// [`Engine::ponder_start`]).
pub fn choose_action(engine: &mut Engine, game: &Game, limits: Limits) -> Choice {
    engine.ponder_stop();
    let b = &game.board;
    if let Some(c) = table_action(engine, game) {
        return c;
    }
    if let Some(c) = book_action(engine, game) {
        return c;
    }
    if game.decision_pending() {
        return decide_swap(engine, b, limits);
    }
    let drops_left = game.rule.opening_drops().saturating_sub(b.plies());
    if drops_left > 0 {
        return balanced_opening(engine, b, drops_left, limits);
    }
    let info = engine.search(b, limits);
    let action = Action::Drop(info.best_move.expect("game not over"));
    Choice {
        action,
        note: String::new(),
        info: Some(info),
    }
}

/// The book's answer for the seat to act, if the book covers the position.
pub fn book_action(engine: &Engine, game: &Game) -> Option<Choice> {
    let book = engine.book()?;
    let b = &game.board;
    if game.outcome().is_some() {
        return None;
    }
    if game.decision_pending() {
        // Yellow is to move and the second player holds Yellow unless they switch.
        let m = book.probe(b)?;
        let action = swap_for(m.score);
        return Some(Choice {
            action,
            info: None,
            note: format!(
                "book: position scores {} for Yellow (depth {}), so {}",
                m.score,
                m.depth,
                if action == Action::Swap {
                    "switching to Red"
                } else {
                    "keeping Yellow"
                }
            ),
        });
    }
    let drops_left = game.rule.opening_drops().saturating_sub(b.plies());
    if drops_left > 0 {
        let (plan, red) = book.balanced_plan(b, drops_left)?;
        let shown: Vec<String> = plan.iter().map(|c| (c + 1).to_string()).collect();
        return Some(Choice {
            action: Action::Drop(plan[0]),
            info: None,
            note: format!(
                "book: balanced opening plan {} scores {} for Red",
                shown.join(","),
                red
            ),
        });
    }
    let m = book.probe(b)?;
    Some(Choice {
        action: Action::Drop(m.col),
        info: None,
        note: format!("book move, score {} (depth {})", m.score, m.depth),
    })
}

/// The swap table's answer for the seat to act, if the engine has a table
/// that covers the position: the pie or swap decision, from measured
/// self-play results (and the calibrated book score), and the first player's
/// opening discs. A proven book result is left to the book.
pub fn table_action(engine: &Engine, game: &Game) -> Option<Choice> {
    let table = engine.swap_table()?;
    let b = &game.board;
    if game.outcome().is_some() || game.rule == OpeningRule::Standard {
        return None;
    }
    if !table.applies(engine.book(), b.geometry(), game.rule) {
        return None;
    }
    if game.decision_pending() {
        let book = engine.book().and_then(|bk| bk.probe(b));
        if book.is_some_and(|m| m.score.is_proven()) {
            return None;
        }
        let red_eval = book.map(|m| crate::swaptable::red_eval_of_book(m.score, b.plies()));
        let red = table.red_score(b, red_eval)?;
        let action = if red > 0.5 {
            Action::Swap
        } else {
            Action::Keep
        };
        let games = table.measured(b).map(|m| m.games).unwrap_or(0);
        return Some(Choice {
            action,
            info: None,
            note: format!(
                "swap table: Red expects {:.1}% here ({games} measured games), so {}",
                100.0 * red,
                if action == Action::Swap {
                    "switching to Red"
                } else {
                    "keeping Yellow"
                }
            ),
        });
    }
    let plies = b.plies() as usize;
    if plies >= game.rule.opening_drops() as usize {
        return None;
    }
    let plan = table.opening(b.geometry(), game.rule)?;
    let prefix = Board::from_moves(b.geometry(), &plan[..plies]).ok()?;
    let col = if prefix.hash() == b.hash() {
        plan[plies]
    } else if prefix.mirrored().hash() == b.hash() {
        b.geometry().cols - 1 - plan[plies]
    } else {
        return None;
    };
    Some(Choice {
        action: Action::Drop(col),
        info: None,
        note: format!(
            "swap table: opening {} is the closest to an even game",
            crate::swaptable::show_list(plan)
        ),
    })
}

/// Switch exactly when Yellow (the side to move at the decision) is worse off.
pub fn swap_for(yellow: BookScore) -> Action {
    match yellow {
        BookScore::Eval(s) if s < 0 => Action::Swap,
        BookScore::Loss(_) => Action::Swap,
        _ => Action::Keep,
    }
}

/// The second player's switch decision. The position always has Yellow to
/// move here, and the second player holds Yellow unless they switch, so they
/// switch exactly when the search says Yellow is worse off.
pub fn decide_swap(engine: &mut Engine, b: &Board, limits: Limits) -> Choice {
    let info = engine.search(b, limits);
    let yellow_score = info.score;
    // With a swap table, the calibrated search score (and any measured games)
    // decide; a proven result is exact either way.
    let red = engine
        .swap_table()
        .filter(|_| !crate::search::is_mate_score(yellow_score))
        .filter(|t| {
            crate::swaptable::rule_at(b.plies())
                .is_none_or(|rule| t.applies(engine.book(), b.geometry(), rule))
        })
        .and_then(|t| t.red_score(b, Some(-yellow_score)));
    let action = match red {
        Some(r) if r > 0.5 => Action::Swap,
        Some(_) => Action::Keep,
        None if yellow_score < 0 => Action::Swap,
        None => Action::Keep,
    };
    let note = format!(
        "position scores {} for Yellow, so {}",
        crate::search::describe_score(yellow_score, b.plies()),
        if action == Action::Swap {
            "switching to Red"
        } else {
            "keeping Yellow"
        }
    );
    Choice {
        action,
        info: Some(info),
        note,
    }
}

/// For the first player under pie or swap: choose the remaining opening discs
/// so the position is as close to even as possible, because the opponent will
/// take whichever side is better. Returns the next disc of the best plan.
pub fn balanced_opening(engine: &mut Engine, b: &Board, drops_left: u32, limits: Limits) -> Choice {
    let start = Instant::now();
    let budget = limits.soft.or(limits.time);
    // All ways to place the remaining discs, one per distinct end position
    // (a position and its mirror image count once).
    let mut plans: Vec<(Vec<usize>, Board)> = vec![];
    let mut seen = HashSet::new();
    let mut stack: Vec<(Vec<usize>, Board)> = vec![(vec![], *b)];
    while let Some((seq, pos)) = stack.pop() {
        if seq.len() as u32 == drops_left {
            if seen.insert(pos.symmetric_hash()) {
                plans.push((seq, pos));
            }
            continue;
        }
        for c in pos.legal_moves() {
            if pos.is_winning_move(c) {
                continue;
            }
            let mut p = pos;
            p.play(c);
            let mut s = seq.clone();
            s.push(c);
            stack.push((s, p));
        }
    }
    plans.sort_by_key(|(seq, _)| seq.clone());

    // Stage 1: a shallow look at every plan. Scores are from Red's view:
    // after the opening discs it is Yellow to move.
    // If the clock is short, plans not reached in time are dropped.
    let depth = if plans.len() > 200 { 4 } else { 6 };
    let shallow = Limits {
        depth: Some(limits.depth.unwrap_or(depth).min(depth)),
        time: None,
        nodes: Some(200_000),
        soft: None,
    };
    let mut scored: Vec<(i32, Vec<usize>, Board)> = vec![];
    for (seq, pos) in plans {
        if let Some(t) = budget {
            if !scored.is_empty() && start.elapsed() > t.mul_f64(0.6) {
                break;
            }
        }
        let red = -engine.search(&pos, shallow).score;
        scored.push((red, seq, pos));
    }
    scored.sort_by_key(|(s, seq, _)| (s.abs(), seq.clone()));

    // Stage 2: a deeper look at the most balanced few, with what time is left.
    let finalists = scored.len().min(6);
    if finalists > 1 {
        let per = match budget {
            Some(t) => {
                let left = t.saturating_sub(start.elapsed());
                Limits {
                    time: Some(left.mul_f64(0.9) / finalists as u32),
                    depth: limits.depth,
                    nodes: limits.nodes,
                    soft: None,
                }
            }
            None => Limits {
                depth: limits.depth,
                nodes: limits.nodes,
                time: None,
                soft: None,
            },
        };
        if per.time.is_none_or(|t| t > Duration::from_millis(5)) {
            for item in scored.iter_mut().take(finalists) {
                item.0 = -engine.search(&item.2, per).score;
            }
            scored[..finalists].sort_by_key(|(s, seq, _)| (s.abs(), seq.clone()));
        }
    }

    let (red_score, seq, _) = scored.into_iter().next().expect("an opening exists");
    let plan: Vec<String> = seq.iter().map(|c| (c + 1).to_string()).collect();
    Choice {
        action: Action::Drop(seq[0]),
        info: None,
        note: format!(
            "balanced opening plan {} scores {} for Red",
            plan.join(","),
            crate::search::describe_score(red_score, b.plies() + drops_left)
        ),
    }
}
