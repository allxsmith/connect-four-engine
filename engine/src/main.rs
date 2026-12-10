//! `c4`: play against the engine, watch it play itself, analyse positions.

use c4engine::board::{parse_moves, Board, Geometry};
use c4engine::book::Book;
use c4engine::bookgen::{build, ply_histogram, GenConfig};
use c4engine::bookgrow::{backed_up_book, describe, grow, GrowConfig};
use c4engine::clock::Clock;
use c4engine::eval::{EvalWeights, FEATURE_NAMES};
use c4engine::opening::{choose_action, Action, Game, OpeningRule, Outcome, Seat};
use c4engine::search::{describe_score, Engine, Limits, PonderMode, SearchOptions};
use c4engine::selfplay::{play_match_parallel, MatchConfig, Rng, Sprt, SprtVerdict};
use c4engine::swaptable::{self, parse_list, show_list, Measured, SwapTable};
use c4engine::tune::{self, fit, generate, FitConfig, GenConfig as TuneGen};
use std::collections::HashMap;
use std::io::{self, BufRead, Write};
use std::sync::Arc;
use std::time::Instant;

const USAGE: &str = "\
c4: a Connect Four engine for every Board Game Arena variant

USAGE:
  c4 play     [--size 6x7] [--rule none|pie|swap] [--you first|second] [--time 1.0]
              [--clock 180+5] [--overhead 0.3] [--ponder on|off|predict|wide] [--no-ponder]
  c4 analyze  --moves 4,4,5 [--size 6x7] [--time 2.0 | --depth N | --solve | --wdl]
  c4 selfplay [--size 9x9] [--rule swap] [--games 4] [--time 0.2] [--random 2] [--show]
  c4 match    [--size 9x9] [--rule swap] [--pairs 10] [--time 0.1 | --nodes N] [--random 4]
              [--a tuned] [--b handmade]  (weights: tuned|handmade|plain[,name=value...])
              [--sprt 0,10] [--alpha 0.05] [--beta 0.05] [--threads N] [--seed 7]
              [--clock 60+1] [--show] [--quiet]
  c4 bench    [--size all|6x7|...] [--time 1.0]
  c4 perft    [--size 6x7] --depth 7
  c4 book build --size 9x9 [--full 3] [--tree 0] [--plan-tree 0] [--depth 12]
                [--nodes N] [--solve-nodes N] [--threads 1] [--hash 64] [--out engine/book/opening.c4b]
  c4 book grow  --size 9x9 --state PATH [--into engine/book/opening.c4b] [--depth 13] [--nodes N]
                [--budget 1000] [--minutes M] [--batch 16] [--threads 1] [--hash 64]
                [--scale 60] [--ply-cost 1] [--swap-offset 0] [--pie-offset 3]
                [--standard-offset 3] [--cutoff 600] [--full 3] [--max-ply 40]
                [--share-hash on|off] [--eval net|classic|PATH]
  c4 book info  [--book PATH]
  c4 book copy  --book PATH --from PATH --size 6x7[,9x9...]  (replace sections)
  c4 tune gen   --size 9x9 --out FILE [--games 1000] [--nodes 20000] [--random 2-8]
                [--explore 0.02] [--weights tuned] [--threads 1] [--seed 1]
  c4 tune fit   --size 9x9 --data FILE[,FILE...] [--start handmade] [--scale 1] [--lambda 0]
                [--epochs 3000] [--lr 0.5] [--freeze name,...] [--flat] [--threads 4]
  c4 tune spsa  --size 9x9 [--start tuned] [--iterations 1000] [--pairs 2]
                [--nodes 8000] [--lr 1] [--c-frac 0.1] [--only name[.open|.end],...]
  c4 tune net   --size 9x9 --data FILE[,FILE...] --out NET [--hidden 64] [--epochs 10]
                [--batch 1024] [--lr 0.001] [--lambda 0.5] [--threads 4] [--seed 1]
  c4 book probe --size 9x9 [--moves 5,5] [--book PATH]
  c4 swap measure --size 9x9 --rule swap --state PATH [--games 32] [--nodes 40000]
                [--opponent nobook|book] [--select all|close:K|abs:S|top:K]
                [--rank-with PATH[,PATH...]]
                [--moves 2,2,5/1,1,2] [--threads N] [--hash 16]
  c4 swap build --state PATH[,PATH...] [--out engine/book/swap.txt] [--book PATH]
                [--book-opening 8x9:pie,8x9:swap]
  c4 swap info  [--table PATH] [--size 9x9] [--rule swap]
  c4 --version

Sizes are rows x columns, as BGA writes them: 6x7, 8x9, 9x8, 9x9, 10x10.
Columns are numbered from 1. Move lists are comma separated (4,4,5,10) or,
up to 9 columns, plain digits (445).

Clocks (--clock): seconds in the bank, plus seconds added per move, as on BGA.
The engine spreads the bank over the moves it expects to play. With
--search default,tm=on it also thinks longer on moves where its best move keeps
changing or its score falls.

Pondering (--ponder, on by default in play and selfplay, off in a match):
with --time or --clock the engine keeps thinking while its opponent is to
move, and its next search starts from what it found. on searches the
opponent's position, predict only the reply it expects, wide the opponent's
three best replies; --no-ponder is off.

