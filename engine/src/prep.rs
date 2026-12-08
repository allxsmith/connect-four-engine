//! Preparing for one opponent: learn the lines an opponent plays from their
//! past games, and steer our own play into the spots where they go wrong.
//!
//! An opponent's past games (a [`GameLine`] each) give a model of their
//! play: for every position where they had to act, the actions they chose
//! and how often. An engine opponent that played a position once will often
//! play it the same way again, and a good opening book can lead the game
//! back to that position on purpose.
//!
//! The prep is built by a search over the tree of positions those games
//! reached ([`build`]). Every position is scored as our expected result (1 a
//! win, 1/2 a draw, 0 a loss):
//!
//! * off the opponent's known lines, from the opening book or a fixed
//!   search, assuming good play from both sides (`sigmoid(k * score)` for a
//!   search score, the same scale as the extension's game review);
//! * where the opponent is to act and has been seen here, from the actions
//!   they chose, each weighted by how often they chose it, with some weight
//!   always left on good play (`prior / (seen + prior)`), so one game is a
//!   hint and five agreeing games are close to a certainty;
//! * where we are to act, from our best action, judged the same way.
//!
//! Where the best action differs from the action we would play anyway and
//! is worth at least `margin` more, and it costs at most `risk` if the
//! opponent does not play as before, the prep keeps it ([`Prep`]). The
//! engine plays the prep's action before consulting its book
//! ([`choose_action`]); everywhere else it plays as usual.
//!
//! Under the pie and swap rules the opening discs and the switch decision
//! are actions like any other, so the prep can also choose an opening whose
//! switch decision the opponent has got wrong before, or switch (or keep)
//! where their opening is known to favour one side.

use crate::board::{Board, Color, Geometry};
use crate::book::{canonical_key, engine_score, Book, BookScore};
use crate::opening::{self, Action, Choice, Game, OpeningRule, Outcome, Seat};
use crate::search::{mate_distance, Engine, Limits};
use crate::selfplay::Rng;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::Arc;

/// Added to a position's key when the switch decision is pending, so the
/// decision and the drop that follows it are different nodes.
const DECISION_SALT: u64 = 0x5bd1_e995_9e37_79b9;

/// The scale between search scores and winning chances, `sigmoid(k * score)`,
/// as in the web build's game review.
pub fn win_scale(geo: Geometry) -> f64 {
    match (geo.rows, geo.cols) {
        (9, 9) => 0.0022,
        (10, 10) => 0.0017,
        _ => 0.002,
    }
}

/// One finished game against the opponent.
#[derive(Clone, Debug, PartialEq)]
pub struct GameLine {
    pub geo: Geometry,
    pub rule: OpeningRule,
    /// The opponent's seat (`First` started as Red).
    pub opp: Seat,
    pub actions: Vec<Action>,
    /// Where the game came from (a BGA table number, say).
    pub tag: String,
}

impl GameLine {
    /// One line of a games file:
    /// `SIZE RULE opp=first|second [table=TAG] ACTIONS...`, where an action
    /// is a column from 1, `swap` or `keep`. `#` starts a comment.
    pub fn parse(line: &str) -> Result<Option<GameLine>, String> {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            return Ok(None);
        }
        let mut words = line.split_whitespace();
        let geo = Geometry::parse(words.next().ok_or("missing board size")?)?;
        let rule = OpeningRule::parse(words.next().ok_or("missing opening rule")?)?;
        let mut opp = None;
        let mut tag = String::new();
        let mut actions = vec![];
        for w in words {
            if let Some(s) = w.strip_prefix("opp=") {
                opp = Some(match s {
                    "first" => Seat::First,
                    "second" => Seat::Second,
                    _ => return Err(format!("opp= must be first or second, not '{s}'")),
                });
            } else if let Some(t) = w.strip_prefix("table=") {
                tag = t.to_string();
            } else {
                actions.push(parse_action(w, geo.cols)?);
            }
        }
        let opp = opp.ok_or("missing opp=first or opp=second")?;
        let g = GameLine {
            geo,
            rule,
            opp,
            actions,
            tag,
        };
        g.replay()?;
        Ok(Some(g))
    }

    /// Replay the game from the start, checking every action is legal.
    pub fn replay(&self) -> Result<Game, String> {
        let mut game = Game::new(self.geo, self.rule);
        for (i, &a) in self.actions.iter().enumerate() {
            game.apply(a)
                .map_err(|e| format!("action {} ({a}): {e}", i + 1))?;
        }
        Ok(game)
    }
}

