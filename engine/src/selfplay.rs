//! Engine-vs-engine games and matches, used for testing and (later) tuning.

use crate::board::Geometry;
use crate::clock::Clock;
use crate::opening::{choose_action, Action, Game, OpeningRule, Outcome, Seat};
use crate::search::{Engine, Limits};
use std::time::{Duration, Instant};

/// How long each move may take: fixed limits, or a game clock per player.
#[derive(Clone, Copy, Debug)]
pub enum Timing {
    Fixed(Limits),
    Clock(Clock),
}

impl From<Limits> for Timing {
    fn from(l: Limits) -> Timing {
        Timing::Fixed(l)
    }
}

impl From<Clock> for Timing {
    fn from(c: Clock) -> Timing {
        Timing::Clock(c)
    }
}

/// Small, dependency-free xorshift generator for reproducible random openings.
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }
}

#[derive(Clone, Debug)]
pub struct GameRecord {
    pub outcome: Outcome,
    pub actions: Vec<Action>,
    pub plies: u32,
    /// The seat whose clock ran out (it lost the game), if any.
    pub flagged: Option<Seat>,
    /// Thinking time each seat used.
    pub time_used: [Duration; 2],
}

/// A random but sane opening: `n` random drops that do not win or hand over a win.
pub fn random_opening(geo: Geometry, n: u32, rng: &mut Rng) -> Vec<usize> {
    'retry: loop {
        let mut b = crate::board::Board::new(geo);
        let mut moves = vec![];
        for _ in 0..n {
            let legal: Vec<usize> = b
                .legal_moves()
                .into_iter()
                .filter(|&c| {
                    if b.is_winning_move(c) {
                        return false;
                    }
                    let mut nb = b;
                    nb.play(c);
                    !nb.legal_moves().iter().any(|&r| nb.is_winning_move(r))
                })
                .collect();
            if legal.is_empty() {
                continue 'retry;
            }
            let c = legal[rng.below(legal.len())];
            b.play(c);
            moves.push(c);
        }
        return moves;
    }
}

/// Play one game. `engines[0]` sits in the first seat (starts as Red).
/// `forced_opening` drops are played first, in place of the opener's own choice.
/// With a clock, each seat has its own; a seat that runs out of time loses.
pub fn play_game(
    engines: [&mut Engine; 2],
    geo: Geometry,
    rule: OpeningRule,
    timing: impl Into<Timing>,
    forced_opening: &[usize],
) -> GameRecord {
    let timing = timing.into();
    let [a, b] = engines;
    let mut game = Game::new(geo, rule);
    for &c in forced_opening {
        if game.decision_pending() || game.outcome().is_some() {
            break;
        }
        game.apply(Action::Drop(c)).expect("legal opening move");
    }
    let mut clocks = match timing {
        Timing::Clock(c) => Some([c, c]),
        Timing::Fixed(_) => None,
    };
    let mut flagged = None;
    let mut time_used = [Duration::ZERO; 2];
    while game.outcome().is_none() {
        let seat = game.seat_to_act();
        let engine: &mut Engine = match seat {
            Seat::First => &mut *a,
            Seat::Second => &mut *b,
        };
        let limits = match (timing, &clocks) {
            (Timing::Fixed(l), _) => l,
            (_, Some(c)) => c[seat.index()].limits(&game.board, Duration::ZERO),
            _ => unreachable!(),
        };
        let t = Instant::now();
        let choice = choose_action(engine, &game, limits);
        let used = t.elapsed();
        time_used[seat.index()] += used;
        if let Some(c) = clocks.as_mut() {
            if !c[seat.index()].charge(used) {
                flagged = Some(seat);
                break;
            }
        }
        game.apply(choice.action)
            .expect("engine chose a legal action");
    }
    GameRecord {
        outcome: match flagged {
            Some(seat) => Outcome::Win(seat.other()),
            None => game.outcome().unwrap(),
        },
        plies: game.board.plies(),
        actions: game.log,
        flagged,
        time_used,
    }
}

#[derive(Clone, Debug, Default)]
pub struct MatchResult {
    pub a_wins: u32,
    pub b_wins: u32,
    pub draws: u32,
    pub first_seat_wins: u32,
    pub second_seat_wins: u32,
    pub total_plies: u64,
    /// Games lost on time by A and by B.
    pub a_flagged: u32,
    pub b_flagged: u32,
}

impl MatchResult {
    pub fn games(&self) -> u32 {
        self.a_wins + self.b_wins + self.draws
    }
    /// A's score as a fraction (win 1, draw 0.5).
    pub fn a_score(&self) -> f64 {
        (self.a_wins as f64 + 0.5 * self.draws as f64) / self.games().max(1) as f64
    }

    /// A's Elo difference from its score, and the half-width of a 95%
    /// confidence interval (from the spread of the per-game scores).
    pub fn elo(&self) -> (f64, f64) {
        let n = self.games() as f64;
        if n == 0.0 {
            return (0.0, 0.0);
        }
        let elo_of = |p: f64| {
            let p = p.clamp(1e-3, 1.0 - 1e-3);
            -400.0 * (1.0 / p - 1.0).log10()
        };
        let p = self.a_score();
        let var = (self.a_wins as f64 * (1.0 - p).powi(2)
            + self.draws as f64 * (0.5 - p).powi(2)
            + self.b_wins as f64 * p.powi(2))
            / n;
        let se = (var / n).sqrt();
        let lo = elo_of(p - 1.96 * se);
        let hi = elo_of(p + 1.96 * se);
        (elo_of(p), (hi - lo) / 2.0)
    }
}

/// Play `pairs` pairs of games between A and B. Each pair uses the same random
/// opening with the seats exchanged, so neither side gets the luckier start.
#[allow(clippy::too_many_arguments)]
pub fn play_match(
    a: &mut Engine,
    b: &mut Engine,
    geo: Geometry,
    rule: OpeningRule,
    timing: impl Into<Timing>,
    pairs: u32,
    random_plies: u32,
    seed: u64,
    mut on_game: impl FnMut(u32, &GameRecord, bool),
) -> MatchResult {
    let timing = timing.into();
    let mut rng = Rng::new(seed);
    let mut res = MatchResult::default();
    let mut game_no = 0;
    for _ in 0..pairs {
        let opening = random_opening(geo, random_plies, &mut rng);
        for a_first in [true, false] {
            a.clear();
            b.clear();
            let rec = if a_first {
                play_game([&mut *a, &mut *b], geo, rule, timing, &opening)
            } else {
                play_game([&mut *b, &mut *a], geo, rule, timing, &opening)
            };
            match rec.outcome {
                Outcome::Draw => res.draws += 1,
                Outcome::Win(seat) => {
                    if seat == Seat::First {
                        res.first_seat_wins += 1;
                    } else {
                        res.second_seat_wins += 1;
                    }
                    if (seat == Seat::First) == a_first {
                        res.a_wins += 1;
                    } else {
                        res.b_wins += 1;
                    }
                }
            }
            res.total_plies += rec.plies as u64;
            if let Some(seat) = rec.flagged {
                if (seat == Seat::First) == a_first {
                    res.a_flagged += 1;
                } else {
                    res.b_flagged += 1;
                }
            }
            game_no += 1;
            on_game(game_no, &rec, a_first);
        }
    }
    res
}