Common options: --hash MB (default 64), --depth N, --verbose,
  --book builtin|none|PATH (opening book; the built-in one by default),
  --search default|classic[,name=value...] (search features: lmr, lmr-depth,
  lmr-moves, aspiration, killers, two-way-hash, threads, endgame=auto|off|N,
  tm=on|off (smart use of the clock, off by default), tm-base=PERCENT,
  forced=on|off (play a forced block at once, on by default);
  classic is the search before late move reductions, killers, two-way hash
  buckets, the endgame solver and forced moves),
  --eval classic|net|PATH (the evaluation: weighted features, the size's
  built-in network, or a network file from c4 tune net).
  --swap-table builtin|none|PATH (measured pie and swap results that decide
  the switch and the first player's opening; the built-in one by default).
  In a match, --a-book, --b-book, --a-search, --b-search, --a-ponder,
  --b-ponder, --a-swap-table and --b-swap-table set each side's, and
  --openings FILE plays the openings in FILE (one move list per line) in turn
  instead of random ones.

Matches use every core unless --threads says otherwise (half the cores when
a side ponders, which needs --time or --clock), and play the same
games on any number of threads (one seed, one queue of pairs). With --nodes
or --depth the result is exactly reproducible. --sprt elo0,elo1 stops as soon
as a sequential test decides whether A is elo0 or elo1 Elo stronger than B
(--pairs is then a cap, 2000 by default).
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
        self.engine_with_book(geo, weights, "book")
    }
    fn engine_with_book(
        &self,
        geo: Geometry,
        weights: EvalWeights,
        key: &str,
    ) -> Result<Engine, String> {
        let mut e = Engine::new(geo, weights, self.num("hash", 64usize)?);
        e.verbose = self.flag("verbose");
        let spec = self
            .get(key)
            .or_else(|| self.get("book"))
            .unwrap_or(if self.flag("no-book") {
                "none"
            } else {
                "builtin"
            });
        e.set_book(load_book(spec)?);
        // --swap-table for every engine; in a match --a-swap-table and --b-swap-table.
        let table_key = key.replace("book", "swap-table");
        let table_spec = self
            .get(&table_key)
            .or_else(|| self.get("swap-table"))
            .unwrap_or(if self.flag("no-swap-table") {
                "none"
            } else {
                "builtin"
            });
        e.set_swap_table(load_swap_table(table_spec)?);
        // --search for every engine; in a match --a-search and --b-search.
        let search_key = key.replace("book", "search");
        if let Some(spec) = self.get(&search_key).or_else(|| self.get("search")) {
            e.set_options(SearchOptions::parse(spec)?);
        }
        // --eval for every engine; in a match --a-eval and --b-eval.
        let eval_key = key.replace("book", "eval");
        if let Some(spec) = self.get(&eval_key).or_else(|| self.get("eval")) {
            e.set_eval(c4engine::search::EvalKind::parse(spec)?);
        } else if weights == EvalWeights::tuned(geo) {
            // The tuned evaluation is the size's built-in network where it
            // has one; other weights mean the weighted features.
            e.set_eval(c4engine::search::EvalKind::Net);
        }
        // --ponder for every engine; in a match --a-ponder and --b-ponder.
        // On by default in play and selfplay: the engine thinks on the
        // opponent's time in timed games (never with --nodes or --depth,
        // which stay reproducible). Off by default in a match, so a match
        // measures only what its flags name.
        let default = if key == "book" { "on" } else { "off" };
        e.set_ponder(self.ponder(&key.replace("book", "ponder"), default)?);
        Ok(e)
    }
    /// `--ponder` (or a match side's `--a-ponder` / `--b-ponder`), else
    /// `default`; off with `--no-ponder`.
    fn ponder(&self, key: &str, default: &str) -> Result<PonderMode, String> {
        if self.flag("no-ponder") {
            return Ok(PonderMode::Off);
        }
        PonderMode::parse(
            self.get(key)
                .or_else(|| self.get("ponder"))
                .unwrap_or(default),
        )
    }
}

fn load_book(spec: &str) -> Result<Option<Arc<Book>>, String> {
    match spec {
        "none" | "off" => Ok(None),
        "builtin" | "on" => Ok(Some(Book::builtin())),
        path => Ok(Some(Arc::new(Book::load(path)?))),
    }
}

fn load_swap_table(spec: &str) -> Result<Option<Arc<SwapTable>>, String> {
    match spec {
        "none" | "off" => Ok(None),
        "builtin" | "on" => Ok(Some(SwapTable::builtin())),
        path => Ok(Some(Arc::new(SwapTable::load(path)?))),
    }
}

/// Openings for `c4 match --openings`: one move list per line (1-based
/// columns, comma separated); blank lines and lines starting with # skipped.
fn read_openings(path: &str) -> Result<Vec<Vec<usize>>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))?;
    let v: Vec<Vec<usize>> = text
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| parse_list(l.split_whitespace().next().unwrap_or("")))
        .collect::<Result<_, _>>()?;
    if v.is_empty() {
        return Err(format!("{path} has no openings"));
    }
    Ok(v)
}

fn weights_named(spec: &str, geo: Geometry) -> Result<EvalWeights, String> {
    EvalWeights::from_spec(spec, geo)
}