impl fmt::Display for GameLine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} {} opp={}",
            self.geo,
            self.rule,
            if self.opp == Seat::First {
                "first"
            } else {
                "second"
            }
        )?;
        if !self.tag.is_empty() {
            write!(f, " table={}", self.tag)?;
        }
        for a in &self.actions {
            write!(f, " {a}")?;
        }
        Ok(())
    }
}

pub fn parse_action(w: &str, cols: usize) -> Result<Action, String> {
    match w.to_ascii_lowercase().as_str() {
        "swap" | "switch" => Ok(Action::Swap),
        "keep" => Ok(Action::Keep),
        s => {
            let c: usize = s.parse().map_err(|_| format!("bad action '{w}'"))?;
            if c == 0 || c > cols {
                return Err(format!("column {c} is off a {cols}-column board"));
            }
            Ok(Action::Drop(c - 1))
        }
    }
}

/// Read a games file (one [`GameLine`] per line).
pub fn read_games(text: &str) -> Result<Vec<GameLine>, String> {
    let mut out = vec![];
    for (i, line) in text.lines().enumerate() {
        if let Some(g) = GameLine::parse(line).map_err(|e| format!("line {}: {e}", i + 1))? {
            out.push(g);
        }
    }
    Ok(out)
}

/// Turn a BGA replay log into a game. `log` is the log's text, oldest move
/// first ("NAME plays a disc in column 4", "NAME swaps colours" or "NAME
/// keeps ..."); `opponent` names the opponent (any of several account
/// names); `first` names whoever placed the first disc, or `None` to read it
/// from the log.
pub fn from_bga_log(
    log: &str,
    geo: Geometry,
    rule: OpeningRule,
    opponent: &[String],
    tag: &str,
) -> Result<GameLine, String> {
    let is_opp = |name: &str| opponent.iter().any(|o| o.eq_ignore_ascii_case(name.trim()));
    let mut actions = vec![];
    let mut first_name: Option<String> = None;
    for line in log.lines() {
        let line = line.trim();
        if let Some(i) = line.find(" plays a disc in column ") {
            let name = &line[..i];
            let col: usize = line[i + " plays a disc in column ".len()..]
                .split(|c: char| !c.is_ascii_digit())
                .next()
                .unwrap_or("")
                .parse()
                .map_err(|_| format!("no column in '{line}'"))?;
            if first_name.is_none() {
                first_name = Some(name.to_string());
            }
            actions.push(parse_action(&col.to_string(), geo.cols)?);
        } else {
            let lower = line.to_ascii_lowercase();
            if lower.contains("swap") || lower.contains("switch") {
                actions.push(Action::Swap);
            } else if lower.contains(" keep") {
                actions.push(Action::Keep);
            }
        }
    }
    let first = first_name.ok_or("no moves found in the log")?;
    // Under pie or swap with no decision line in the log, the second player
    // kept their colour (dropping a disc means keeping).
    let n = rule.opening_drops() as usize;
    if n > 0 && actions.len() > n && !matches!(actions[n], Action::Swap | Action::Keep) {
        actions.insert(n, Action::Keep);
    }
    let g = GameLine {
        geo,
        rule,
        opp: if is_opp(&first) {
            Seat::First
        } else {
            Seat::Second
        },
        actions,
        tag: tag.to_string(),
    };
    g.replay()?;
    Ok(g)
}

/// How a position stands to its canonical orientation (see
/// [`canonical_key`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Orient {
    Same,
    Mirrored,
    /// The position is its own mirror image, so a drop and its mirror
    /// image are the same action.
    Symmetric,
}

