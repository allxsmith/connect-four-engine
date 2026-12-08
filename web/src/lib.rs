//! The Connect Four engine as a WebAssembly module, for the play page on the
//! docs site (`docs/src/components/PlayEngine`).
//!
//! The module has no JavaScript glue generator and no dependencies beyond the
//! engine. It speaks plain text in and JSON out through its own memory:
//!
//! 1. `c4_input(len)` makes room for `len` bytes and returns where they go;
//!    the caller writes a UTF-8 command there.
//! 2. `c4_run(len)` runs the command and returns the length of the answer.
//! 3. `c4_output()` returns where the answer is (valid until the next call).
//!
//! It imports one function, `env.c4_now_ms`, a millisecond clock
//! (`performance.now()`), for the search's time limit. See
//! [`c4engine::time`].
//!
//! Commands use the CLI's notation: sizes are rows x columns (`9x9`), the
//! opening rule is `none`, `pie` or `swap`, and a game is the list of actions
//! so far, each a column from 1 or `swap` / `keep` for the colour switch.
//!
//! * `state SIZE RULE [ACTIONS...]`: the position, whose turn it is, the legal
//!   actions and the result, if any.
//! * `think SIZE RULE MS [ACTIONS...]`: the engine's action for whoever is to
//!   act, from its opening book or a search of at most `MS` milliseconds.
//! * `clock SIZE RULE CLOCK [ACTIONS...]`: the same, with the time budget set
//!   by the time manager ([`c4engine::clock`]) from a game clock: `CLOCK` is
//!   the seconds left in the bank, or `seconds+increment` (`75+7`), as the
//!   CLI's `--clock` takes it. The BGA extension uses this with the player's
//!   real clock.
//! * `analyse SIZE MS [DROPS...]`: a plain search of the board after those
//!   drops (columns from 1, no opening rule, no book), for the game review:
//!   the best column, the score, and the side to move's winning chances
//!   (`win`, from 0 to 1) with the result when it is proven. A finished board
//!   answers at once with `over`. The BGA extension's post-game review runs
//!   it on every position of a game.
//! * `ponder SIZE RULE MS [ACTIONS...]`: think on the opponent's time. The
//!   game is at the opponent's turn; the engine searches it for at most `MS`
//!   milliseconds into its transposition table and answers how deep it got.
//!   Calls on the same position continue one another, so the caller (the
//!   BGA extension's service worker) runs it in short slices and stays free
//!   to answer other commands in between. The next `think` or `clock`
//!   starts from what pondering found.
//! * `new`: forget earlier searches (a new game).
//! * `version`: the engine version and the book's size.
//!
//! The engine, its transposition table and the book live for as long as the
//! module does, so searches in one game build on each other.

use c4engine::clock::Clock;
use c4engine::opening::{choose_action, Action, Game, OpeningRule, Outcome, Seat};
use c4engine::search::is_mate_score;
use c4engine::search::{describe_score, Engine, Limits, PonderMode};
use c4engine::{Board, Book, Color, Geometry};
use std::cell::RefCell;
use std::fmt::Write;
use std::time::Duration;

/// Transposition table size. Browsers give a page a few hundred MB easily;
/// 32 MB keeps the first search quick to set up and is plenty at a few
/// seconds a move.
const HASH_MB: usize = 32;

/// The longest search a command may ask for.
const MAX_MS: u64 = 60_000;

/// Time held back on every move under `clock` for the browser and BGA's
/// server: posting the move and its animation.
const CLOCK_OVERHEAD_MS: u64 = 600;