fn main() {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    if raw.is_empty() || raw[0] == "help" || raw[0] == "--help" || raw[0] == "-h" {
        print!("{USAGE}");
        return;
    }
    if raw[0] == "--version" || raw[0] == "-V" || raw[0] == "version" {
        println!("c4 {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if raw[0] == "tune" {
        let sub = raw.get(1).map(|s| s.as_str()).unwrap_or("");
        let rest = if raw.len() > 2 { &raw[2..] } else { &[] };
        if let Err(e) = Args::parse(rest).and_then(|args| cmd_tune(sub, &args)) {
            eprintln!("error: {e}");
            std::process::exit(2);
        }
        return;
    }
    if raw[0] == "swap" {
        let sub = raw.get(1).map(|s| s.as_str()).unwrap_or("info");
        let rest = if raw.len() > 2 { &raw[2..] } else { &[] };
        let result = Args::parse(rest).and_then(|args| match sub {
            "measure" => cmd_swap_measure(&args),
            "build" => cmd_swap_build(&args),
            "info" => cmd_swap_info(&args),
            other => Err(format!(
                "unknown swap command '{other}' (measure, build or info)"
            )),
        });
        if let Err(e) = result {
            eprintln!("error: {e}");
            std::process::exit(2);
        }
        return;
    }
    if raw[0] == "book" {
        let sub = raw.get(1).map(|s| s.as_str()).unwrap_or("info");
        let rest = if raw.len() > 2 { &raw[2..] } else { &[] };
        let result = Args::parse(rest).and_then(|args| match sub {
            "build" => cmd_book_build(&args),
            "info" => cmd_book_info(&args),
            "probe" => cmd_book_probe(&args),
            "copy" => cmd_book_copy(&args),
            "grow" => cmd_book_grow(&args),
            other => Err(format!(
                "unknown book command '{other}' (build, grow, copy, info or probe)"
            )),
        });
        if let Err(e) = result {
            eprintln!("error: {e}");
            std::process::exit(2);
        }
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
    let mut engine = args.engine(geo, EvalWeights::tuned(geo))?;
    let mut clock = args.get("clock").map(Clock::parse).transpose()?;
    let overhead = std::time::Duration::from_secs_f64(args.num("overhead", 0.0)?);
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
                    engine.ponder_start(&game.board);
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
            let lim = match &clock {
                Some(c) => c.limits(&game.board, overhead),
                None => limits,
            };
            let c = choose_action(&mut engine, &game, lim);
            if let Some(ck) = clock.as_mut() {
                ck.charge(t.elapsed());
                println!("(engine clock: {:.1}s left)", ck.remaining.as_secs_f64());
            }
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
            // Think on the human's time (off with --ponder off).
            if game.outcome().is_none() {
                engine.ponder_start(&game.board);
            }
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
    let mut engine = args.engine(geo, EvalWeights::tuned(geo))?;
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
    if args.flag("wdl") {
        let t = Instant::now();
        let mut solver = c4engine::solver::Solver::new(args.num("hash", 64usize)?);
        let sol = solver
            .solve(&board, None)
            .expect("no node limit, so the solver finishes");
        println!(
            "proven {} for {}, move {}  nodes {}  time {:.3}s",
            sol.value.name(),
            board.side_to_move().name(),
            sol.best + 1,
            sol.nodes,
            t.elapsed().as_secs_f64()
        );
        return Ok(());
    }
    if let Some(m) = engine.book().and_then(|bk| bk.probe(&board)) {
        println!(
            "book move {}  score {}  depth {}",
            m.col + 1,
            m.score,
            m.depth
        );
    }
    let info = engine.search(&board, limits);
    let pv: Vec<String> = info.pv.iter().map(|c| (c + 1).to_string()).collect();
    println!(
        "best move {}  score {}{}  depth {}  nodes {}  nps {}  time {:.3}s",
        info.best_move
            .map(|c| (c + 1).to_string())
            .unwrap_or("-".into()),
        describe_score(info.score, board.plies()),
        match (info.solved, info.proven) {
            (true, _) => " (solved)".to_string(),
            (false, Some(v)) => format!(" (endgame solver: {})", v.name()),
            (false, None) => String::new(),
        },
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
    let mut a = args.engine(geo, EvalWeights::tuned(geo))?;
    let mut b = args.engine(geo, EvalWeights::tuned(geo))?;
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

fn default_threads() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
}

fn cmd_match(args: &Args) -> Result<(), String> {
    let geo = args.size("9x9")?;
    let rule = args.rule("swap")?;
    let limits = args.limits(0.1)?;
    let sprt = match args.get("sprt") {
        Some(s) => {
            let mut t = Sprt::parse(s)?;
            t.alpha = args.num("alpha", t.alpha)?;
            t.beta = args.num("beta", t.beta)?;
            Some(t)
        }
        None => None,
    };
    // With an SPRT, --pairs is only a cap.
    let pairs: u32 = args.num("pairs", if sprt.is_some() { 2000 } else { 10 })?;
    let wa = weights_named(args.get("a").unwrap_or("tuned"), geo)?;
    let wb = weights_named(args.get("b").unwrap_or("handmade"), geo)?;
    let show = args.flag("show");
    let quiet = args.flag("quiet");
    let timing: c4engine::selfplay::Timing = match args.get("clock") {
        Some(c) => Clock::parse(c)?.into(),
        None => limits.into(),
    };
    // A pondering engine uses a second core while its opponent thinks, so
    // timed matches with pondering play half as many games at once.
    let pondering = timing.is_timed()
        && (args.ponder("a-ponder", "off")? != PonderMode::Off
            || args.ponder("b-ponder", "off")? != PonderMode::Off);
    let threads = match args.get("threads") {
        Some(_) => args.num("threads", 1)?,
        None if pondering => (default_threads() / 2).max(1),
        None => default_threads(),
    };
    let cfg = MatchConfig {
        geo,
        rule,
        timing,
        pairs,
        random_plies: args.num("random", 4)?,
        openings: match args.get("openings") {
            Some(path) => read_openings(path)?,
            None => vec![],
        },
        seed: args.num("seed", 7)?,
        threads,
        sprt,
    };
    let t = Instant::now();
    let outcome = play_match_parallel(
        &cfg,
        || -> Result<(Engine, Engine), String> {
            Ok((
                args.engine_with_book(geo, wa, "a-book")?,
                args.engine_with_book(geo, wb, "b-book")?,
            ))
        },
        |n, rec, a_first| {
            if quiet {
                return;
            }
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
                "game {n:>4}: A in {} seat, {who} ({} plies)",
                if a_first { "first" } else { "second" },
                rec.plies
            );
            if show {
                let log: Vec<String> = rec.actions.iter().map(|x| x.to_string()).collect();
                eprintln!("          {}", log.join(" "));
            }
        },
    )?;
    let res = outcome.result;
    let (elo, margin) = res.elo();
    println!(
        "{geo} {rule}: A {} - B {} - draws {}  (A scores {:.1}% of {} games, Elo {:+.0} +/- {:.0}), first seat won {}, second seat won {}, {:.0}s",
        res.a_wins,
        res.b_wins,
        res.draws,
        100.0 * res.a_score(),
        res.games(),
        elo,
        margin,
        res.first_seat_wins,
        res.second_seat_wins,
        t.elapsed().as_secs_f64()
    );
    if res.a_flagged + res.b_flagged > 0 {
        println!("lost on time: A {}, B {}", res.a_flagged, res.b_flagged);
    }
    if let (Some(t), Some(v)) = (sprt, outcome.verdict) {
        let (lo, hi) = t.bounds();
        let what = match v {
            SprtVerdict::H1 => format!(
                "H1 accepted: A is stronger (by about {} Elo or more)",
                t.elo1
            ),
            SprtVerdict::H0 => format!("H0 accepted: A is not {} Elo stronger", t.elo1),
            SprtVerdict::Continue => format!("no decision after the {pairs}-pair cap"),
        };
        println!(
            "SPRT [{}, {}]: {what}, LLR {:.2} (bounds {:.2}, {:.2}), pairs {:?}",
            t.elo0,
            t.elo1,
            t.llr(&res),
            lo,
            hi,
            res.pairs
        );
    }
    Ok(())
}

fn cmd_tune(sub: &str, args: &Args) -> Result<(), String> {
    match sub {
        "gen" => cmd_tune_gen(args),
        "fit" => cmd_tune_fit(args),
        "spsa" => cmd_tune_spsa(args),
        "net" => cmd_tune_net(args),
        other => Err(format!(
            "unknown tune command '{other}' (gen, fit, spsa or net)"
        )),
    }
}

fn cmd_tune_gen(args: &Args) -> Result<(), String> {
    let geo = args.size("9x9")?;
    let mut cfg = TuneGen::new(geo);
    cfg.weights = weights_named(args.get("weights").unwrap_or("tuned"), geo)?;
    cfg.games = args.num("games", 1000)?;
    cfg.threads = args.num("threads", 1)?;
    cfg.seed = args.num("seed", 1)?;
    cfg.explore = args.num("explore", 0.02)?;
    cfg.hash_mb = args.num("hash", 16)?;
    if let Some(r) = args.get("random") {
        let (a, b) = r.split_once('-').unwrap_or((r, r));
        cfg.random_min = a.parse().map_err(|_| format!("bad --random {r}"))?;
        cfg.random_max = b.parse().map_err(|_| format!("bad --random {r}"))?;
    }
    cfg.limits =
        if args.get("time").is_some() || args.get("depth").is_some() || args.get("nodes").is_some()
        {
            args.limits(0.0)?
        } else {
            Limits::nodes(20_000)
        };
    let out = args.get("out").ok_or("--out FILE is required")?;
    let t = Instant::now();
    let games = cfg.games;
    let samples = generate(&cfg, |d, n| {
        if d % 100 == 0 || d == games {
            eprintln!(
                "{d}/{games} games, {n} positions, {:.0}s",
                t.elapsed().as_secs_f64()
            );
        }
    });
    let (mut r, mut y, mut dr) = (0, 0, 0);
    for s in &samples {
        match s.result {
            2 => r += 1,
            0 => y += 1,
            _ => dr += 1,
        }
    }
    tune::save(out, geo, &samples)?;
    println!(
        "{geo}: {} positions from {games} games (positions by result: Red won {r}, Yellow won {y}, drawn {dr}) -> {out}",
        samples.len()
    );
    Ok(())
}

fn cmd_tune_net(args: &Args) -> Result<(), String> {
    use c4engine::nnue::{train, TrainConfig};
    let geo = args.size("9x9")?;
    let files = args
        .get("data")
        .ok_or("--data FILE[,FILE...] is required")?;
    let out = args.get("out").ok_or("--out NET is required")?;
    let mut samples = vec![];
    for f in files.split(',').filter(|f| !f.is_empty()) {
        samples.extend(tune::load(f, geo)?);
    }
    let (train_s, valid_s) = tune::split_samples(&samples, args.num("valid-every", 10)?);
    let ks = tune::fit_score_k(&train_s);
    let cfg = TrainConfig {
        hidden: args
            .num("hidden", 64usize)?
            .clamp(1, c4engine::nnue::MAX_HIDDEN),
        epochs: args.num("epochs", 10)?,
        batch: args.num("batch", 1024usize)?.max(1),
        lr: args.num("lr", 0.001f32)?,
        lambda: args.num("lambda", 0.5)?,
        threads: args.num("threads", 4usize)?,
        seed: args.num("seed", 1)?,
    };
    eprintln!(
        "{geo}: {} training and {} validation positions, {} hidden, score k = {ks:.6}",
        train_s.len(),
        valid_s.len(),
        cfg.hidden
    );
    let t = std::time::Instant::now();
    let net = train(geo, &train_s, &valid_s, ks, &cfg, &mut |r| {
        eprintln!(
            "epoch {:>3}: train {:.6}  valid {:.6}  ({:.0}s)",
            r.epoch,
            r.train_error,
            r.valid_error,
            t.elapsed().as_secs_f64()
        );
    });
    let bytes = net.save_quantised(ks);
    std::fs::write(out, &bytes).map_err(|e| format!("{out}: {e}"))?;
    println!("wrote {out} ({} bytes)", bytes.len());
    Ok(())
}

fn cmd_tune_fit(args: &Args) -> Result<(), String> {
    let geo = args.size("9x9")?;
    let files = args
        .get("data")
        .ok_or("--data FILE[,FILE...] is required")?;
    let mut samples = vec![];
    for f in files.split(',').filter(|f| !f.is_empty()) {
        samples.extend(tune::load(f, geo)?);
    }
    let start = weights_named(args.get("start").unwrap_or("handmade"), geo)?;
    let start = tune::scaled(start, args.num("scale", 1)?);
    let mut cfg = FitConfig {
        epochs: args.num("epochs", 3000)?,
        lr: args.num("lr", 0.5)?,
        threads: args.num("threads", 4)?,
        tied: args.flag("flat"),
        ..Default::default()
    };
    if let Some(fz) = args.get("freeze") {
        for name in fz.split(',').filter(|f| !f.is_empty()) {
            let i = FEATURE_NAMES
                .iter()
                .position(|&n| n == name)
                .ok_or_else(|| format!("unknown feature '{name}'"))?;
            cfg.frozen.push(i);
        }
    }
    let eval = c4engine::eval::Evaluator::new(geo, start);
    let (train_s, valid_s) = tune::split_samples(&samples, args.num("valid-every", 10)?);
    let mut train = tune::Dataset::new(&train_s, &eval);
    let mut valid = tune::Dataset::new(&valid_s, &eval);
    eprintln!(
        "{geo}: {} training and {} validation positions",
        train.len(),
        valid.len()
    );
    // Targets blended with the self-play search's scores: k is fitted on the
    // results alone, then held for the blend and the fit.
    let lambda: f64 = args.num("lambda", 0.0)?;
    if lambda > 0.0 {
        // The scores are in the self-play engine's units, so they get their
        // own scale; the fit's k is still fitted to the start weights.
        let ks = tune::fit_score_k(&train_s);
        let k = tune::fit_k(&train, &start.0.map(|v| v as f64));
        let scored = samples.iter().filter(|s| s.score.is_some()).count();
        eprintln!(
            "targets: {:.0}% result, {:.0}% search score (score k = {ks:.6}); {scored} of {} positions have a score",
            (1.0 - lambda) * 100.0,
            lambda * 100.0,
            samples.len()
        );
        train.blend(&train_s, lambda, ks);
        valid.blend(&valid_s, lambda, ks);
        cfg.k = Some(k);
    }
    let (w, rep) = fit(&train, &valid, start, &cfg, |t, e, v| {
        eprintln!("epoch {t:>5}: train {e:.6}  valid {v:.6}");
    });
    println!("k = {:.6}", rep.k);
    println!(
        "error: train {:.6} -> {:.6}, validation {:.6} -> {:.6}",
        rep.start_train, rep.end_train, rep.start_valid, rep.end_valid
    );
    println!("start:  {}", start.to_spec());
    println!("fitted: {}", w.to_spec());
    println!(
        "raw:    {}",
        rep.raw
            .iter()
            .map(|v| format!("{v:.2}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    println!("rust:   EvalWeights({:?})", w.0);
    Ok(())
}

fn cmd_tune_spsa(args: &Args) -> Result<(), String> {
    use c4engine::eval::NF;
    use c4engine::spsa::{spsa, SpsaConfig};
    let geo = args.size("9x9")?;
    let start = weights_named(args.get("start").unwrap_or("tuned"), geo)?;
    let mut cfg = SpsaConfig::new(geo);
    cfg.rule = args.rule("swap")?;
    if args.get("time").is_some() || args.get("depth").is_some() || args.get("nodes").is_some() {
        cfg.limits = args.limits(0.0)?;
    }
    cfg.iterations = args.num("iterations", 1000)?;
    cfg.pairs = args.num("pairs", 2)?;
    cfg.random_plies = args.num("random", 4)?;
    cfg.threads = args.num("threads", 1)?;
    cfg.seed = args.num("seed", 1)?;
    cfg.c_frac = args.num("c-frac", 0.1)?;
    cfg.c_min = args.num("c-min", 3.0)?;
    cfg.lr = args.num("lr", 1.0)?;
    if let Some(only) = args.get("only") {
        for name in only.split(',').filter(|f| !f.is_empty()) {
            let (name, half) = match name.split_once('.') {
                Some((n, h)) => (n, Some(h)),
                None => (name, None),
            };
            let i = FEATURE_NAMES
                .iter()
                .position(|&n| n == name)
                .ok_or_else(|| format!("unknown feature '{name}'"))?;
            match half {
                Some("open") => cfg.params.push(i),
                Some("end") => cfg.params.push(NF + i),
                None => cfg.params.extend([i, NF + i]),
                Some(h) => return Err(format!("'{h}' is not open or end")),
            }
        }
    }
    let t = Instant::now();
    let every = (cfg.iterations / 20).max(1);
    let (w, rep) = spsa(start, &cfg, |k, theta| {
        if k % every == 0 {
            let w = EvalWeights(theta.map(|x| x.round() as i32));
            eprintln!(
                "iteration {k:>6} ({:.0}s): {}",
                t.elapsed().as_secs_f64(),
                w.to_spec()
            );
        }
    });
    println!(
        "{} games, + side won {} more than the - side",
        rep.games, rep.plus_minus
    );
    println!("start:  {}", start.to_spec());
    println!("tuned:  {}", w.to_spec());
    println!("rust:   EvalWeights({:?})", w.0);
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
        let mut engine = args.engine(geo, EvalWeights::tuned(geo))?;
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

const DEFAULT_BOOK: &str = "engine/book/opening.c4b";

fn book_from_args(args: &Args) -> Result<Book, String> {
    match args.get("book") {
        Some(p) => Book::load(p),
        None => Ok((*Book::builtin()).clone()),
    }
}

fn cmd_book_build(args: &Args) -> Result<(), String> {
    let geo = args.size("9x9")?;
    let out = args.get("out").unwrap_or(DEFAULT_BOOK).to_string();
    let input = args.get("book").unwrap_or(&out).to_string();
    let mut book = if std::path::Path::new(&input).exists() {
        Book::load(&input)?
    } else {
        Book::new()
    };
    let mut cfg = GenConfig::new(geo);
    cfg.full = args.num("full", 3)?;
    cfg.tree = args.num("tree", 0)?;
    cfg.plan_tree = args.num("plan-tree", 0)?;
    cfg.depth = args.num("depth", 12)?;
    cfg.nodes = match args.get("nodes") {
        Some(_) => Some(args.num("nodes", 0u64)?),
        None => None,
    };
    cfg.solve_nodes = match args.get("solve-nodes") {
        Some(_) => Some(args.num("solve-nodes", 0u64)?),
        None => None,
    };
    cfg.threads = args.num(
        "threads",
        std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1),
    )?;
    cfg.hash_mb = args.num("hash", 64)?;
    let before = book.section(geo).map(|s| s.entries.len()).unwrap_or(0);
    let t = Instant::now();
    eprintln!(
        "building {geo}: full {} plies, tree {}, plan tree {}, depth {}, {} threads -> {out}",
        cfg.full, cfg.tree, cfg.plan_tree, cfg.depth, cfg.threads
    );
    let mut save_err = None;
    let stats = build(
        &mut book,
        &cfg,
        &mut |b: &Book| {
            if let Err(e) = b.save(&out) {
                save_err = Some(e);
            }
        },
        &mut |line| eprintln!("{line}"),
    );
    if let Some(e) = save_err {
        return Err(e);
    }
    book.save(&out)?;
    let after = book.section(geo).map(|s| s.entries.len()).unwrap_or(0);
    println!(
        "{geo}: {after} positions ({} new), {} evaluated ({} proven), {} reused, {:.0}s",
        after - before,
        stats.evaluated,
        stats.proven,
        stats.reused,
        t.elapsed().as_secs_f64()
    );
    Ok(())
}

fn cmd_book_grow(args: &Args) -> Result<(), String> {
    let geo = args.size("9x9")?;
    let state_path = args
        .get("state")
        .ok_or("--state PATH (the search results to grow) is required")?
        .to_string();
    let mut state = if std::path::Path::new(&state_path).exists() {
        Book::load(&state_path)?
    } else {
        Book::new()
    };
    let mut cfg = GrowConfig::new(geo);
    cfg.full = args.num("full", cfg.full)?;
    cfg.depth = args.num("depth", cfg.depth)?;
    cfg.nodes = match args.get("nodes") {
        Some(_) => Some(args.num("nodes", 0u64)?),
        None => None,
    };
    cfg.threads = args.num(
        "threads",
        std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1),
    )?;
    cfg.hash_mb = args.num("hash", cfg.hash_mb)?;
    cfg.batch = args.num("batch", cfg.batch)?;
    cfg.budget = args.num("budget", cfg.budget)?;
    cfg.seconds = match args.get("minutes") {
        Some(_) => Some(args.num("minutes", 0f64)? * 60.0),
        None => None,
    };
    cfg.max_ply = args.num("max-ply", cfg.max_ply)?;
    cfg.ply_cost = args.num("ply-cost", cfg.ply_cost)?;
    cfg.scale = args.num("scale", cfg.scale)?;
    cfg.swap_offset = args.num("swap-offset", cfg.swap_offset)?;
    cfg.pie_offset = args.num("pie-offset", cfg.pie_offset)?;
    cfg.standard_offset = args.num("standard-offset", cfg.standard_offset)?;
    cfg.cutoff = args.num("cutoff", cfg.cutoff)?;
    cfg.share_hash = match args.get("share-hash").unwrap_or("on") {
        "on" => true,
        "off" => false,
        other => return Err(format!("--share-hash takes on or off, not '{other}'")),
    };
    if let Some(spec) = args.get("eval") {
        cfg.eval = c4engine::search::EvalKind::parse(spec)?;
    }
    eprintln!(
        "growing {geo}: depth {}, budget {} positions, batch {}, {} threads, eval {}, state {state_path}",
        cfg.depth,
        cfg.budget,
        cfg.batch,
        cfg.threads,
        args.get("eval").unwrap_or("net")
    );
    // Positions a stopped build was expanding, saved next to the state so
    // it resumes exactly where it was.
    let pending_path = format!("{state_path}.pending");
    let mut pending = read_pending(&pending_path)?;
    let t = Instant::now();
    let mut save_err = None;
    let stats = grow(
        &mut state,
        &mut pending,
        &cfg,
        &mut |b: &Book, p: &[u64]| {
            if let Err(e) = b
                .save(&state_path)
                .and_then(|_| write_pending(&pending_path, p))
            {
                save_err = Some(e);
            }
        },
        &mut |line| eprintln!("{line}"),
    );
    if let Some(e) = save_err {
        return Err(e);
    }
    state.save(&state_path)?;
    write_pending(&pending_path, &pending)?;
    println!(
        "{geo}: {} searched, {} expanded in {:.0}s",
        stats.searched,
        stats.expanded,
        t.elapsed().as_secs_f64()
    );
    for line in describe(&state, &cfg) {
        println!("{line}");
    }
    if let Some(into) = args.get("into") {
        let mut book = if std::path::Path::new(into).exists() {
            Book::load(into)?
        } else {
            Book::new()
        };
        book.copy_section(&backed_up_book(&state, &cfg), geo);
        book.save(into)?;
        println!(
            "{geo}: {} positions written to {into}",
            book.section(geo).map_or(0, |s| s.entries.len())
        );
    }
    Ok(())
}

fn read_pending(path: &str) -> Result<Vec<u64>, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => text
            .split_whitespace()
            .map(|w| u64::from_str_radix(w, 16).map_err(|_| format!("{path}: bad key '{w}'")))
            .collect(),
        Err(_) => Ok(vec![]),
    }
}

fn write_pending(path: &str, keys: &[u64]) -> Result<(), String> {
    if keys.is_empty() {
        let _ = std::fs::remove_file(path);
        return Ok(());
    }
    let text: String = keys.iter().map(|k| format!("{k:016x}\n")).collect();
    let tmp = format!("{path}.tmp");
    std::fs::write(&tmp, text).map_err(|e| format!("cannot write {tmp}: {e}"))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("cannot write {path}: {e}"))
}

fn cmd_book_copy(args: &Args) -> Result<(), String> {
    let out = args
        .get("book")
        .ok_or("--book PATH (the book to change) is required")?;
    let from = Book::load(args.get("from").ok_or("--from PATH is required")?)?;
    let mut book = Book::load(out)?;
    for size in args.get("size").ok_or("--size is required")?.split(',') {
        let geo = Geometry::parse(size)?;
        book.copy_section(&from, geo);
        println!(
            "{geo}: {} positions",
            book.section(geo).map_or(0, |s| s.entries.len())
        );
    }
    book.save(out)
}

fn cmd_book_info(args: &Args) -> Result<(), String> {
    let book = book_from_args(args)?;
    println!("{} positions, {} bytes", book.len(), book.to_bytes().len());
    for s in book.sections() {
        let geo = s.geo;
        println!("\n{geo}: {} positions", s.entries.len());
        println!(
            "  {:>4} {:>9} {:>11} {:>7}",
            "ply", "positions", "depth", "proven"
        );
        for (ply, (n, lo, hi, proven)) in ply_histogram(&book, geo) {
            let depth = if lo == hi {
                format!("{lo}")
            } else {
                format!("{lo}-{hi}")
            };
            println!("  {ply:>4} {n:>9} {depth:>11} {proven:>7}");
        }
        for rule in [OpeningRule::Pie, OpeningRule::Swap] {
            if let Some((plan, score)) = book.opening_plan(geo, rule) {
                let shown: Vec<String> = plan.iter().map(|c| (c + 1).to_string()).collect();
                println!("  {rule} opening: {} ({} for Red)", shown.join(","), score);
            }
        }
        let root = Board::new(geo);
        if let Some(m) = book.probe(&root) {
            println!("  first move: {} ({})", m.col + 1, m.score);
        }
    }
    Ok(())
}

fn cmd_book_probe(args: &Args) -> Result<(), String> {
    let geo = args.size("9x9")?;
    let book = book_from_args(args)?;
    let moves = parse_moves(args.get("moves").unwrap_or(""))?;
    let board = Board::from_moves(geo, &moves)?;
    print!("{board}");
    match book.probe(&board) {
        Some(m) => println!(
            "{} to move: book move {}, score {} (depth {})",
            board.side_to_move().name(),
            m.col + 1,
            m.score,
            m.depth
        ),
        None => println!("{} to move: not in the book", board.side_to_move().name()),
    }
    println!("replies in the book (score for the side to move after the reply):");
    for c in board.legal_moves() {
        let mut child = board;
        child.play(c);
        if let Some(e) = book.probe(&child) {
            println!("  {:>2}: {} (depth {})", c + 1, e.score, e.depth);
        }
    }
    Ok(())
}

/// Red's score from the book at a decision position, and whether it is proven.
fn book_red(book: &Book, b: &Board) -> Option<(i32, bool)> {
    let m = book.probe(b)?;
    Some((
        swaptable::red_eval_of_book(m.score, b.plies()),
        m.score.is_proven(),
    ))
}

/// How good a decision position is for the first player, who placed the
/// discs: the opponent takes the better colour, so it is the engine's own
/// score from the position less how far Red's score is from even.
fn opening_value(table: &SwapTable, book: &Book, b: &Board) -> Option<(f64, f64)> {
    let m = table.measured(b)?;
    let red = table.red_score(b, book_red(book, b).map(|(s, _)| s))?;
    Some((m.our_score() - (red - 0.5).abs(), red))
}

/// Fit and set the calibration of one size and rule from the measured
/// positions, if there are enough of them.
fn calibrate(
    table: &mut SwapTable,
    book: &Book,
    geo: Geometry,
    rule: OpeningRule,
) -> Option<swaptable::Calibration> {
    let points: Vec<(i32, Measured)> = table
        .positions_of(geo, rule)
        .iter()
        .filter_map(|(m, x)| {
            let b = Board::from_moves(geo, m).ok()?;
            let (s, proven) = book_red(book, &b)?;
            (!proven).then_some((s, *x))
        })
        .collect();
    // A fit needs enough positions, and a score that means more for Red
    // should never mean less (pie has only a handful, all measured).
    let calib = swaptable::fit_calibration(&points).filter(|c| points.len() >= 20 && c.b > 0.0);
    if let Some(c) = calib {
        table.set_calibration(geo, rule, c);
    }
    calib
}

fn save_table(t: &SwapTable, path: &str) -> Result<(), String> {
    let tmp = format!("{path}.tmp");
    std::fs::write(&tmp, t.to_text()).map_err(|e| format!("cannot write {tmp}: {e}"))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("cannot write {path}: {e}"))
}