/// The key of a node: the position (mirror images share a key) and whether
/// the switch decision is pending there.
fn node_key(game: &Game) -> (u64, Orient) {
    let b = &game.board;
    let (h, hm) = (b.hash(), b.mirrored().hash());
    let (k, orient) = if h == hm {
        (h, Orient::Symmetric)
    } else if h < hm {
        (h, Orient::Same)
    } else {
        (hm, Orient::Mirrored)
    };
    debug_assert_eq!(k, canonical_key(b).0);
    if game.decision_pending() {
        (k ^ DECISION_SALT, Orient::Same)
    } else {
        (k, orient)
    }
}

/// An action in canonical orientation (for a symmetric position, the
/// left-hand one of a drop and its mirror image).
fn canonical_action(a: Action, orient: Orient, cols: usize) -> Action {
    match (a, orient) {
        (Action::Drop(c), Orient::Mirrored) => Action::Drop(cols - 1 - c),
        (Action::Drop(c), Orient::Symmetric) => Action::Drop(c.min(cols - 1 - c)),
        (a, _) => a,
    }
}

/// An action back in the position's own orientation.
fn own_action(a: Action, orient: Orient, cols: usize) -> Action {
    match (a, orient) {
        (Action::Drop(c), Orient::Mirrored) => Action::Drop(cols - 1 - c),
        (a, _) => a,
    }
}

/// What the opponent did where they had to act.
#[derive(Clone, Debug, Default)]
pub struct Model {
    /// Node key -> (action in canonical orientation, times seen).
    seen: HashMap<u64, Vec<(Action, u32)>>,
    /// Every node the games passed through, whoever was to act.
    lines: HashSet<u64>,
    pub games: usize,
}

impl Model {
    pub fn from_games(games: &[GameLine], geo: Geometry, rule: OpeningRule) -> Model {
        let mut m = Model::default();
        for g in games.iter().filter(|g| g.geo == geo && g.rule == rule) {
            m.games += 1;
            let mut game = Game::new(geo, rule);
            for &a in &g.actions {
                let (key, mirrored) = node_key(&game);
                m.lines.insert(key);
                if game.seat_to_act() == g.opp {
                    let ca = canonical_action(a, mirrored, geo.cols);
                    let v = m.seen.entry(key).or_default();
                    match v.iter_mut().find(|(x, _)| *x == ca) {
                        Some((_, n)) => *n += 1,
                        None => v.push((ca, 1)),
                    }
                }
                if game.apply(a).is_err() {
                    break;
                }
            }
            m.lines.insert(node_key(&game).0);
        }
        m
    }

