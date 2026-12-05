//! `c4`: play against the engine, watch it play itself, analyse positions.

use c4engine::board::{parse_moves, Board, Geometry};
use c4engine::eval::EvalWeights;
use c4engine::opening::{choose_action, Action, Game, OpeningRule, Outcome, Seat};
use c4engine::search::{describe_score, Engine, Limits};
use c4engine::selfplay::{play_match, Rng};
use std::collections::HashMap;
use std::io::{self, BufRead, Write};
use std::time::Instant;

const USAGE: &str = "\
c4: a Connect Four engine for every Board Game Arena variant

USAGE:
  c4 play     [--size 6x7] [--rule none|pie|swap] [--you first|second] [--time 1.0]
  c4 analyze  --moves 4,4,5 [--size 6x7] [--time 2.0 | --depth N | --solve]
  c4 selfplay [--size 9x9] [--rule swap] [--games 4] [--time 0.2] [--random 2] [--show]
  c4 match    [--size 9x9] [--rule swap] [--pairs 10] [--time 0.1] [--random 4]
              [--a default] [--b plain]  (weights: default|plain[,key=value...])
  c4 bench    [--size all|6x7|...] [--time 1.0]
  c4 perft    [--size 6x7] --depth 7

Sizes are rows x columns, as BGA writes them: 6x7, 8x9, 9x8, 9x9, 10x10.
Columns are numbered from 1. Move lists are comma separated (4,4,5,10) or,
up to 9 columns, plain digits (445).

Common options: --hash MB (default 64), --depth N, --verbose
";

struct Args {
    map: HashMap<String, String>,
    flags: Vec<String>,
}

impl Args {
    fn parse(raw: &[String]) -> Result<Args, String> {
        let mut map = HashMap::new();
        let mut flags = vec![];
        let mut i = 0;
        while i < raw.len() {
            let a = &raw[i];
            let Some(name) = a.strip_prefix("--") else {
                return Err(format!("unexpected argument '{a}'"));
            };
            if i + 1 < raw.len() && !raw[i + 1].starts_with("--") {
                map.insert(name.to_string(), raw[i + 1].clone());
                i += 2;
            } else {
                flags.push(name.to_string());
                i += 1;
            }
        }
        Ok(Args { map, flags })
    }
    fn get(&self, k: &str) -> Option<&str> {
        self.map.get(k).map(|s| s.as_str())
    }
    fn flag(&self, k: &str) -> bool {
        self.flags.iter().any(|f| f == k)
    }
    fn num<T: std::str::FromStr>(&self, k: &str, default: T) -> Result<T, String> {
        match self.get(k) {
            Some(v) => v.parse().map_err(|_| format!("bad value for --{k}: {v}")),
            None => Ok(default),
        }
    }
    fn size(&self, default: &str) -> Result<Geometry, String> {
        Geometry::parse(self.get("size").unwrap_or(default))
    }
    fn rule(&self, default: &str) -> Result<OpeningRule, String> {
        OpeningRule::parse(self.get("rule").unwrap_or(default))
    }
    fn limits(&self, default_time: f64) -> Result<Limits, String> {
        if self.flag("solve") {
            return Ok(Limits::solve());
        }
        let mut l = Limits::default();
        if let Some(d) = self.get("depth") {
            l.depth = Some(d.parse().map_err(|_| format!("bad --depth {d}"))?);
        }
        if let Some(n) = self.get("nodes") {
            l.nodes = Some(n.parse().map_err(|_| format!("bad --nodes {n}"))?);
        }
        if let Some(t) = self.get("time") {
            l.time = Some(std::time::Duration::from_secs_f64(
                t.parse().map_err(|_| format!("bad --time {t}"))?,
            ));
        } else if l.depth.is_none() && l.nodes.is_none() {
            l.time = Some(std::time::Duration::from_secs_f64(default_time));
        }
        Ok(l)
    }
    fn engine(&self, geo: Geometry, weights: EvalWeights) -> Result<Engine, String> {
        let mut e = Engine::new(geo, weights, self.num("hash", 64usize)?);
        e.verbose = self.flag("verbose");
        Ok(e)
    }
}

fn weights_named(spec: &str) -> Result<EvalWeights, String> {
    EvalWeights::from_spec(spec)
}

fn main() {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    if raw.is_empty() || raw[0] == "help" || raw[0] == "--help" || raw[0] == "-h" {
        print!("{USAGE}");
        return;
    }
    let result = Args::parse(&raw[1..]).and_then(|args| match raw[0].as_str() {
        "play" => cmd_play(&args),
        "analyze" | "analyse" => cmd_analyze(&args),
        "selfplay" => cmd_selfplay(&args),
        "match" => cmd_match(&args),
        "bench" => cmd_bench(&args),
        "perft" => cmd_perft(&args),
        other => Err(format!("unknown command '{other}'\n\n{USAGE}")),
    });
    if let Err(e) = result {
        eprintln!("error: {e}");
        std::process::exit(2);
    }
}

