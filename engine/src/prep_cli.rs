//! `c4 prep`: prepare for one opponent from their past games (see
//! `c4engine::prep`), and measure whether the prep wins more.

use super::{default_threads, load_book, weights_named, Args};
use c4engine::board::Geometry;
use c4engine::opening::{OpeningRule, Outcome, Seat};
use c4engine::prep::{
    self, from_bga_log, play_vs, read_games, GameLine, Opponent, Prep, PrepConfig,
};
use c4engine::search::{Engine, EvalKind, Limits};
use c4engine::selfplay::Rng;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;

pub const USAGE: &str = "\
  c4 prep import --log FILE --opponent NAME[,NAME...] --size 9x9 --rule swap
                 [--table N] [--out GAMES]  (append one game from a BGA replay log)
  c4 prep build  --games GAMES --size 9x9 --rule swap --out PREP [--nodes 400000]
                 [--prior 1] [--margin 0.03] [--risk 0.06] [--max-ply 30] [--book builtin]
  c4 prep slips  --games GAMES --size 9x9 --rule swap [--nodes 400000] [--min 0.1] [--top 20]
  c4 prep history --size 9x9 --rule swap --games 40 --out GAMES [opponent] [--nodes N]
  c4 prep test   --prep PREP --size 9x9 --rule swap [--games 200] [opponent] [--nodes N]
                 [--opp-replay GAMES] [--threads N] [--seed 1]
     opponent: [--opp-weights handmade] [--opp-eval classic|net] [--opp-book none|builtin|PATH]
               [--opp-depth N | --opp-nodes N | --opp-time S] [--opp-noise 0]
";

pub fn run(sub: &str, args: &Args) -> Result<(), String> {
    match sub {
        "import" => cmd_import(args),
        "build" => cmd_build(args),
        "slips" => cmd_slips(args),
        "history" => cmd_history(args),
        "test" => cmd_test(args),
        other => Err(format!(
            "unknown prep command '{other}' (import, build, slips, history or test)\n\n{USAGE}"
        )),
    }
}

fn games_from(args: &Args, key: &str) -> Result<Vec<GameLine>, String> {
    let path = args.get(key).ok_or(format!("--{key} FILE is required"))?;
    let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))?;
    read_games(&text)
}

fn cmd_import(args: &Args) -> Result<(), String> {
    let geo = args.size("9x9")?;
    let rule = args.rule("swap")?;
    let path = args.get("log").ok_or("--log FILE is required")?;
    let log = std::fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))?;
    let names: Vec<String> = args
        .get("opponent")
        .ok_or("--opponent NAME is required")?
        .split(',')
        .map(|s| s.trim().to_string())
        .collect();
    let g = from_bga_log(&log, geo, rule, &names, args.get("table").unwrap_or(""))?;
    match args.get("out") {
        Some(out) => {
            use std::io::Write;
            let mut f = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(out)
                .map_err(|e| format!("cannot open {out}: {e}"))?;
            writeln!(f, "{g}").map_err(|e| e.to_string())?;
            eprintln!("added to {out}: {g}");
        }
        None => println!("{g}"),
    }
    Ok(())
}

/// Our engine for building and testing: the tuned evaluation (the size's
/// network where it has one) and the built-in book unless --book says otherwise.
fn our_engine(args: &Args, geo: Geometry) -> Result<Engine, String> {
    args.engine(
        geo,
        weights_named(args.get("weights").unwrap_or("tuned"), geo)?,
    )
}

fn cmd_build(args: &Args) -> Result<(), String> {
    let geo = args.size("9x9")?;
    let rule = args.rule("swap")?;
    let games = games_from(args, "games")?;
    let out = args.get("out").ok_or("--out PREP is required")?;
    let cfg = PrepConfig {
        limits: Limits {
            nodes: Some(args.num("nodes", 400_000u64)?),
            ..Default::default()
        },
        prior: args.num("prior", 1.0)?,
        margin: args.num("margin", 0.03)?,
        risk: args.num("risk", 0.06)?,
        max_ply: args.num("max-ply", 30)?,
    };
    let mut e = our_engine(args, geo)?;
    let t = Instant::now();
    let (prep, model, stats) = prep::build(&games, geo, rule, &mut e, &cfg);
    prep.save(out)?;
    println!(
        "{geo} {rule}: {} games, the opponent seen at {} positions; {} prepared actions ({} searches, {:.0}s) -> {out}",
        model.games,
        model.positions(),
        prep.len(),
        stats.searches,
        t.elapsed().as_secs_f64()
    );
    for (seat, with, plain) in &stats.seats {
        println!(
            "  we play {}: expected {:.1}% with the prep, {:.1}% without (both judged from their past games)",
            if *seat == Seat::First { "first" } else { "second" },
            100.0 * with,
            100.0 * plain
        );
    }
    Ok(())
}