thread_local! {
    static ENGINE: RefCell<Option<Engine>> = const { RefCell::new(None) };
    static INPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static OUTPUT: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Room for a command of `len` bytes; returns where to write it.
#[no_mangle]
pub extern "C" fn c4_input(len: usize) -> *mut u8 {
    INPUT.with(|i| {
        let mut i = i.borrow_mut();
        i.clear();
        i.resize(len, 0);
        i.as_mut_ptr()
    })
}

/// Run the command written to the input buffer; returns the answer's length.
#[no_mangle]
pub extern "C" fn c4_run(len: usize) -> usize {
    let cmd = INPUT.with(|i| {
        let i = i.borrow();
        String::from_utf8_lossy(&i[..len.min(i.len())]).into_owned()
    });
    let out = run(&cmd);
    OUTPUT.with(|o| {
        let mut o = o.borrow_mut();
        *o = out;
        o.len()
    })
}

/// Where the last answer is.
#[no_mangle]
pub extern "C" fn c4_output() -> *const u8 {
    OUTPUT.with(|o| o.borrow().as_ptr())
}

/// Run one command and answer in JSON: `{"ok":true,...}` or
/// `{"ok":false,"error":"..."}`.
pub fn run(cmd: &str) -> String {
    match dispatch(cmd) {
        Ok(json) => json,
        Err(e) => format!("{{\"ok\":false,\"error\":{}}}", quote(&e)),
    }
}

fn dispatch(cmd: &str) -> Result<String, String> {
    let words: Vec<&str> = cmd.split_whitespace().collect();
    match words.first().copied() {
        Some("state") => {
            let (game, _) = game_from(&words[1..], false)?;
            Ok(state_json(&game))
        }
        Some("think") => {
            let (game, ms) = game_from(&words[1..], true)?;
            let limits = Limits {
                time: Some(Duration::from_millis(ms)),
                ..Default::default()
            };
            think_json(&game, limits)
        }
        Some("clock") => {
            // SIZE RULE CLOCK ACTIONS...: take the clock out, then read the
            // game as `state` does.
            if words.len() < 4 {
                return Err("usage: clock SIZE RULE SECONDS[+INCREMENT] [ACTIONS...]".into());
            }
            let clock = Clock::parse(words[3])?;
            let mut rest: Vec<&str> = words[1..3].to_vec();
            rest.extend_from_slice(&words[4..]);
            let (game, _) = game_from(&rest, false)?;
            let limits = clock_limits(&clock, &game);
            think_json(&game, limits)
        }
        Some("analyse") => {
            let (board, ms) = board_from(&words[1..])?;
            Ok(analyse_json(&board, ms))
        }
        Some("ponder") => {
            let (game, ms) = game_from(&words[1..], true)?;
            if game.outcome().is_some() {
                return Err("the game is over".into());
            }
            let limits = Limits {
                time: Some(Duration::from_millis(ms)),
                ..Default::default()
            };
            let geo = game.board.geometry();
            let info = with_engine(geo, |e| e.ponder_slice(&game.board, limits));
            Ok(match info {
                Some(i) => format!(
                    "{{\"ok\":true,\"pondering\":true,\"depth\":{},\"nodes\":{},\"ms\":{},\"solved\":{}}}",
                    i.depth,
                    i.nodes,
                    i.elapsed.as_millis(),
                    i.solved
                ),
                None => "{\"ok\":true,\"pondering\":false}".to_string(),
            })
        }
        Some("new") => {
            with_engine(Geometry::classic(), |e| e.clear());
            Ok("{\"ok\":true}".into())
        }
        Some("version") => Ok(format!(
            "{{\"ok\":true,\"version\":{},\"bookPositions\":{}}}",
            quote(env!("CARGO_PKG_VERSION")),
            Book::builtin().len()
        )),
        Some(other) => Err(format!("unknown command '{other}'")),
        None => Err("empty command".into()),
    }
}

/// `SIZE RULE [MS] ACTIONS...` -> the game after those actions.
fn game_from(args: &[&str], with_ms: bool) -> Result<(Game, u64), String> {
    let size = args.first().ok_or("missing board size")?;
    let rule = args.get(1).ok_or("missing opening rule")?;
    let geo = Geometry::parse(size)?;
    let rule = OpeningRule::parse(rule)?;
    let mut rest = &args[2..];
    let mut ms = 0;
    if with_ms {
        let t = rest.first().ok_or("missing time in milliseconds")?;
        ms = t
            .parse::<u64>()
            .map_err(|_| format!("bad time '{t}'"))?
            .clamp(1, MAX_MS);
        rest = &rest[1..];
    }
    let mut game = Game::new(geo, rule);
    for (i, a) in rest.iter().enumerate() {
        let action = parse_action(a, geo.cols)?;
        game.apply(action)
            .map_err(|e| format!("action {} ({a}): {e}", i + 1))?;
    }
    Ok((game, ms))
}

fn parse_action(s: &str, cols: usize) -> Result<Action, String> {
    match s {
        "swap" => Ok(Action::Swap),
        "keep" => Ok(Action::Keep),
        _ => match s.parse::<usize>() {
            Ok(c) if (1..=cols).contains(&c) => Ok(Action::Drop(c - 1)),
            _ => Err(format!("bad action '{s}': a column 1-{cols}, swap or keep")),
        },
    }
}

fn with_engine<T>(geo: Geometry, f: impl FnOnce(&mut Engine) -> T) -> T {
    ENGINE.with(|cell| {
        let mut slot = cell.borrow_mut();
        let engine = slot.get_or_insert_with(|| {
            let mut e = Engine::new(geo, c4engine::EvalWeights::tuned(geo), HASH_MB);
            e.set_book(Some(Book::builtin()));
            // Measured pie and swap results: the switch and the opening.
            e.set_swap_table(Some(c4engine::swaptable::SwapTable::builtin()));
            // The size's built-in network where it has one (9x9, 10x10).
            e.set_eval(c4engine::search::EvalKind::Net);
            // `ponder` searches the opponent's position (every reply).
            e.set_ponder(PonderMode::On);
            e
        });
        f(engine)
    })
}

fn seat_name(s: Seat) -> &'static str {
    match s {
        Seat::First => "first",
        Seat::Second => "second",
    }
}

