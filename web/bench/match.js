// A match between two browser builds of the engine, for measuring a change
// in the browser (or Node) rather than natively: the same thing as `c4 match`,
// through the engines' text commands. Each engine is `{ run(cmd) }` returning
// the parsed JSON answer, as web/js/wasi-threads.js and
// extension/src/engine.js give them. Only one engine thinks at a time, so a
// side that searches on every core has the machine to itself.
//
// Games come in pairs: a random opening (`random` plies, the opening rule's
// swap decision included), then played twice with the engines in each seat.

/** A small seeded random number generator (mulberry32). */
export function rng(seed) {
  let s = seed >>> 0;
  return () => {
    s = (s + 0x6d2b79f5) >>> 0;
    let t = s;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

function check(answer, cmd) {
  if (!answer.ok) throw new Error(`${cmd}: ${answer.error}`);
  return answer;
}

/** A random opening with a decided result still open; null if none found. */
function opening(engine, size, rule, plies, random) {
  for (let tries = 0; tries < 100; tries++) {
    const actions = [];
    let state = check(engine.run(`state ${size} ${rule}`), 'state');
    for (let i = 0; i < plies && !state.outcome; i++) {
      const legal = state.legal;
      actions.push(legal[Math.floor(random() * legal.length)]);
      state = check(
        engine.run(`state ${size} ${rule} ${actions.join(' ')}`),
        'state'
      );
    }
    if (!state.outcome) return actions;
  }
  return null;
}

/**
 * Play one game. `seats.first` and `seats.second` are engines; returns
 * 'first', 'second' or 'draw' and the number of actions.
 */
function game(seats, size, rule, ms, start) {
  seats.first.run('new');
  if (seats.second !== seats.first) seats.second.run('new');
  const actions = [...start];
  const referee = seats.first;
  for (;;) {
    const state = check(
      referee.run(`state ${size} ${rule} ${actions.join(' ')}`),
      'state'
    );
    if (state.outcome) {
      return {
        result: state.outcome.winner || 'draw',
        plies: state.plies,
      };
    }
    const engine = seats[state.seatToAct];
    const cmd = `think ${size} ${rule} ${ms} ${actions.join(' ')}`;
    actions.push(check(engine.run(cmd), cmd).action);
  }
}

/** Elo difference for a score fraction. */
export function elo(score) {
  const s = Math.min(Math.max(score, 1e-6), 1 - 1e-6);
  return -400 * Math.log10(1 / s - 1);
}

/**
 * The log-likelihood ratio of a sequential test of elo0 against elo1 (the
 * normal approximation chess engine testers use) for these results.
 */
export function llr(wins, losses, draws, elo0, elo1) {
  const n = wins + losses + draws;
  if (wins === 0 || losses === 0 || n === 0) return 0;
  const w = wins / n;
  const d = draws / n;
  const score = w + d / 2;
  const variance = (w + d / 4 - score * score) / n;
  if (variance <= 0) return 0;
  const s0 = 1 / (1 + 10 ** (-elo0 / 400));
  const s1 = 1 / (1 + 10 ** (-elo1 / 400));
  return ((s1 - s0) * (2 * score - s0 - s1)) / (2 * variance);
}

/**
 * Play up to `pairs` pairs between `a` and `b`; stop early when the test
 * [elo0, elo1] decides (alpha = beta = 0.05). Calls onGame after each game.
 */
export function playMatch({
  a,
  b,
  size = '9x9',
  rule = 'swap',
  ms = 100,
  pairs = 100,
  random: plies = 4,
  seed = 7,
  sprt = [0, 10],
  onGame = () => {},
}) {
  const random = rng(seed);
  const bound = Math.log((1 - 0.05) / 0.05);
  let wins = 0;
  let losses = 0;
  let draws = 0;
  let verdict = null;
  for (let p = 0; p < pairs && !verdict; p++) {
    const start = opening(a, size, rule, plies, random);
    if (!start) continue;
    for (const aSeat of ['first', 'second']) {
      const seats =
        aSeat === 'first' ? { first: a, second: b } : { first: b, second: a };
      const { result, plies: length } = game(seats, size, rule, ms, start);
      if (result === 'draw') draws++;
      else if (result === aSeat) wins++;
      else losses++;
      onGame({
        pair: p + 1,
        aSeat,
        result,
        plies: length,
        wins,
        losses,
        draws,
      });
    }
    const l = llr(wins, losses, draws, sprt[0], sprt[1]);
    if (l >= bound) verdict = 'H1';
    else if (l <= -bound) verdict = 'H0';
  }
  const n = wins + losses + draws;
  const score = (wins + draws / 2) / n;
  // Standard error of the score from the games' own spread.
  const mean2 = (wins + draws / 4) / n;
  const se = Math.sqrt(Math.max(mean2 - score * score, 0) / n);
  return {
    games: n,
    wins,
    losses,
    draws,
    score,
    elo: elo(score),
    eloMargin:
      (elo(Math.min(score + 1.96 * se, 0.999)) -
        elo(Math.max(score - 1.96 * se, 0.001))) /
      2,
    llr: llr(wins, losses, draws, sprt[0], sprt[1]),
    verdict: verdict || 'undecided',
  };
}