fn cmd_swap_measure(args: &Args) -> Result<(), String> {
    let geo = args.size("9x9")?;
    let rule = args.rule("swap")?;
    if rule == OpeningRule::Standard {
        return Err("--rule must be pie or swap".into());
    }
    let state = args
        .get("state")
        .ok_or("--state PATH is required")?
        .to_string();
    // Even, so the engine plays each colour equally often.
    let target: u32 = args.num::<u32>("games", 32)?.div_ceil(2) * 2;
    let nodes: u64 = args.num("nodes", 40_000)?;
    let threads: usize = args.num("threads", default_threads())?;
    let hash: usize = args.num("hash", 16)?;
    let book = book_from_args(args)?;
    let mut table = if std::path::Path::new(&state).exists() {
        SwapTable::load(&state)?
    } else {
        SwapTable::new()
    };
    let all = swaptable::decision_positions(geo, rule);
    let mut chosen: Vec<(Vec<usize>, Board)> = match args.get("moves") {
        Some(list) => list
            .split('/')
            .filter(|s| !s.trim().is_empty())
            .map(|s| {
                let m = parse_list(s.trim())?;
                let b = Board::from_moves(geo, &m)?;
                if b.plies() != rule.opening_drops() {
                    return Err(format!("{s} is not a {rule} decision position"));
                }
                Ok((m, b))
            })
            .collect::<Result<_, String>>()?,
        None => all,
    };
    // Proven positions need no games: the book is exact there.
    chosen.retain(|(_, b)| !book_red(&book, b).is_some_and(|(_, proven)| proven));
    let select = args.get("select").unwrap_or("all");
    let score = |b: &Board| book_red(&book, b).map(|(s, _)| s.abs()).unwrap_or(i32::MAX);
    if let Some(k) = select.strip_prefix("close:") {
        let k: usize = k.parse().map_err(|_| format!("bad --select {select}"))?;
        chosen.sort_by_key(|(m, b)| (score(b), m.clone()));
        chosen.truncate(k);
    } else if let Some(s) = select.strip_prefix("abs:") {
        let s: i32 = s.parse().map_err(|_| format!("bad --select {select}"))?;
        chosen.retain(|(_, b)| score(b) <= s);
    } else if let Some(k) = select.strip_prefix("top:") {
        // The K best openings for the first player by what is measured so far.
        let k: usize = k.parse().map_err(|_| format!("bad --select {select}"))?;
        // --rank-with adds other state files (say, the other opponent's) to
        // the ranking only; games still go into --state.
        let mut t = table.clone();
        for path in args
            .get("rank-with")
            .unwrap_or("")
            .split(',')
            .filter(|p| !p.is_empty())
        {
            for (m, x) in SwapTable::load(path)?.positions_of(geo, rule) {
                t.add_position(geo, &m, x)?;
            }
        }
        calibrate(&mut t, &book, geo, rule);
        let mut ranked: Vec<(f64, Vec<usize>, Board)> = chosen
            .iter()
            .filter_map(|(m, b)| Some((opening_value(&t, &book, b)?.0, m.clone(), *b)))
            .collect();
        ranked.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        chosen = ranked.into_iter().take(k).map(|(_, m, b)| (m, b)).collect();
    } else if select != "all" {
        return Err(format!(
            "bad --select {select} (all, close:K, abs:S or top:K)"
        ));
    }
    let jobs: Vec<(Vec<usize>, u32, u32)> = chosen
        .iter()
        .filter_map(|(m, b)| {
            let have = table.measured(b).map(|x| x.games).unwrap_or(0);
            (have < target).then(|| (m.clone(), have, target))
        })
        .collect();
    let total: u32 = jobs.iter().map(|(_, a, b)| b - a).sum();
    eprintln!(
        "{geo} {rule}: {} positions selected, {} need games, {total} games to play ({nodes} nodes a move, {threads} threads)",
        chosen.len(),
        jobs.len()
    );
    let t = Instant::now();
    let mut done = 0u32;
    let mut err = None;
    let us_book = if book.is_empty() {
        None
    } else {
        Some(Arc::new(book.clone()))
    };
    let opponent_has_book = match args.get("opponent").unwrap_or("nobook") {
        "nobook" => false,
        "book" => true,
        o => return Err(format!("bad --opponent {o} (book or nobook)")),
    };
    swaptable::measure(
        geo,
        &jobs,
        us_book,
        opponent_has_book,
        nodes,
        threads,
        hash,
        |i, red, ours| {
            let m = Measured {
                games: 1,
                red_half_points: red,
                our_half_points: ours,
            };
            if let Err(e) = table.add_position(geo, &jobs[i].0, m) {
                err.get_or_insert(e);
            }
            done += 1;
            if done.is_multiple_of(100) || done == total {
                if let Err(e) = save_table(&table, &state) {
                    err.get_or_insert(e);
                }
                eprintln!("  {done}/{total} games, {:.0}s", t.elapsed().as_secs_f64());
            }
        },
    );
    if let Some(e) = err {
        return Err(e);
    }
    save_table(&table, &state)?;
    Ok(())
}