fn color_name(c: Color) -> &'static str {
    match c {
        Color::Red => "red",
        Color::Yellow => "yellow",
    }
}

fn state_json(game: &Game) -> String {
    let b = &game.board;
    let geo = b.geometry();
    let drops: Vec<String> = game
        .log
        .iter()
        .filter_map(|a| match a {
            Action::Drop(c) => Some((c + 1).to_string()),
            _ => None,
        })
        .collect();
    let legal: Vec<String> = game
        .legal_actions()
        .iter()
        .map(|a| quote(&a.to_string()))
        .collect();
    let outcome = match game.outcome() {
        None => "null".to_string(),
        Some(Outcome::Draw) => "{\"winner\":null,\"color\":null}".to_string(),
        Some(Outcome::Win(seat)) => format!(
            "{{\"winner\":{},\"color\":{}}}",
            quote(seat_name(seat)),
            quote(color_name(game.color_of(seat)))
        ),
    };
    let swapped = match game.swapped {
        None => "null",
        Some(true) => "true",
        Some(false) => "false",
    };
    let mut s = String::new();
    let _ = write!(
        s,
        "{{\"ok\":true,\"rows\":{},\"cols\":{},\"rule\":{},\"plies\":{},\"drops\":[{}],\
         \"swapped\":{},\"decision\":{},\"seatToAct\":{},\"colorToMove\":{},\
         \"firstColor\":{},\"legal\":[{}],\"outcome\":{}}}",
        geo.rows,
        geo.cols,
        quote(&game.rule.to_string()),
        b.plies(),
        drops.join(","),
        swapped,
        game.decision_pending(),
        quote(seat_name(game.seat_to_act())),
        quote(color_name(b.side_to_move())),
        quote(color_name(game.color_of(Seat::First))),
        legal.join(","),
        outcome
    );
    s
}

/// Search limits from a game clock, kept under [`MAX_MS`].
fn clock_limits(clock: &Clock, game: &Game) -> Limits {
    let mut limits = clock.limits(&game.board, Duration::from_millis(CLOCK_OVERHEAD_MS));
    let cap = Duration::from_millis(MAX_MS);
    limits.time = limits.time.map(|t| t.min(cap));
    limits.soft = limits.soft.map(|t| t.min(cap));
    limits
}