fn seat_name(game: &Game, seat: Seat) -> String {
    let base = if seat == Seat::First {
        "first player"
    } else {
        "second player"
    };
    format!("{base} ({})", game.color_of(seat).name())
}

fn cmd_play(args: &Args) -> Result<(), String> {
    let geo = args.size("6x7")?;
    let rule = args.rule("none")?;
    let limits = args.limits(1.0)?;
    let human = match args.get("you").unwrap_or("first") {
        "first" | "1" => Seat::First,
        "second" | "2" => Seat::Second,
        o => return Err(format!("--you must be first or second, got {o}")),
    };
    let mut engine = args.engine(geo, EvalWeights::default())?;
    let mut game = Game::new(geo, rule);
    println!(
        "Connect Four {geo}, opening rule: {rule}. You are the {} seat.",
        if human == Seat::First {
            "first"
        } else {
            "second"
        }
    );
    println!("X = Red (moves first), O = Yellow. Type a column number, 'swap' / 'keep' when asked, 'hint' or 'quit'.\n");
    let stdin = io::stdin();
    let mut lines = stdin.lock().lines();
    while game.outcome().is_none() {
        print!("{}", game.board);
        let seat = game.seat_to_act();
        if seat == human {
            if game.decision_pending() {
                print!("Swap colours or keep yours? [swap/keep] > ");
            } else if game.board.plies() < rule.opening_drops() {
                print!(
                    "Opening disc {} of {} ({} disc), column > ",
                    game.board.plies() + 1,
                    rule.opening_drops(),
                    game.board.side_to_move().name()
                );
            } else {
                print!("Your move as {} > ", game.board.side_to_move().name());
            }
            io::stdout().flush().ok();
            let Some(Ok(line)) = lines.next() else {
                return Ok(());
            };
            let line = line.trim().to_ascii_lowercase();
            let action = match line.as_str() {
                "quit" | "q" | "exit" => return Ok(()),
                "hint" => {
                    let c = choose_action(&mut engine, &game, limits);
                    println!("Hint: {} {}", c.action, c.note);
                    continue;
                }
                "swap" => Action::Swap,
                "keep" => Action::Keep,
                s => match s.parse::<usize>() {
                    Ok(n) if n >= 1 => Action::Drop(n - 1),
                    _ => {
                        println!("Please type a column from 1 to {}.", geo.cols);
                        continue;
                    }
                },
            };
            if let Err(e) = game.apply(action) {
                println!("{e}");
            }
        } else {
            let t = Instant::now();
            let c = choose_action(&mut engine, &game, limits);
            let detail = match &c.info {
                Some(i) if !c.note.is_empty() => {
                    format!("{} (depth {}, {} nodes)", c.note, i.depth, i.nodes)
                }
                Some(i) => format!(
                    "score {} (depth {}, {} nodes, {:.2}s)",
                    describe_score(i.score, game.board.plies()),
                    i.depth,
                    i.nodes,
                    t.elapsed().as_secs_f64()
                ),
                None => c.note.clone(),
            };
            println!("Engine plays {}: {detail}\n", c.action);
            game.apply(c.action)
                .map_err(|e| format!("engine error: {e}"))?;
        }
    }
    print!("{}", game.board);
    match game.outcome().unwrap() {
        Outcome::Draw => println!("Draw."),
        Outcome::Win(s) if s == human => println!("You win. Fair play!"),
        Outcome::Win(s) => println!("The engine wins as the {}.", seat_name(&game, s)),
    }
    Ok(())
}

fn cmd_analyze(args: &Args) -> Result<(), String> {
    let geo = args.size("6x7")?;
    let moves = parse_moves(args.get("moves").unwrap_or(""))?;
    let board = Board::from_moves(geo, &moves)?;
    let limits = args.limits(2.0)?;
    let mut engine = args.engine(geo, EvalWeights::default())?;
    print!("{board}");
    if let Some(w) = board.winner() {
        println!("{} has already won.", w.name());
        return Ok(());
    }
    println!(
        "{} to move. Static eval: {:+}",
        board.side_to_move().name(),
        engine.static_eval(&board)
    );
    let info = engine.search(&board, limits);
    let pv: Vec<String> = info.pv.iter().map(|c| (c + 1).to_string()).collect();
    println!(
        "best move {}  score {}{}  depth {}  nodes {}  nps {}  time {:.3}s",
        info.best_move
            .map(|c| (c + 1).to_string())
            .unwrap_or("-".into()),
        describe_score(info.score, board.plies()),
        if info.solved { " (solved)" } else { "" },
        info.depth,
        info.nodes,
        info.nps(),
        info.elapsed.as_secs_f64()
    );
    println!("pv: {}", pv.join(","));
    Ok(())
}