fn cmd_swap_build(args: &Args) -> Result<(), String> {
    let states = args
        .get("state")
        .ok_or("--state PATH[,PATH...] is required")?;
    let out = args
        .get("out")
        .unwrap_or("engine/book/swap.txt")
        .to_string();
    let book = book_from_args(args)?;
    let book_openings: Vec<String> = args
        .get("book-opening")
        .unwrap_or("")
        .split(',')
        .filter(|s| !s.is_empty())
        .map(|s| s.trim().to_string())
        .collect();
    let mut table = SwapTable::new();
    for path in states.split(',') {
        let t = SwapTable::load(path)?;
        for geo in Geometry::bga_sizes() {
            for rule in [OpeningRule::Pie, OpeningRule::Swap] {
                for (m, x) in t.positions_of(geo, rule) {
                    table.add_position(geo, &m, x)?;
                }
            }
        }
    }
    for geo in Geometry::bga_sizes() {
        for rule in [OpeningRule::Pie, OpeningRule::Swap] {
            let measured = table.positions_of(geo, rule);
            if measured.is_empty() {
                continue;
            }
            let calib = calibrate(&mut table, &book, geo, rule);
            // The results hold only for this book: the engine stands the table
            // aside for this size and rule when it plays with another one.
            table.set_book(geo, rule, &book);
            // The first player's opening: if the book proves a draw for some
            // decision position, the book's own choice is already exact.
            let proven_draw = swaptable::decision_positions(geo, rule)
                .iter()
                .any(|(_, b)| {
                    book.probe(b)
                        .is_some_and(|m| m.score == c4engine::book::BookScore::Draw)
                });
            if proven_draw {
                eprintln!("{geo} {rule}: the book proves a draw, so the book picks the opening");
                continue;
            }
            // --book-opening 8x9:pie,8x9:swap leaves those openings to the book
            // (where the table's opening lost a match to the book's).
            if book_openings.contains(&format!("{geo}:{rule}")) {
                eprintln!("{geo} {rule}: --book-opening, so the book picks the opening");
                continue;
            }
            // Of the positions with the most games (the finalists), the best
            // for the first player.
            let most = measured.iter().map(|(_, x)| x.games).max().unwrap_or(0);
            let min_games = (most * 3 / 4).max(1);
            let best = measured
                .iter()
                .filter(|(_, x)| x.games >= min_games)
                .filter_map(|(m, x)| {
                    let b = Board::from_moves(geo, m).ok()?;
                    let (v, p) = opening_value(&table, &book, &b)?;
                    Some((v, m.clone(), x.games, p))
                })
                .max_by(|a, b| a.0.total_cmp(&b.0).then(a.2.cmp(&b.2)).then(b.1.cmp(&a.1)));
            if let Some((_, m, games, p)) = best {
                let ours = table
                    .measured(&Board::from_moves(geo, &m)?)
                    .map(|x| x.our_score())
                    .unwrap_or(0.5);
                eprintln!(
                    "{geo} {rule}: opening {} (Red {:.1}%, the engine {:.1}%, over {games} games){}",
                    show_list(&m),
                    100.0 * p,
                    100.0 * ours,
                    match calib {
                        Some(c) => format!(
                            ", even at book score {:+.0}, fit worth {:.0} games",
                            c.even_at(),
                            c.weight
                        ),
                        None => String::new(),
                    }
                );
                table.set_opening(geo, rule, m);
            }
        }
    }
    save_table(&table, &out)?;
    println!("wrote {out}");
    Ok(())
}