    /// The opponent's actions here, in the position's own orientation.
    pub fn actions(&self, game: &Game) -> Vec<(Action, u32)> {
        let (key, mirrored) = node_key(game);
        let cols = game.board.geometry().cols;
        self.seen
            .get(&key)
            .map(|v| {
                v.iter()
                    .map(|&(a, n)| (own_action(a, mirrored, cols), n))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The opponent's most frequent action here (ties: the first seen).
    pub fn favourite(&self, game: &Game) -> Option<Action> {
        self.actions(game)
            .into_iter()
            .fold(None, |best: Option<(Action, u32)>, (a, n)| match best {
                Some((_, bn)) if bn >= n => best,
                _ => Some((a, n)),
            })
            .map(|(a, _)| a)
    }

    pub fn on_lines(&self, game: &Game) -> bool {
        self.lines.contains(&node_key(game).0)
    }

    pub fn positions(&self) -> usize {
        self.seen.len()
    }
}

/// One prepared action.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PrepEntry {
    /// Canonical orientation.
    pub action: Action,
    /// Our expected result with the prepared action, given the model.
    pub value: f64,
    /// Our expected result with the action we would have played anyway.
    pub base: f64,
    pub ply: u32,
}

/// Prepared actions for one opponent, one board size and opening rule.
#[derive(Clone, Debug)]
pub struct Prep {
    pub geo: Geometry,
    pub rule: OpeningRule,
    entries: HashMap<u64, PrepEntry>,
}

const PREP_MAGIC: &str = "C4PREP1";

impl Prep {
    pub fn new(geo: Geometry, rule: OpeningRule) -> Prep {
        Prep {
            geo,
            rule,
            entries: HashMap::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The prepared action for the side to act, if any.
    pub fn action(&self, game: &Game) -> Option<(Action, PrepEntry)> {
        if game.board.geometry() != self.geo || game.rule != self.rule {
            return None;
        }
        let (key, mirrored) = node_key(game);
        let e = self.entries.get(&key)?;
        let a = own_action(e.action, mirrored, self.geo.cols);
        game.legal_actions().contains(&a).then_some((a, *e))
    }

    fn insert(&mut self, game: &Game, a: Action, value: f64, base: f64) {
        let (key, mirrored) = node_key(game);
        self.entries.insert(
            key,
            PrepEntry {
                action: canonical_action(a, mirrored, self.geo.cols),
                value,
                base,
                ply: game.board.plies(),
            },
        );
    }

    /// A small text file: a header line, then `KEY ACTION VALUE BASE PLY`.
    pub fn to_text(&self) -> String {
        let mut keys: Vec<&u64> = self.entries.keys().collect();
        keys.sort();
        let mut out = format!(
            "{PREP_MAGIC} {} {} {:016x}\n",
            self.geo,
            self.rule,
            crate::book::key_fingerprint()
        );
        for k in keys {
            let e = &self.entries[k];
            out.push_str(&format!(
                "{k:016x} {} {:.4} {:.4} {}\n",
                e.action, e.value, e.base, e.ply
            ));
        }
        out
    }

    pub fn from_text(text: &str) -> Result<Prep, String> {
        let mut lines = text.lines();
        let head: Vec<&str> = lines.next().unwrap_or("").split_whitespace().collect();
        if head.len() != 4 || head[0] != PREP_MAGIC {
            return Err("not a prep file".into());
        }
        let geo = Geometry::parse(head[1])?;
        let rule = OpeningRule::parse(head[2])?;
        if u64::from_str_radix(head[3], 16) != Ok(crate::book::key_fingerprint()) {
            return Err("prep file was built with other position keys".into());
        }
        let mut p = Prep::new(geo, rule);
        for (i, line) in lines.enumerate() {
            let w: Vec<&str> = line.split_whitespace().collect();
            if w.is_empty() {
                continue;
            }
            let bad = || format!("prep file line {}: bad entry", i + 2);
            if w.len() != 5 {
                return Err(bad());
            }
            let key = u64::from_str_radix(w[0], 16).map_err(|_| bad())?;
            p.entries.insert(
                key,
                PrepEntry {
                    action: parse_action(w[1], geo.cols)?,
                    value: w[2].parse().map_err(|_| bad())?,
                    base: w[3].parse().map_err(|_| bad())?,
                    ply: w[4].parse().map_err(|_| bad())?,
                },
            );
        }
        Ok(p)
    }

    pub fn load(path: &str) -> Result<Prep, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))?;
        Prep::from_text(&text)
    }

    pub fn save(&self, path: &str) -> Result<(), String> {
        std::fs::write(path, self.to_text()).map_err(|e| format!("cannot write {path}: {e}"))
    }
}

/// The engine's action with a prep: the prepared action where there is one,
/// otherwise [`opening::choose_action`] as usual.
pub fn choose_action(
    engine: &mut Engine,
    prep: Option<&Prep>,
    game: &Game,
    limits: Limits,
) -> Choice {
    if let Some((a, e)) = prep.and_then(|p| p.action(game)) {
        return Choice {
            action: a,
            info: None,
            note: format!(
                "prep: expected {:.0}% against this opponent, {:.0}% without the prep",
                100.0 * e.value,
                100.0 * e.base
            ),
        };
    }
    opening::choose_action(engine, game, limits)
}

/// Settings for [`build`].
#[derive(Clone, Debug)]
pub struct PrepConfig {
    /// Search limit for positions the book does not cover.
    pub limits: Limits,
    /// Weight left on good play where the opponent has been seen:
    /// `prior / (seen + prior)`.
    pub prior: f64,
    /// Keep a prepared action only if it is worth this much more (expected
    /// result, 0 to 1) than the action we would play anyway.
    pub margin: f64,
    /// ... and costs at most this much if the opponent plays well instead.
    pub risk: f64,
    /// Prepare no deeper than this many discs.
    pub max_ply: u32,
}

impl Default for PrepConfig {
    fn default() -> Self {
        PrepConfig {
            limits: Limits {
                nodes: Some(400_000),
                ..Default::default()
            },
            prior: 1.0,
            margin: 0.03,
            risk: 0.06,
            max_ply: 30,
        }
    }
}

/// Builds a [`Prep`] for one seat: we play `us`.
struct Builder<'a> {
    cfg: &'a PrepConfig,
    model: &'a Model,
    book: Option<Arc<Book>>,
    engine: &'a mut Engine,
    us: Seat,
    /// Node key -> winning chances of the side to move (good play).
    statics: HashMap<u64, f64>,
    /// (node key, our colour is Red) -> our value with the model.
    memo: HashMap<(u64, bool), f64>,
    prep: &'a mut Prep,
    searches: u64,
}