fn cmd_slips(args: &Args) -> Result<(), String> {
    let geo = args.size("9x9")?;
    let rule = args.rule("swap")?;
    let games = games_from(args, "games")?;
    let limits = Limits {
        nodes: Some(args.num("nodes", 400_000u64)?),
        ..Default::default()
    };
    let mut e = our_engine(args, geo)?;
    let list = prep::slips(&games, geo, rule, &mut e, limits, args.num("min", 0.1)?);
    let top: usize = args.num("top", 20)?;
    println!(
        "{} costly actions by the opponent in {} games (cost = their expected result given away):",
        list.len(),
        games
            .iter()
            .filter(|g| g.geo == geo && g.rule == rule)
            .count()
    );
    for s in list.iter().take(top) {
        let line: Vec<String> = s.line.iter().map(|a| a.to_string()).collect();
        println!(
            "  after [{}] played {} ({}x), best {}: {:.0}% -> {:.0}%",
            line.join(" "),
            s.played,
            s.times,
            s.best,
            100.0 * s.before,
            100.0 * s.after
        );
    }
    Ok(())
}

/// The stand-in opponent (or the real one's lines, replayed).
fn opponent(args: &Args, geo: Geometry, seed: u64) -> Result<Opponent, String> {
    let w = weights_named(args.get("opp-weights").unwrap_or("handmade"), geo)?;
    let mut e = Engine::new(geo, w, args.num("hash", 64usize)?);
    e.set_book(load_book(args.get("opp-book").unwrap_or("none"))?);
    e.set_eval(EvalKind::parse(args.get("opp-eval").unwrap_or("classic"))?);
    let mut limits = Limits::default();
    if let Some(d) = args.get("opp-depth") {
        limits.depth = Some(d.parse().map_err(|_| format!("bad --opp-depth {d}"))?);
    } else if let Some(n) = args.get("opp-nodes") {
        limits.nodes = Some(n.parse().map_err(|_| format!("bad --opp-nodes {n}"))?);
    } else if let Some(t) = args.get("opp-time") {
        limits = Limits::seconds(t.parse().map_err(|_| format!("bad --opp-time {t}"))?);
    } else {
        limits.depth = Some(8);
    }
    let replay = match args.get("opp-replay") {
        Some(_) => Some(prep::Model::from_games(
            &games_from(args, "opp-replay")?,
            geo,
            args.rule("swap")?,
        )),
        None => None,
    };
    Ok(Opponent {
        engine: e,
        limits,
        replay,
        noise: args.num("opp-noise", 0.0)?,
        rng: Rng::new(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1),
    })
}

fn our_limits(args: &Args) -> Result<Limits, String> {
    let mut l = Limits::default();
    if let Some(n) = args.get("nodes") {
        l.nodes = Some(n.parse().map_err(|_| format!("bad --nodes {n}"))?);
    } else {
        l = Limits::seconds(args.num("time", 0.1)?);
    }
    Ok(l)
}

/// Result of one game for us, and the game.
struct Played {
    job: usize,
    us: Seat,
    with_prep: bool,
    score: f64,
    line: GameLine,
    prepped: u32,
}

/// Play `jobs` games on every core: (seed, our seat, with the prep).
fn play_jobs(
    args: &Args,
    geo: Geometry,
    rule: OpeningRule,
    prep: Option<&Prep>,
    jobs: &[(u64, Seat, bool)],
) -> Result<Vec<Played>, String> {
    let limits = our_limits(args)?;
    let threads: usize = args.num("threads", default_threads())?;
    let next = AtomicUsize::new(0);
    let out = Mutex::new(vec![]);
    let err = Mutex::new(None);
    let done = AtomicUsize::new(0);
    let quiet = args.flag("quiet");
    std::thread::scope(|s| {
        for _ in 0..threads.clamp(1, jobs.len().max(1)) {
            s.spawn(|| {
                let mut ours = match our_engine(args, geo) {
                    Ok(e) => e,
                    Err(e) => {
                        *err.lock().unwrap() = Some(e);
                        return;
                    }
                };
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= jobs.len() {
                        break;
                    }
                    let (seed, us, with_prep) = jobs[i];
                    let mut opp = match opponent(args, geo, seed) {
                        Ok(o) => o,
                        Err(e) => {
                            *err.lock().unwrap() = Some(e);
                            return;
                        }
                    };
                    let p = if with_prep { prep } else { None };
                    let (o, actions, prepped) =
                        play_vs(&mut ours, p, limits, &mut opp, geo, rule, us);
                    let score = match o {
                        Outcome::Draw => 0.5,
                        Outcome::Win(s) if s == us => 1.0,
                        Outcome::Win(_) => 0.0,
                    };
                    let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                    if !quiet && n.is_multiple_of(20) {
                        eprintln!("  {n}/{} games", jobs.len());
                    }
                    out.lock().unwrap().push(Played {
                        job: i,
                        us,
                        with_prep,
                        score,
                        line: GameLine {
                            geo,
                            rule,
                            opp: us.other(),
                            actions,
                            tag: format!("seed{seed}"),
                        },
                        prepped,
                    });
                }
            });
        }
    });
    if let Some(e) = err.into_inner().unwrap() {
        return Err(e);
    }
    let mut v = out.into_inner().unwrap();
    v.sort_by_key(|p| p.job);
    Ok(v)
}