fn cmd_selfplay(args: &Args) -> Result<(), String> {
    let geo = args.size("9x9")?;
    let rule = args.rule("swap")?;
    let limits = args.limits(0.2)?;
    let games: u32 = args.num("games", 4)?;
    let random: u32 = args.num("random", 0)?;
    let seed: u64 = args.num("seed", 1)?;
    let show = args.flag("show");
    let mut rng = Rng::new(seed);
    let mut a = args.engine(geo, EvalWeights::default())?;
    let mut b = args.engine(geo, EvalWeights::default())?;
    let (mut first, mut second, mut draws) = (0, 0, 0);
    for g in 1..=games {
        a.clear();
        b.clear();
        let opening = c4engine::selfplay::random_opening(geo, random, &mut rng);
        let t = Instant::now();
        let rec = c4engine::selfplay::play_game([&mut a, &mut b], geo, rule, limits, &opening);
        let log: Vec<String> = rec.actions.iter().map(|x| x.to_string()).collect();
        let result = match rec.outcome {
            Outcome::Draw => {
                draws += 1;
                "draw".to_string()
            }
            Outcome::Win(Seat::First) => {
                first += 1;
                "first seat wins".to_string()
            }
            Outcome::Win(Seat::Second) => {
                second += 1;
                "second seat wins".to_string()
            }
        };
        println!(
            "game {g}: {result} in {} plies ({:.1}s)  {}",
            rec.plies,
            t.elapsed().as_secs_f64(),
            log.join(" ")
        );
        if show {
            let mut game = Game::new(geo, rule);
            for x in &rec.actions {
                game.apply(*x).ok();
            }
            println!("{}", game.board);
        }
    }
    println!("\n{geo} {rule}: first seat {first}, second seat {second}, draws {draws}");
    Ok(())
}

fn cmd_match(args: &Args) -> Result<(), String> {
    let geo = args.size("9x9")?;
    let rule = args.rule("swap")?;
    let limits = args.limits(0.1)?;
    let pairs: u32 = args.num("pairs", 10)?;
    let random: u32 = args.num("random", 4)?;
    let seed: u64 = args.num("seed", 7)?;
    let wa = weights_named(args.get("a").unwrap_or("default"))?;
    let wb = weights_named(args.get("b").unwrap_or("plain"))?;
    let mut a = args.engine(geo, wa)?;
    let mut b = args.engine(geo, wb)?;
    let t = Instant::now();
    let res = play_match(
        &mut a,
        &mut b,
        geo,
        rule,
        limits,
        pairs,
        random,
        seed,
        |n, rec, a_first| {
            let who = match rec.outcome {
                Outcome::Draw => "draw".to_string(),
                Outcome::Win(s) => {
                    if (s == Seat::First) == a_first {
                        "A wins".into()
                    } else {
                        "B wins".into()
                    }
                }
            };
            eprintln!(
                "game {n:>3}: A in {} seat, {who} ({} plies)",
                if a_first { "first" } else { "second" },
                rec.plies
            );
        },
    );
    println!(
        "{geo} {rule}: A {} - B {} - draws {}  (A scores {:.1}%), first seat won {}, second seat won {}, {:.0}s",
        res.a_wins,
        res.b_wins,
        res.draws,
        100.0 * res.a_score(),
        res.first_seat_wins,
        res.second_seat_wins,
        t.elapsed().as_secs_f64()
    );
    Ok(())
}

fn cmd_bench(args: &Args) -> Result<(), String> {
    let sizes: Vec<Geometry> = match args.get("size").unwrap_or("all") {
        "all" => Geometry::bga_sizes().to_vec(),
        s => vec![Geometry::parse(s)?],
    };
    let limits = args.limits(1.0)?;
    println!(
        "{:>6} {:>10} {:>6} {:>12} {:>12} {:>8}  position",
        "size", "move", "depth", "nodes", "nps", "time"
    );
    for geo in sizes {
        let mut engine = args.engine(geo, EvalWeights::default())?;
        let mid = geo.cols / 2;
        let positions: Vec<(&str, Vec<usize>)> = vec![
            ("empty board", vec![]),
            (
                "after 6 centre-ish discs",
                vec![
                    mid,
                    mid,
                    mid.saturating_sub(1),
                    mid + 1,
                    mid,
                    mid.saturating_sub(1),
                ],
            ),
        ];
        for (name, moves) in positions {
            let b = Board::from_moves(geo, &moves)?;
            engine.clear();
            let info = engine.search(&b, limits);
            println!(
                "{:>6} {:>10} {:>6} {:>12} {:>12} {:>7.2}s  {name}",
                geo.to_string(),
                info.best_move
                    .map(|c| (c + 1).to_string())
                    .unwrap_or_default(),
                info.depth,
                info.nodes,
                info.nps(),
                info.elapsed.as_secs_f64()
            );
        }
    }
    Ok(())
}

fn cmd_perft(args: &Args) -> Result<(), String> {
    let geo = args.size("6x7")?;
    let depth: u32 = args.num("depth", 7)?;
    let b = Board::from_moves(geo, &parse_moves(args.get("moves").unwrap_or(""))?)?;
    for d in 1..=depth {
        let t = Instant::now();
        let n = c4engine::perft(&b, d);
        println!("perft {d}: {n:>12}  ({:.3}s)", t.elapsed().as_secs_f64());
    }
    Ok(())
}