/// Our expected result in a finished game.
fn result_for(o: Outcome, us: Seat) -> f64 {
    match o {
        Outcome::Draw => 0.5,
        Outcome::Win(s) if s == us => 1.0,
        Outcome::Win(_) => 0.0,
    }
}

fn chances_of(score: BookScore, plies: u32, geo: Geometry) -> f64 {
    match score {
        BookScore::Win(_) => 1.0,
        BookScore::Loss(_) => 0.0,
        BookScore::Draw => 0.5,
        BookScore::Eval(_) => {
            let s = engine_score(score, plies);
            1.0 / (1.0 + (-win_scale(geo) * s as f64).exp())
        }
    }
}

impl Builder<'_> {
    /// Winning chances of the side to move (Yellow at a pending decision),
    /// from the book or a search.
    fn side_chances(&mut self, game: &Game) -> f64 {
        let key = canonical_key(&game.board).0;
        if let Some(&p) = self.statics.get(&key) {
            return p;
        }
        let b = &game.board;
        let geo = b.geometry();
        let p = if let Some(e) = self.book.as_ref().and_then(|bk| bk.entry(b)) {
            chances_of(e.score, b.plies(), geo)
        } else {
            self.engine.clear();
            let info = self.engine.search(b, self.cfg.limits);
            self.searches += 1;
            match mate_distance(info.score, b.plies()) {
                Some(_) if info.score > 0 => 1.0,
                Some(_) => 0.0,
                None if info.solved && info.score == 0 => 0.5,
                None => 1.0 / (1.0 + (-win_scale(geo) * info.score as f64).exp()),
            }
        };
        self.statics.insert(key, p);
        p
    }

    /// Our expected result if both sides play well from here.
    fn good_play(&mut self, game: &Game) -> f64 {
        if let Some(o) = game.outcome() {
            return result_for(o, self.us);
        }
        if game.decision_pending() {
            // The second seat takes whichever colour is better; Yellow is to move.
            let p_yellow = self.side_chances(game);
            let best = p_yellow.max(1.0 - p_yellow);
            return if self.us == Seat::Second {
                best
            } else {
                1.0 - best
            };
        }
        let left = game.rule.opening_drops().saturating_sub(game.board.plies());
        if left > 0 {
            // The first seat places the rest to make the switch a coin toss,
            // and the second seat then takes the better colour.
            let red = self
                .book
                .as_ref()
                .and_then(|bk| bk.balanced_plan(&game.board, left))
                .map(|(_, red)| chances_of(red, game.rule.opening_drops(), game.board.geometry()))
                .unwrap_or(0.5);
            let first = red.min(1.0 - red);
            return if self.us == Seat::First {
                first
            } else {
                1.0 - first
            };
        }
        let p = self.side_chances(game);
        if game.color_of(self.us) == game.board.side_to_move() {
            p
        } else {
            1.0 - p
        }
    }

    /// Our expected result with the opponent modelled from their games.
    fn value(&mut self, game: &Game) -> f64 {
        if let Some(o) = game.outcome() {
            return result_for(o, self.us);
        }
        if game.board.plies() > self.cfg.max_ply || !self.model.on_lines(game) {
            return self.good_play(game);
        }
        let us_red = game.swapped == Some(true) && self.us == Seat::Second
            || game.swapped != Some(true) && self.us == Seat::First;
        let memo_key = (node_key(game).0, us_red);
        if let Some(&v) = self.memo.get(&memo_key) {
            return v;
        }
        let v = if game.seat_to_act() != self.us {
            let seen = self.model.actions(game);
            let n: u32 = seen.iter().map(|&(_, n)| n).sum();
            let total = n as f64 + self.cfg.prior;
            let mut v = self.cfg.prior / total * self.good_play(game);
            for (a, k) in seen {
                let mut child = game.clone();
                child.apply(a).expect("seen action is legal");
                v += k as f64 / total * self.value(&child);
            }
            v
        } else {
            self.our_choice(game)
        };
        self.memo.insert(memo_key, v);
        v
    }

    /// Our best action here; records it in the prep when it beats the
    /// action we would play anyway by enough.
    fn our_choice(&mut self, game: &Game) -> f64 {
        let mut options = vec![];
        for a in game.legal_actions() {
            let mut child = game.clone();
            child.apply(a).expect("legal");
            let plain = self.good_play(&child);
            let modelled = self.value(&child);
            options.push((a, plain, modelled));
        }
        // What we would play anyway: the best action with good play from
        // both sides (ties: the first, which is the book's order of columns).
        let (base_a, base_plain, base_val) = options
            .iter()
            .copied()
            .fold(None, |best: Option<(Action, f64, f64)>, o| match best {
                Some(b) if b.1 >= o.1 => Some(b),
                _ => Some(o),
            })
            .expect("a game that is not over has an action");
        let best = options
            .iter()
            .copied()
            .filter(|&(_, plain, _)| plain >= base_plain - self.cfg.risk)
            .fold(None, |best: Option<(Action, f64, f64)>, o| match best {
                Some(b) if b.2 >= o.2 => Some(b),
                _ => Some(o),
            })
            .expect("the base action qualifies");
        if best.0 != base_a && best.2 >= base_val + self.cfg.margin {
            self.prep.insert(game, best.0, best.2, base_val);
            best.2
        } else {
            base_val
        }
    }
}

