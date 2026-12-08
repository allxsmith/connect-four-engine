// Unit tests for the post-game review (src/review.js): finding the moves,
// judging them, and, with the engine built, a whole review of a real game.
//
//   node --test test/review.test.mjs
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { C4BGA, squaresAfter } from './helpers.mjs';
import { loadEngine } from '../src/engine.js';
import '../src/review.js';

const CR = globalThis.C4Review;
const fixture = JSON.parse(
  await readFile(new URL('./fixtures/replay-859387451.json', import.meta.url))
);
const wasmPath = new URL('../engine/c4web.wasm', import.meta.url);

function pos(rows, cols, drops, rule = 'none', stateName = 'gameEnd') {
  return C4BGA.position({
    squares: squaresAfter(rows, cols, drops),
    stateName,
    rule,
    sizeLabel: `${rows}x${cols}`,
  });
}

test('replay and the end of a game', () => {
  const r = CR.replay(6, 7, [1, 2, 1, 2, 1, 2, 1]);
  assert.equal(r.winner, 'R');
  assert.equal(CR.replay(6, 7, [1, 2, 1, 2, 1, 2, 1, 3]), null, 'after a four');
  assert.equal(CR.replay(6, 7, [8]), null, 'off the board');
  assert.equal(CR.replay(2, 7, [1, 1, 1]), null, 'full column');
  // Over: a four, a full board, or BGA's end of game; never in between.
  assert.equal(CR.gameOver(pos(6, 7, fixture.drops), 'playerTurn'), true);
  const mid = pos(6, 7, fixture.drops.slice(0, 20), 'none', 'playerTurn');
  assert.equal(CR.gameOver(mid, 'playerTurn'), false);
  assert.equal(CR.gameOver(mid, 'gameEnd'), true, 'a resignation');
  assert.equal(CR.gameOver({ error: 'misread' }, 'gameEnd'), false);
});

test('the moves come from the log when they rebuild the board', () => {
  const p = pos(6, 7, fixture.drops);
  // The board alone gives an order that reaches it, not the one played.
  const fromBoard = CR.pickMoves(p, []);
  assert.equal(fromBoard.source, 'board');
  assert.equal(fromBoard.exact, false);
  assert.ok(CR.sameCells(CR.replay(6, 7, fromBoard.drops).cells, p.cells));
  // A wrong log is skipped; the right one wins.
  const wrong = [...fixture.drops];
  [wrong[0], wrong[2]] = [wrong[2], wrong[0]];
  wrong[1] = 1;
  const picked = CR.pickMoves(p, [
    { source: 'bad', drops: wrong },
    { source: 'the game log', drops: fixture.drops, swapped: false },
  ]);
  assert.equal(picked.source, 'the game log');
  assert.equal(picked.exact, true);
  assert.deepEqual(picked.drops, fixture.drops);
  // The log panel's text, newest first.
  const lines = fixture.drops
    .map((c, i) => `Player ${(i % 2) + 1} plays a disc in column ${c}`)
    .reverse();
  assert.deepEqual(CR.movesFromLogText(lines).drops, fixture.drops);
  assert.equal(CR.movesFromLogText([]), null);
});

test('watching the game records the order and the switch', () => {
  // Swap rule: three discs, the decision, a switch, then play on.
  const t = CR.newTrack();
  const drops = [5, 5, 4, 6, 4];
  CR.trackStep(t, pos(9, 9, [], 'swap', 'playerTurn'), 'playerTurn');
  for (let n = 1; n <= 3; n++) {
    const state = n === 3 ? 'playerTurnOrSwap' : 'playerTurn';
    CR.trackStep(t, pos(9, 9, drops.slice(0, n), 'swap', state), state);
  }
  assert.equal(t.swapped, null);
  // The switch: the same discs, and BGA's state moves on.
  CR.trackStep(
    t,
    pos(9, 9, drops.slice(0, 3), 'swap', 'playerTurn'),
    'playerTurn'
  );
  assert.equal(t.swapped, true);
  for (let n = 4; n <= 5; n++)
    CR.trackStep(
      t,
      pos(9, 9, drops.slice(0, n), 'swap', 'playerTurn'),
      'playerTurn'
    );
  assert.equal(t.ok, true);
  assert.deepEqual(t.drops, drops);

  // Keeping: a disc drops while BGA asks for the decision.
  const k = CR.newTrack();
  for (let n = 0; n <= 4; n++) {
    const state = n === 3 ? 'playerTurnOrSwap' : 'playerTurn';
    CR.trackStep(k, pos(9, 9, drops.slice(0, n), 'swap', state), state);
  }
  assert.equal(k.swapped, false);

  // Opened mid-game: no order.
  const late = CR.newTrack();
  CR.trackStep(late, pos(6, 7, [4, 4], 'none', 'playerTurn'), 'playerTurn');
  assert.equal(late.ok, false);
  // Two discs at once: no order either.
  const jump = CR.newTrack();
  CR.trackStep(jump, pos(6, 7, [], 'none', 'playerTurn'), 'playerTurn');
  CR.trackStep(jump, pos(6, 7, [4, 4], 'none', 'playerTurn'), 'playerTurn');
  assert.equal(jump.ok, false);
});