fn think_json(game: &Game, limits: Limits) -> Result<String, String> {
    if game.outcome().is_some() {
        return Err("the game is over".into());
    }
    let geo = game.board.geometry();
    let budget = limits.time.map_or(0, |t| t.as_millis());
    let choice = with_engine(geo, |e| choose_action(e, game, limits));
    let mut s = String::new();
    let _ = write!(
        s,
        "{{\"ok\":true,\"action\":{},\"budgetMs\":{},\"note\":{},\"source\":{}",
        quote(&choice.action.to_string()),
        budget,
        quote(&choice.note),
        quote(if choice.info.is_some() {
            "search"
        } else {
            "book"
        })
    );
    if let Some(info) = &choice.info {
        let pv: Vec<String> = info.pv.iter().map(|c| (c + 1).to_string()).collect();
        let _ = write!(
            s,
            ",\"score\":{},\"scoreText\":{},\"depth\":{},\"nodes\":{},\"ms\":{},\"solved\":{},\"proven\":{},\"pv\":[{}]",
            info.score,
            quote(&describe_score(info.score, game.board.plies())),
            info.depth,
            info.nodes,
            info.elapsed.as_millis(),
            info.solved,
            info.proven.map_or("null".to_string(), |v| quote(v.name())),
            pv.join(",")
        );
    }
    s.push('}');
    Ok(s)
}

/// `SIZE MS DROPS...` -> the board after those drops, and the time.
fn board_from(args: &[&str]) -> Result<(Board, u64), String> {
    let size = args.first().ok_or("missing board size")?;
    let geo = Geometry::parse(size)?;
    let t = args.get(1).ok_or("missing time in milliseconds")?;
    let ms = t
        .parse::<u64>()
        .map_err(|_| format!("bad time '{t}'"))?
        .clamp(1, MAX_MS);
    let mut b = Board::new(geo);
    for (i, a) in args[2..].iter().enumerate() {
        if b.is_over() {
            return Err(format!("drop {} ({a}): the game is already over", i + 1));
        }
        let col = match a.parse::<usize>() {
            Ok(c) if (1..=geo.cols).contains(&c) => c - 1,
            _ => return Err(format!("bad drop '{a}': a column 1-{}", geo.cols)),
        };
        b.play_checked(col)
            .map_err(|e| format!("drop {} ({a}): {e}", i + 1))?;
    }
    Ok((b, ms))
}

/// The scale between search scores and winning chances, `sigmoid(k *
/// score)`: the fitted scale stored with each size's network (9x9, 10x10;
/// `div / (127 * 64)` in `engine/nets`), and about the same for the classic
/// evaluation on the other sizes.
fn win_scale(geo: Geometry) -> f64 {
    match (geo.rows, geo.cols) {
        (9, 9) => 0.0022,
        (10, 10) => 0.0017,
        _ => 0.002,
    }
}

/// Winning chances for a result: 1, 0.5 or 0.
fn result_win(result: &str) -> f64 {
    match result {
        "win" => 1.0,
        "draw" => 0.5,
        _ => 0.0,
    }
}

fn analyse_json(b: &Board, ms: u64) -> String {
    let plies = b.plies();
    let to_move = color_name(b.side_to_move());
    if b.is_over() {
        // The side to move didn't make the last move: a four is theirs to
        // have lost.
        let result = if b.winner().is_some() { "loss" } else { "draw" };
        return format!(
            "{{\"ok\":true,\"plies\":{plies},\"colorToMove\":{},\"over\":true,\"result\":{},\"win\":{}}}",
            quote(to_move),
            quote(result),
            result_win(result)
        );
    }
    let geo = b.geometry();
    let limits = Limits {
        time: Some(Duration::from_millis(ms)),
        ..Default::default()
    };
    let info = with_engine(geo, |e| e.search(b, limits));
    let result: Option<&str> = if is_mate_score(info.score) {
        Some(if info.score > 0 { "win" } else { "loss" })
    } else if let Some(v) = info.proven {
        Some(v.name())
    } else if info.solved {
        Some(if info.score > 0 {
            "win"
        } else if info.score < 0 {
            "loss"
        } else {
            "draw"
        })
    } else {
        None
    };
    let win = match result {
        Some(r) => result_win(r),
        None => 1.0 / (1.0 + (-win_scale(geo) * info.score as f64).exp()),
    };
    let pv: Vec<String> = info.pv.iter().map(|c| (c + 1).to_string()).collect();
    let best = info
        .best_move
        .map_or("null".to_string(), |c| (c + 1).to_string());
    format!(
        "{{\"ok\":true,\"plies\":{plies},\"colorToMove\":{},\"over\":false,\"best\":{best},\
         \"score\":{},\"scoreText\":{},\"result\":{},\"win\":{:.4},\"depth\":{},\"ms\":{},\"pv\":[{}]}}",
        quote(to_move),
        info.score,
        quote(&describe_score(info.score, plies)),
        result.map_or("null".to_string(), quote),
        win,
        info.depth,
        info.elapsed.as_millis(),
        pv.join(",")
    )
}