/// Build the prep for one board size and opening rule, for both seats.
pub fn build(
    games: &[GameLine],
    geo: Geometry,
    rule: OpeningRule,
    engine: &mut Engine,
    cfg: &PrepConfig,
) -> (Prep, Model, BuildStats) {
    let model = Model::from_games(games, geo, rule);
    let mut prep = Prep::new(geo, rule);
    let book = engine.book().map(|b| Arc::new(b.clone()));
    let mut stats = BuildStats::default();
    for us in [Seat::First, Seat::Second] {
        let mut b = Builder {
            cfg,
            model: &model,
            book: book.clone(),
            engine: &mut *engine,
            us,
            statics: HashMap::new(),
            memo: HashMap::new(),
            prep: &mut prep,
            searches: 0,
        };
        let root = Game::new(geo, rule);
        let v = b.value(&root);
        let plain = b.good_play(&root);
        stats.searches += b.searches;
        stats.seats.push((us, v, plain));
    }
    (prep, model, stats)
}

#[derive(Clone, Debug, Default)]
pub struct BuildStats {
    pub searches: u64,
    /// Per seat: our expected result with the model, and with good play.
    pub seats: Vec<(Seat, f64, f64)>,
}

/// One of the opponent's actions that our search scores as costly.
#[derive(Clone, Debug)]
pub struct Slip {
    pub line: Vec<Action>,
    pub played: Action,
    pub best: Action,
    /// The opponent's expected result after the best and the played action.
    pub before: f64,
    pub after: f64,
    pub times: u32,
}