fn cmd_swap_info(args: &Args) -> Result<(), String> {
    let table = match args.get("table") {
        Some(p) => SwapTable::load(p)?,
        None => (*SwapTable::builtin()).clone(),
    };
    let book = book_from_args(args)?;
    let sizes: Vec<Geometry> = match args.get("size") {
        Some(s) => vec![Geometry::parse(s)?],
        None => Geometry::bga_sizes().to_vec(),
    };
    let rules = match args.get("rule") {
        Some(r) => vec![OpeningRule::parse(r)?],
        None => vec![OpeningRule::Pie, OpeningRule::Swap],
    };
    for geo in sizes {
        for &rule in &rules {
            let all = swaptable::decision_positions(geo, rule);
            let measured = table.positions_of(geo, rule);
            let games: u32 = measured.iter().map(|(_, x)| x.games).sum();
            println!(
                "{geo} {rule}: {} decision positions, {} measured ({games} games)",
                all.len(),
                measured.len()
            );
            if !measured.is_empty() && !table.applies(Some(&book), geo, rule) {
                println!(
                    "  measured with another book: the engine plays this size and rule from the book until it is measured again"
                );
            }
            if let Some(c) = table.calibration(geo, rule) {
                println!(
                    "  calibration: even at book score {:+.0} for Red, fit worth {:.0} games",
                    c.even_at(),
                    c.weight
                );
            }
            let describe = |m: &[usize]| -> Result<String, String> {
                let b = Board::from_moves(geo, m)?;
                let red = book_red(&book, &b).map(|(s, _)| s);
                Ok(match (table.red_score(&b, red), table.measured(&b)) {
                    (Some(p), Some(x)) => format!(
                        "Red expects {:.1}%, the engine scored {:.1}% over {} games, book says {:+} for Red",
                        100.0 * p,
                        100.0 * x.our_score(),
                        x.games,
                        red.unwrap_or(0)
                    ),
                    (Some(p), None) => format!(
                        "Red expects {:.1}% (from the book score {:+})",
                        100.0 * p,
                        red.unwrap_or(0)
                    ),
                    _ => format!("book says {:+} for Red", red.unwrap_or(0)),
                })
            };
            match table.opening(geo, rule) {
                Some(o) => println!("  opening: {} ({})", show_list(o), describe(o)?),
                None => println!("  opening: from the book"),
            }
            if let Some((plan, _)) = book.opening_plan(geo, rule) {
                println!(
                    "  book's own opening: {} ({})",
                    show_list(&plan),
                    describe(&plan)?
                );
            }
            // Decisions that differ from the book's sign rule.
            let mut differ = vec![];
            for (m, b) in &all {
                let Some((s, proven)) = book_red(&book, b) else {
                    continue;
                };
                if proven {
                    continue;
                }
                let Some(p) = table.red_score(b, Some(s)) else {
                    continue;
                };
                let book_swaps = s > 0;
                let table_swaps = p > 0.5;
                if book_swaps != table_swaps {
                    differ.push((
                        m.clone(),
                        s,
                        p,
                        table.measured(b).map(|x| x.games).unwrap_or(0),
                    ));
                }
            }
            println!(
                "  decisions that differ from the book's: {} of {}",
                differ.len(),
                all.len()
            );
            if args.flag("verbose") {
                for (m, s, p, g) in differ {
                    println!(
                        "    {:<10} book {:+5} for Red, table {:.1}% ({g} games): {}",
                        show_list(&m),
                        s,
                        100.0 * p,
                        if p > 0.5 { "swap" } else { "keep" }
                    );
                }
            }
        }
    }
    Ok(())
}