/// A JSON string literal.
fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_of_an_empty_board() {
        let s = run("state 9x9 swap");
        assert!(s.starts_with("{\"ok\":true"), "{s}");
        assert!(s.contains("\"rows\":9,\"cols\":9"), "{s}");
        assert!(s.contains("\"seatToAct\":\"first\""), "{s}");
        assert!(s.contains("\"outcome\":null"), "{s}");
    }

    #[test]
    fn swap_decision_comes_after_three_discs() {
        let s = run("state 9x9 swap 5 5 4");
        assert!(s.contains("\"decision\":true"), "{s}");
        assert!(s.contains("\"seatToAct\":\"second\""), "{s}");
        assert!(s.contains("\"legal\":[\"swap\",\"keep\"]"), "{s}");
        let s = run("state 9x9 swap 5 5 4 swap");
        assert!(s.contains("\"swapped\":true"), "{s}");
        assert!(s.contains("\"firstColor\":\"yellow\""), "{s}");
        // Yellow moves next, and after the switch the first player holds Yellow.
        assert!(s.contains("\"seatToAct\":\"first\""), "{s}");
    }

    #[test]
    fn a_win_is_reported_for_the_seat() {
        let s = run("state 6x7 none 1 2 1 2 1 2 1");
        assert!(
            s.contains("\"outcome\":{\"winner\":\"first\",\"color\":\"red\"}"),
            "{s}"
        );
        assert!(s.contains("\"legal\":[]"), "{s}");
    }

    #[test]
    fn bad_input_is_an_error_not_a_panic() {
        for cmd in [
            "",
            "dance",
            "state 3x3 none",
            "state 9x9 tango",
            "state 6x7 none 8",
            "state 6x7 none swap",
            "think 6x7 none soon",
            "state 6x7 none 1 1 1 1 1 1 1",
        ] {
            let s = run(cmd);
            assert!(s.starts_with("{\"ok\":false,\"error\":"), "{cmd}: {s}");
        }
    }

    #[test]
    fn think_answers_from_book_or_search() {
        for (size, rule, actions) in [
            ("6x7", "none", ""),
            ("9x9", "swap", ""),
            ("9x9", "swap", "5 5 4"),
            ("10x10", "pie", "6"),
            ("8x9", "none", "5 5 5 4 6"),
        ] {
            let s = run(&format!("think {size} {rule} 50 {actions}"));
            assert!(s.starts_with("{\"ok\":true,\"action\":"), "{s}");
            // The action it gives is legal.
            let action = s.split('"').nth(5).unwrap();
            let next = run(&format!("state {size} {rule} {actions} {action}"));
            assert!(next.starts_with("{\"ok\":true"), "{action}: {next}");
        }
    }

    #[test]
    fn clock_answers_within_the_bank() {
        for (size, rule, clock, actions) in [
            ("9x9", "swap", "60+5", "1 9 1 keep 5 5"),
            ("10x10", "none", "30", "6 6 5"),
            ("6x7", "pie", "0.5+0", "4 keep"),
        ] {
            let s = run(&format!("clock {size} {rule} {clock} {actions}"));
            assert!(s.starts_with("{\"ok\":true,\"action\":"), "{s}");
            let budget: f64 = s
                .split("\"budgetMs\":")
                .nth(1)
                .and_then(|t| t.split(',').next())
                .and_then(|t| t.parse().ok())
                .expect("budgetMs");
            let bank = clock.split('+').next().unwrap().parse::<f64>().unwrap() * 1000.0;
            assert!(budget <= bank, "{size} {clock}: budget {budget} ms > bank");
        }
        for cmd in [
            "clock",
            "clock 9x9 swap",
            "clock 9x9 swap soon",
            "clock 9x9 swap 60 99",
        ] {
            let s = run(cmd);
            assert!(s.starts_with("{\"ok\":false,\"error\":"), "{cmd}: {s}");
        }
    }

    #[test]
    fn ponder_slices_continue_and_feed_the_next_search() {
        run("new");
        // Opponent (Yellow) to move after 1 drop on 9x9 with no opening rule.
        let a = run("ponder 9x9 none 40 5 4 5 4 6");
        assert!(a.contains("\"pondering\":true"), "{a}");
        let depth = |s: &str| -> u32 {
            s.split("\"depth\":")
                .nth(1)
                .and_then(|t| t.split(',').next())
                .and_then(|t| t.parse().ok())
                .expect("depth")
        };
        let mut last = depth(&a);
        for _ in 0..3 {
            let b = run("ponder 9x9 none 40 5 4 5 4 6");
            let d = depth(&b);
            assert!(d >= last, "slices go no shallower: {last} then {d}");
            last = d;
        }
        let t = run("think 9x9 none 50 5 4 5 4 6 6");
        assert!(t.starts_with("{\"ok\":true,\"action\":"), "{t}");
        let over = run("ponder 6x7 none 20 1 2 1 2 1 2 1");
        assert!(over.starts_with("{\"ok\":false"), "{over}");
        assert!(run("ponder 9x9 none soon").starts_with("{\"ok\":false"));
    }

    #[test]
    fn think_takes_the_win() {
        let s = run("think 6x7 none 200 1 2 1 2 1 2");
        assert!(s.contains("\"action\":\"1\""), "{s}");
    }

    #[test]
    fn the_buffer_interface_round_trips() {
        let cmd = b"version";
        let p = c4_input(cmd.len());
        // SAFETY: c4_input just made room for exactly cmd.len() bytes.
        unsafe { std::ptr::copy_nonoverlapping(cmd.as_ptr(), p, cmd.len()) };
        let n = c4_run(cmd.len());
        // SAFETY: c4_output points at the n-byte answer of the last run.
        let out = unsafe { std::slice::from_raw_parts(c4_output(), n) };
        let out = std::str::from_utf8(out).unwrap();
        assert!(out.contains("\"bookPositions\":"), "{out}");
    }

    #[test]
    fn analyse_finds_the_win_and_reads_finished_boards() {
        // Red to move with three in column 1: the win, proven.
        let s = run("analyse 6x7 200 1 2 1 2 1 2");
        assert!(s.contains("\"best\":1"), "{s}");
        assert!(s.contains("\"result\":\"win\""), "{s}");
        assert!(s.contains("\"win\":1.0000"), "{s}");
        assert!(s.contains("\"colorToMove\":\"red\""), "{s}");
        // After the four: Yellow to move has lost.
        let s = run("analyse 6x7 50 1 2 1 2 1 2 1");
        assert!(
            s.contains("\"over\":true,\"result\":\"loss\",\"win\":0"),
            "{s}"
        );
        // An open position: chances between 0 and 1, a legal best column.
        let s = run("analyse 9x9 50 5 5 4");
        assert!(s.contains("\"over\":false"), "{s}");
        let win: f64 = s
            .split("\"win\":")
            .nth(1)
            .and_then(|t| t.split(',').next())
            .and_then(|t| t.parse().ok())
            .expect("win");
        assert!((0.0..=1.0).contains(&win), "{s}");
        for cmd in [
            "analyse",
            "analyse 9x9",
            "analyse 9x9 soon",
            "analyse 6x7 50 8",
            "analyse 6x7 50 1 2 1 2 1 2 1 3",
        ] {
            let s = run(cmd);
            assert!(s.starts_with("{\"ok\":false,\"error\":"), "{cmd}: {s}");
        }
    }

    #[test]
    fn quote_escapes() {
        assert_eq!(quote("a\"b\\c\nd\u{1}"), "\"a\\\"b\\\\c\\nd\\u0001\"");
    }
}