/// The opponent's costliest actions in their games (cost at least `min_cost`
/// in expected result), worst first, each position once.
pub fn slips(
    games: &[GameLine],
    geo: Geometry,
    rule: OpeningRule,
    engine: &mut Engine,
    limits: Limits,
    min_cost: f64,
) -> Vec<Slip> {
    let model = Model::from_games(games, geo, rule);
    let book = engine.book().map(|b| Arc::new(b.clone()));
    let mut out: Vec<Slip> = vec![];
    let mut done = HashSet::new();
    let cfg = PrepConfig {
        limits,
        ..PrepConfig::default()
    };
    let mut dummy = Prep::new(geo, rule);
    for g in games.iter().filter(|g| g.geo == geo && g.rule == rule) {
        let mut game = Game::new(geo, rule);
        let mut b = Builder {
            cfg: &cfg,
            model: &model,
            book: book.clone(),
            engine: &mut *engine,
            us: g.opp,
            statics: HashMap::new(),
            memo: HashMap::new(),
            prep: &mut dummy,
            searches: 0,
        };
        for (i, &a) in g.actions.iter().enumerate() {
            if game.seat_to_act() == g.opp && done.insert(node_key(&game).0) {
                let mut best = (a, f64::MIN);
                let mut played = 0.0;
                for x in game.legal_actions() {
                    let mut c = game.clone();
                    c.apply(x).expect("legal");
                    let v = b.good_play(&c);
                    if v > best.1 {
                        best = (x, v);
                    }
                    if x == a {
                        played = v;
                    }
                }
                if best.1 - played >= min_cost {
                    out.push(Slip {
                        line: g.actions[..i].to_vec(),
                        played: a,
                        best: best.0,
                        before: best.1,
                        after: played,
                        times: model
                            .actions(&game)
                            .iter()
                            .find(|(x, _)| *x == a)
                            .map(|&(_, n)| n)
                            .unwrap_or(1),
                    });
                }
            }
            if game.apply(a).is_err() {
                break;
            }
        }
    }
    out.sort_by(|x, y| (y.before - y.after).total_cmp(&(x.before - x.after)));
    out
}

/// An opponent for testing a prep: an engine, and optionally the actions
/// seen in the real opponent's games, replayed where the game reaches them.
pub struct Opponent {
    pub engine: Engine,
    pub limits: Limits,
    pub replay: Option<Model>,
    /// Chance of a random legal drop instead of the engine's (0 to 1), to
    /// stand in for an opponent that does not always play the same way.
    pub noise: f64,
    pub rng: Rng,
}

impl Opponent {
    pub fn act(&mut self, game: &Game) -> Action {
        if let Some(a) = self.replay.as_ref().and_then(|m| m.favourite(game)) {
            return a;
        }
        if self.noise > 0.0 && !game.decision_pending() {
            let r = (self.rng.next_u64() >> 11) as f64 / (1u64 << 53) as f64;
            if r < self.noise {
                let moves: Vec<usize> = game
                    .board
                    .legal_moves()
                    .into_iter()
                    .filter(|&c| !losing_drop(&game.board, c))
                    .collect();
                if !moves.is_empty() {
                    return Action::Drop(moves[self.rng.below(moves.len())]);
                }
            }
        }
        opening::choose_action(&mut self.engine, game, self.limits).action
    }
}

/// A drop that hands the other side an immediate win (or misses our own).
fn losing_drop(b: &Board, c: usize) -> bool {
    if b.legal_moves().iter().any(|&m| b.is_winning_move(m)) {
        return !b.is_winning_move(c);
    }
    let mut nb = *b;
    nb.play(c);
    nb.legal_moves().iter().any(|&m| nb.is_winning_move(m))
}

/// Play one game: our engine (with or without a prep) in seat `us`.
pub fn play_vs(
    ours: &mut Engine,
    prep: Option<&Prep>,
    limits: Limits,
    opp: &mut Opponent,
    geo: Geometry,
    rule: OpeningRule,
    us: Seat,
) -> (Outcome, Vec<Action>, u32) {
    let mut game = Game::new(geo, rule);
    ours.clear();
    opp.engine.clear();
    let mut prepped = 0;
    while game.outcome().is_none() {
        let a = if game.seat_to_act() == us {
            let c = choose_action(ours, prep, &game, limits);
            if c.note.starts_with("prep:") {
                prepped += 1;
            }
            c.action
        } else {
            opp.act(&game)
        };
        game.apply(a).expect("legal action");
    }
    (game.outcome().unwrap(), game.log, prepped)
}