fn cmd_history(args: &Args) -> Result<(), String> {
    let geo = args.size("9x9")?;
    let rule = args.rule("swap")?;
    let n: u64 = args.num("games", 40)?;
    let seed: u64 = args.num("seed", 1000)?;
    let out = args.get("out").ok_or("--out GAMES is required")?;
    let jobs: Vec<(u64, Seat, bool)> = (0..n)
        .map(|i| {
            (
                seed + i,
                if i % 2 == 0 {
                    Seat::First
                } else {
                    Seat::Second
                },
                false,
            )
        })
        .collect();
    let played = play_jobs(args, geo, rule, None, &jobs)?;
    let text: String = played.iter().map(|p| format!("{}\n", p.line)).collect();
    std::fs::write(out, text).map_err(|e| format!("cannot write {out}: {e}"))?;
    let score: f64 = played.iter().map(|p| p.score).sum::<f64>() / played.len() as f64;
    println!(
        "{} games against the opponent -> {out}; we scored {:.1}%",
        played.len(),
        100.0 * score
    );
    Ok(())
}

/// Mean and its standard error.
fn mean_se(xs: &[f64]) -> (f64, f64) {
    let n = xs.len() as f64;
    if n < 2.0 {
        return (xs.first().copied().unwrap_or(0.0), 0.0);
    }
    let m = xs.iter().sum::<f64>() / n;
    let var = xs.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (n - 1.0);
    (m, (var / n).sqrt())
}

fn cmd_test(args: &Args) -> Result<(), String> {
    let geo = args.size("9x9")?;
    let rule = args.rule("swap")?;
    let path = args.get("prep").ok_or("--prep PREP is required")?;
    let prep = Prep::load(path)?;
    if prep.geo != geo || prep.rule != rule {
        return Err(format!(
            "{path} is for {} {}, not {geo} {rule}",
            prep.geo, prep.rule
        ));
    }
    let n: u64 = args.num("games", 200)?;
    let seed: u64 = args.num("seed", 1)?;
    // The same seeds with and without the prep, both seats.
    let mut jobs = vec![];
    for i in 0..n {
        let us = if i % 2 == 0 {
            Seat::First
        } else {
            Seat::Second
        };
        jobs.push((seed + i, us, true));
        jobs.push((seed + i, us, false));
    }
    let t = Instant::now();
    let played = play_jobs(args, geo, rule, Some(&prep), &jobs)?;
    if let Some(out) = args.get("record") {
        let text: String = played
            .iter()
            .map(|p| {
                format!(
                    "{} # {}\n",
                    p.line,
                    if p.with_prep { "prep" } else { "plain" }
                )
            })
            .collect();
        std::fs::write(out, text).map_err(|e| format!("cannot write {out}: {e}"))?;
    }
    let pick = |prep: bool, seat: Option<Seat>| -> Vec<f64> {
        played
            .iter()
            .filter(|p| p.with_prep == prep && seat.is_none_or(|s| p.us == s))
            .map(|p| p.score)
            .collect()
    };
    let used = played
        .iter()
        .filter(|p| p.with_prep && p.prepped > 0)
        .count();
    let (a, sa) = mean_se(&pick(true, None));
    let (b, sb) = mean_se(&pick(false, None));
    // Paired by seed: the same opponent noise and seat with and without.
    let diffs: Vec<f64> = played
        .chunks(2)
        .filter(|c| c.len() == 2)
        .map(|c| {
            let (w, wo) = if c[0].with_prep {
                (c[0].score, c[1].score)
            } else {
                (c[1].score, c[0].score)
            };
            w - wo
        })
        .collect();
    let (d, sd) = mean_se(&diffs);
    println!(
        "{geo} {rule}: with the prep {:.1}% +/- {:.1}, without {:.1}% +/- {:.1} ({} games each); prep used in {} games, {:.0}s",
        100.0 * a,
        196.0 * sa,
        100.0 * b,
        196.0 * sb,
        n,
        used,
        t.elapsed().as_secs_f64()
    );
    for seat in [Seat::First, Seat::Second] {
        let (x, _) = mean_se(&pick(true, Some(seat)));
        let (y, _) = mean_se(&pick(false, Some(seat)));
        println!(
            "  we play {}: {:.1}% with, {:.1}% without",
            if seat == Seat::First {
                "first"
            } else {
                "second"
            },
            100.0 * x,
            100.0 * y
        );
    }
    let z = if sd > 0.0 { d / sd } else { 0.0 };
    println!(
        "  difference {:+.1} points +/- {:.1} (95%), z = {:.2}: {}",
        100.0 * d,
        196.0 * sd,
        z,
        if z > 1.96 {
            "the prep scores more"
        } else if z < -1.96 {
            "the prep scores less"
        } else {
            "no clear difference"
        }
    );
    Ok(())
}