test('grades', () => {
  const g = (bestWin, playedWin, extra = {}) =>
    CR.grade({ played: 3, best: 4, bestWin, playedWin, ...extra }).grade;
  assert.equal(
    CR.grade({ played: 4, best: 4, bestWin: 0.6, playedWin: 0.6 }).grade,
    'best'
  );
  assert.equal(g(0.6, 0.58), 'good');
  assert.equal(g(0.6, 0.54), 'inaccuracy');
  assert.equal(g(0.6, 0.45), 'mistake');
  assert.equal(g(0.6, 0.35), 'blunder');
  // A proven win given away is a blunder, however the chances read.
  const thrown = CR.grade({
    played: 3,
    best: 4,
    bestWin: 1,
    playedWin: 0.97,
    bestResult: 'win',
    playedResult: 'draw',
  });
  assert.equal(thrown.grade, 'blunder');
  assert.match(thrown.reason, /win into a draw/);
  assert.equal(
    g(0.5, 0, { bestResult: 'draw', playedResult: 'loss' }),
    'blunder'
  );
  // Lost either way: no mistake.
  assert.equal(g(0, 0, { bestResult: 'loss', playedResult: 'loss' }), 'good');
});

test('a review with a stand-in engine', async () => {
  // The engine says column 4 everywhere, and Red's chances drop when Red
  // doesn't play it.
  const drops = [1, 4, 2, 4, 3, 4];
  const analyse = async (d) => {
    const red = d.filter((c, i) => i % 2 === 0 && c !== 4).length;
    const redWin = Math.max(0, 0.6 - 0.12 * red);
    const toMove = d.length % 2 === 0 ? 'R' : 'Y';
    const win = toMove === 'R' ? redWin : 1 - redWin;
    return { over: false, best: 4, win, result: null, pv: [4] };
  };
  const steps = [];
  const r = await CR.reviewGame(
    { size: '6x7', rows: 6, cols: 7, rule: 'none', drops },
    analyse,
    (p) => steps.push(p)
  );
  assert.equal(r.moves.length, 6);
  assert.deepEqual(
    r.moves.map((m) => m.grade),
    ['mistake', 'best', 'mistake', 'best', 'mistake', 'best']
  );
  assert.equal(r.summary.R.mistake, 3);
  assert.equal(r.summary.Y.best, 3);
  assert.ok(steps.some((p) => p.phase === 'better moves'));
  assert.match(CR.explain(r.moves[0]).detail, /Better: column 4/);
  // Cancelling stops it.
  await assert.rejects(
    CR.reviewGame(
      { rows: 6, cols: 7, rule: 'none', drops },
      analyse,
      null,
      () => true
    ),
    (e) => e.cancelled === true
  );
});

test('the switch decision is judged for whoever made it', async () => {
  // Yellow to move after the opening scores 30%: switching is right.
  const analyse = async (d) => ({
    over: false,
    best: 5,
    win: d.length === 3 ? 0.3 : 0.5,
    result: null,
  });
  const game = { rows: 9, cols: 9, rule: 'swap', drops: [5, 5, 4, 5] };
  const kept = await CR.reviewGame({ ...game, swapped: false }, analyse);
  const d = kept.moves.find((m) => m.kind === 'decision');
  assert.equal(d.played, 'keep');
  assert.equal(d.best, 'swap');
  assert.equal(d.color, 'Y');
  assert.equal(d.grade, 'blunder'); // 30% kept against 70% switched
  assert.equal(kept.moves.filter((m) => m.kind === 'opening').length, 3);
  const switched = await CR.reviewGame({ ...game, swapped: true }, analyse);
  const s = switched.moves.find((m) => m.kind === 'decision');
  assert.equal(s.color, 'R');
  assert.equal(s.grade, 'best');
  const unknown = await CR.reviewGame({ ...game, swapped: null }, analyse);
  const u = unknown.moves.find((m) => m.kind === 'decision');
  assert.equal(u.grade, null);
  assert.match(CR.explain(u).detail, /Couldn't tell/);
});

test(
  'engine: reviews the recorded replay',
  { skip: !existsSync(wasmPath) && 'engine/c4web.wasm not built (pnpm build)' },
  async () => {
    const engine = await loadEngine(await readFile(wasmPath));
    engine.run('new');
    const analyse = async (d) => {
      const a = engine.run(`analyse 6x7 100 ${d.join(' ')}`);
      assert.equal(a.ok, true, a.error);
      return a;
    };
    const r = await CR.reviewGame(
      { size: '6x7', rows: 6, cols: 7, rule: 'none', drops: fixture.drops },
      analyse
    );
    assert.equal(r.moves.length, fixture.drops.length);
    for (const m of r.moves) {
      assert.ok(
        ['best', 'good', 'inaccuracy', 'mistake', 'blunder'].includes(m.grade)
      );
      assert.ok(m.best >= 1 && m.best <= 7, `best column at move ${m.n}`);
    }
    // Yellow won: the last moves are Yellow's forced win.
    const last = r.moves[r.moves.length - 1];
    assert.equal(last.color, 'Y');
    assert.equal(last.playedResult, 'win');
    // Red lost a game the engine reckons Red stood well in: somewhere Red
    // made a mistake.
    assert.ok(r.summary.R.mistake + r.summary.R.blunder >= 1);
  }
);