/// Colour of a seat at the end of a game log.
pub fn color_in(game: &Game, seat: Seat) -> Color {
    game.color_of(seat)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::eval::EvalWeights;

    fn g9() -> Geometry {
        Geometry::parse("9x9").unwrap()
    }

    #[test]
    fn game_lines_round_trip() {
        let text = "9x9 swap opp=second table=123 5 4 5 swap 6 6 # a comment\n\n";
        let games = read_games(text).unwrap();
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].opp, Seat::Second);
        assert_eq!(games[0].actions[3], Action::Swap);
        let again = GameLine::parse(&games[0].to_string()).unwrap().unwrap();
        assert_eq!(again, games[0]);
        assert!(GameLine::parse("9x9 swap 5 4").is_err(), "needs opp=");
        assert!(
            GameLine::parse("9x9 swap opp=first 5 4 5 6").is_err(),
            "decision first"
        );
    }

    #[test]
    fn bga_log_reads_moves_and_the_switch() {
        let log = "Dad plays a disc in column 5\nDad plays a disc in column 4\n\
                   Dad plays a disc in column 5\nMe swaps colours\n\
                   Dad plays a disc in column 6\nMe plays a disc in column 6\n";
        let g = from_bga_log(log, g9(), OpeningRule::Swap, &["dad".into()], "42").unwrap();
        assert_eq!(g.opp, Seat::First);
        assert_eq!(g.actions.len(), 6);
        assert_eq!(g.actions[3], Action::Swap);
        // No decision line: dropping a disc means keeping.
        let log = "Me plays a disc in column 5\nMe plays a disc in column 4\n\
                   Me plays a disc in column 5\nDad plays a disc in column 6\n";
        let g = from_bga_log(log, g9(), OpeningRule::Swap, &["Dad".into()], "").unwrap();
        assert_eq!(g.opp, Seat::Second);
        assert_eq!(g.actions[3], Action::Keep);
    }

    #[test]
    fn model_counts_mirror_images_together() {
        // Columns 4 and 6 are mirror images on 9 columns.
        let games = read_games(
            "9x9 none opp=second 5 4\n9x9 none opp=second 5 6\n9x9 none opp=second 5 4\n",
        )
        .unwrap();
        let m = Model::from_games(&games, g9(), OpeningRule::Standard);
        let mut game = Game::new(g9(), OpeningRule::Standard);
        game.apply(Action::Drop(4)).unwrap();
        let seen = m.actions(&game);
        assert_eq!(seen.len(), 1, "{seen:?}");
        assert_eq!(seen[0].1, 3);
    }

    #[test]
    fn prep_values_a_known_blunder() {
        // On 6x7 the opponent, second, answered 4 4 3 by dropping in column
        // 1, which lets us make an open three on the bottom row (5) and win.
        // With the model, our expected result as the first player should be
        // (close to) a win, well above the plain value.
        let geo = Geometry::classic();
        let games =
            read_games("6x7 none opp=second 4 4 3 1 5\n6x7 none opp=second 4 4 3 1 5\n").unwrap();
        let mut e = Engine::new(geo, EvalWeights::tuned(geo), 8);
        e.set_book(None);
        let cfg = PrepConfig {
            limits: Limits::depth(8),
            margin: 0.0,
            // Column 3 is a slight concession on its own (depth 8 scores it
            // about 0.40 against 0.52), so allow for that.
            risk: 0.2,
            ..PrepConfig::default()
        };
        let (prep, model, stats) = build(&games, geo, OpeningRule::Standard, &mut e, &cfg);
        assert_eq!(model.games, 2);
        let (seat, with_model, plain) = stats.seats[0];
        assert_eq!(seat, Seat::First);
        assert!(with_model > plain + 0.1, "{with_model} vs {plain}");
        let back = Prep::from_text(&prep.to_text()).unwrap();
        assert_eq!(back.len(), prep.len());
    }
}
