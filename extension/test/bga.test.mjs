// Unit tests for the page-reading logic (src/bga.js) and, when it has been
// built, the engine itself (engine/c4web.wasm): node --test test/
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { C4BGA, squaresAfter } from './helpers.mjs';
import { loadEngine } from '../src/engine.js';
import { createPonderer, ponderCmd, validPonderGame } from '../src/ponder.js';

const fixture = JSON.parse(
  await readFile(new URL('./fixtures/replay-859387451.json', import.meta.url))
);
const wasmPath = new URL('../engine/c4web.wasm', import.meta.url);

test('table option labels', () => {
  assert.equal(C4BGA.parseRule('None'), 'none');
  assert.equal(C4BGA.parseRule('Pie rule'), 'pie');
  assert.equal(C4BGA.parseRule('Swap rule (after 3 discs)'), 'swap');
  assert.equal(C4BGA.parseRule('Something new'), null);
  assert.deepEqual(C4BGA.parseSize('6x7'), { rows: 6, cols: 7 });
  assert.deepEqual(C4BGA.parseSize('10 x 10'), { rows: 10, cols: 10 });
  assert.equal(C4BGA.parseGameMode('Normal mode'), 'rated');
  assert.equal(C4BGA.parseGameMode('Training mode'), 'training');
  assert.equal(C4BGA.parseGameMode('Arena mode'), 'arena');
  assert.equal(C4BGA.parseGameMode(''), 'unknown');
  assert.equal(C4BGA.parseIncrement(fixture.speedLabel), 7);
  assert.equal(C4BGA.parseIncrement('+0:30 per turn'), 30);
  assert.equal(C4BGA.parseIncrement('Turn-based'), null);
});

test('approved names with spaces, odd characters and escapes', () => {
  const list = 'Uesugi Senya\nplay 4 fun\nI Love You More Than\nDeep4_engine';
  const at = (name) =>
    C4BGA.approvedOpponents({ 1: { name: 'Me' }, 2: { name } }, '1', list).ok;
  assert.equal(at('Uesugi Senya'), true);
  assert.equal(at('uesugi\u00a0senya'), true, 'non-breaking space');
  assert.equal(at('Uesugi&nbsp;Senya'), true, 'escaped space');
  assert.equal(at('play\u200b 4 fun'), true, 'zero-width space');
  assert.equal(at('I  Love You More Than '), true);
  assert.equal(at('DEEP4_ENGINE'), true);
  assert.equal(at('Deep4_engine2'), false);
  assert.equal(at('Uesugi'), false);
  assert.equal(C4BGA.normalizeName('Tom &amp; Jerry'), 'tom & jerry');
  assert.equal(C4BGA.parseGameMode('Arena mode'), 'arena');
});

test('approved opponents for rated games', () => {
  const players = {
    11: { name: 'Me' },
    22: { name: 'DadPlays' },
  };
  assert.deepEqual(
    C4BGA.parseApproved(' dadplays \n\n@Other  Acct\r\nDADPLAYS'),
    ['dadplays', 'other acct']
  );
  assert.deepEqual(C4BGA.parseApproved(''), []);
  // Empty list: never, exactly as before.
  assert.equal(C4BGA.approvedOpponents(players, '11', '').ok, false);
  // On the list, whatever the case and spacing.
  const yes = C4BGA.approvedOpponents(players, '11', 'someone\n  DADPLAYS ');
  assert.equal(yes.ok, true);
  assert.deepEqual(yes.opponents, ['DadPlays']);
  // Not on the list.
  const no = C4BGA.approvedOpponents(players, '11', 'dadplays2');
  assert.equal(no.ok, false);
  assert.deepEqual(no.unlisted, ['DadPlays']);
  // Your own name on the list doesn't count for your opponent.
  assert.equal(C4BGA.approvedOpponents(players, '11', 'me').ok, false);
  // An opponent whose name can't be read, or no opponent at all: off.
  assert.equal(
    C4BGA.approvedOpponents(
      { 11: { name: 'Me' }, 22: { name: '' } },
      '11',
      'me'
    ).ok,
    false
  );
  assert.equal(
    C4BGA.approvedOpponents({ 11: { name: 'Me' } }, '11', 'me').ok,
    false
  );
  // Every opponent must be listed.
  assert.equal(
    C4BGA.approvedOpponents(
      { ...players, 33: { name: 'Stranger' } },
      '11',
      'dadplays'
    ).ok,
    false
  );
});

test('clock text', () => {
  assert.equal(C4BGA.parseClock('1:21'), 81);
  assert.equal(C4BGA.parseClock('12:05'), 725);
  assert.equal(C4BGA.parseClock('1:02:03'), 3723);
  assert.equal(C4BGA.parseClock('-0:05'), 0);
  assert.equal(C4BGA.parseClock('--:--'), null);
  assert.equal(C4BGA.clockArg(81, 7), '81+7');
  assert.equal(C4BGA.clockArg(null, 7), null);
});

test('the recorded replay reads back move for move', () => {
  for (let n = 0; n <= fixture.drops.length; n++) {
    const drops = fixture.drops.slice(0, n);
    const pos = C4BGA.position({
      squares: squaresAfter(6, 7, drops),
      stateName: 'playerTurn',
      rule: 'none',
      sizeLabel: fixture.sizeLabel,
    });
    assert.ifError(pos.error);
    assert.equal(pos.plies, n);
    // Any legal order is fine; it must give the same board.
    const replayed = squaresAfter(6, 7, pos.actions.map(Number));
    assert.deepEqual(
      replayed.map((s) => s.color),
      squaresAfter(6, 7, drops).map((s) => s.color),
      `after ${n} discs`
    );
    assert.equal(pos.toMove, n % 2 === 0 ? 'ff0000' : 'ffff00');
  }
});

test('colours swapped by BGA still read as first and second mover', () => {
  // Yellow dropped first (a switch recoloured the players).
  const drops = [4, 4, 3, 5, 2];
  const pos = C4BGA.position({
    squares: squaresAfter(6, 7, drops, (i) =>
      i % 2 === 0 ? 'ffff00' : 'ff0000'
    ),
    stateName: 'playerTurn',
    rule: 'none',
    sizeLabel: '6x7',
  });
  assert.ifError(pos.error);
  assert.equal(pos.first, 'ffff00');
  assert.equal(pos.toMove, 'ff0000');
  // An even count needs the last-move mark.
  const even = C4BGA.position({
    squares: squaresAfter(6, 7, [4, 4, 3, 5], (i) =>
      i % 2 === 0 ? 'ffff00' : 'ff0000'
    ),
    stateName: 'playerTurn',
    rule: 'none',
    sizeLabel: '6x7',
  });
  assert.equal(even.first, 'ffff00');
  assert.equal(even.toMove, 'ffff00');
});

test('swap and pie decisions', () => {
  const big = (drops, stateName, rule) =>
    C4BGA.position({
      squares: squaresAfter(9, 9, drops),
      stateName,
      rule,
      sizeLabel: '9x9',
    });
  // Swap rule: the decision after three discs.
  let pos = big([5, 5, 4], 'playerTurnOrSwap', 'swap');
  assert.ifError(pos.error);
  assert.equal(pos.decision, true);
  assert.deepEqual(pos.actions, ['5', '5', '4']);
  // Swapped: three discs, and a plain turn.
  pos = big([5, 5, 4], 'playerTurn', 'swap');
  assert.deepEqual(pos.actions, ['5', '5', '4', 'swap']);
  // Past the decision either way.
  pos = big([5, 5, 4, 6], 'playerTurn', 'swap');
  assert.deepEqual(pos.actions, ['5', '5', '4', 'keep', '6']);
  // Pie: after one disc.
  pos = big([5], 'playerTurnOrSwap', 'pie');
  assert.equal(pos.decision, true);
  assert.deepEqual(
    C4BGA.position({
      squares: squaresAfter(9, 9, [5]),
      stateName: 'playerTurn',
      rule: 'pie',
      sizeLabel: '9x9',
    }).actions,
    ['5', 'swap']
  );
  // BGA asking at the wrong moment is a rule mismatch, not a guess.
  assert.match(big([5, 5], 'playerTurnOrSwap', 'swap').error, /decision/);
  assert.match(big([5], 'playerTurnOrSwap', 'none').error, /opening rule/);
});

test('misread boards are refused', () => {
  const squares = squaresAfter(6, 7, [4, 4, 4]);
  // A floating disc.
  const floating = squares.map((s) =>
    s.x === 1 && s.y === 3 ? { ...s, color: 'ff0000' } : s
  );
  assert.match(
    C4BGA.position({
      squares: floating,
      stateName: 'playerTurn',
      rule: 'none',
      sizeLabel: '6x7',
    }).error,
    /floats/
  );
  // Too many of one colour.
  const lopsided = squaresAfter(6, 7, [1, 2, 3], () => 'ff0000');
  assert.match(
    C4BGA.position({
      squares: lopsided,
      stateName: 'playerTurn',
      rule: 'none',
      sizeLabel: '6x7',
    }).error,
    /add up/
  );
  // Size disagrees with the table options.
  assert.match(
    C4BGA.position({
      squares,
      stateName: 'playerTurn',
      rule: 'none',
      sizeLabel: '9x9',
    }).error,
    /table says/
  );
  assert.match(
    C4BGA.position({
      squares,
      stateName: 'playerTurn',
      rule: null,
      sizeLabel: '6x7',
    }).error,
    /rule/
  );
  assert.match(C4BGA.position({ squares: [] }).error, /no board/);
});

test('landing squares', () => {
  const pos = C4BGA.position({
    squares: squaresAfter(6, 7, [4, 4]),
    stateName: 'playerTurn',
    rule: 'none',
    sizeLabel: '6x7',
  });
  assert.deepEqual(C4BGA.landingSquare(pos, 3), { x: 4, y: 4 });
  assert.deepEqual(C4BGA.landingSquare(pos, 0), { x: 1, y: 6 });
  const full = C4BGA.position({
    squares: squaresAfter(6, 7, [1, 1, 1, 1, 1, 1]),
    stateName: 'playerTurn',
    rule: 'none',
    sizeLabel: '6x7',
  });
  assert.equal(C4BGA.landingSquare(full, 0), null);
});

test(
  'engine: the replay ends in a win for the second seat',
  { skip: !existsSync(wasmPath) && 'engine/c4web.wasm not built (pnpm build)' },
  async () => {
    const engine = await loadEngine(await readFile(wasmPath));
    const pos = C4BGA.position({
      squares: squaresAfter(6, 7, fixture.drops),
      stateName: 'gameEnd',
      rule: 'none',
      sizeLabel: '6x7',
    });
    const state = engine.run(
      `state ${pos.size} ${pos.rule} ${pos.actions.join(' ')}`
    );
    assert.equal(state.ok, true, state.error);
    assert.equal(state.outcome.winner, fixture.winner);
    assert.equal(state.outcome.color, 'yellow');
  }
);

test(
  'engine: answers each position of the replay with a legal move',
  { skip: !existsSync(wasmPath) && 'engine/c4web.wasm not built' },
  async () => {
    const engine = await loadEngine(await readFile(wasmPath));
    for (const n of [0, 1, 10, 20, 37]) {
      const pos = C4BGA.position({
        squares: squaresAfter(6, 7, fixture.drops.slice(0, n)),
        stateName: 'playerTurn',
        rule: 'none',
        sizeLabel: '6x7',
      });
      const state = engine.run(
        `state ${pos.size} ${pos.rule} ${pos.actions.join(' ')}`
      );
      const out = engine.run(
        `clock ${pos.size} ${pos.rule} ${C4BGA.clockArg(20, 7)} ${pos.actions.join(' ')}`
      );
      assert.equal(out.ok, true, out.error);
      assert.ok(state.legal.includes(out.action), `${out.action} after ${n}`);
      assert.ok(out.budgetMs <= 27000);
    }
  }
);

test(
  'engine: makes the swap decision and plays on after keep',
  { skip: !existsSync(wasmPath) && 'engine/c4web.wasm not built' },
  async () => {
    const engine = await loadEngine(await readFile(wasmPath));
    const pos = C4BGA.position({
      squares: squaresAfter(9, 9, [5, 5, 4]),
      stateName: 'playerTurnOrSwap',
      rule: 'swap',
      sizeLabel: '9x9',
    });
    const out = engine.run(
      `clock ${pos.size} ${pos.rule} 30+5 ${pos.actions.join(' ')}`
    );
    assert.equal(out.ok, true, out.error);
    assert.ok(['swap', 'keep'].includes(out.action));
    const after = engine.run(
      `clock ${pos.size} ${pos.rule} 30+5 ${pos.actions.join(' ')} keep`
    );
    assert.match(after.action, /^\d+$/);
  }
);

test('ponder: commands and game strings', () => {
  assert.equal(
    ponderCmd('9x9 swap 5 5 4 keep 6', 250),
    'ponder 9x9 swap 250 5 5 4 keep 6'
  );
  assert.equal(ponderCmd('6x7 none', 100), 'ponder 6x7 none 100');
  assert.ok(validPonderGame('10x10 pie 6 swap 7'));
  assert.ok(validPonderGame('6x7 none'));
  assert.ok(!validPonderGame('6x7 none; new'));
  assert.ok(!validPonderGame('think 6x7 none 9999'));
  assert.ok(!validPonderGame(42));
});

test('ponder: slices run until stopped, and stop at once', async () => {
  const cmds = [];
  let depth = 0;
  const fake = {
    run(cmd) {
      cmds.push(cmd);
      return { ok: true, pondering: true, depth: ++depth, solved: false };
    },
  };
  let pings = 0;
  let clock = 0;
  const p = createPonderer(async () => fake, {
    sliceMs: 50,
    keepAliveMs: 100,
    keepAlive: () => pings++,
    now: () => (clock += 30),
  });
  assert.equal(p.start('9x9 swap 5 5 4 keep'), true);
  assert.equal(p.start('bad input'), false);
  while (cmds.length < 5) await new Promise((r) => setTimeout(r, 0));
  p.stop();
  await p.idle();
  const n = cmds.length;
  await new Promise((r) => setTimeout(r, 5));
  assert.equal(cmds.length, n, 'no slice after stop');
  assert.ok(cmds.every((c) => c === 'ponder 9x9 swap 50 5 5 4 keep'));
  assert.ok(pings >= 1, 'kept the worker alive');
  assert.equal(p.active, false);
});

test('ponder: ends on its own at the cap, a solved position or an error', async () => {
  let clock = 0;
  const forever = { run: () => ({ ok: true, pondering: true, depth: 3 }) };
  const capped = createPonderer(async () => forever, {
    maxMs: 1000,
    now: () => (clock += 100),
  });
  capped.start('6x7 none 4');
  await capped.idle();
  assert.equal(capped.active, false);
  assert.ok(capped.stats.slices >= 1 && capped.stats.slices < 10);

  const solved = createPonderer(async () => ({
    run: () => ({ ok: true, pondering: true, depth: 9, solved: true }),
  }));
  solved.start('6x7 none 4');
  await solved.idle();
  assert.equal(solved.stats.slices, 1);

  const broken = createPonderer(async () => ({
    run: () => ({ ok: false, error: 'the game is over' }),
  }));
  broken.start('6x7 none 4');
  await broken.idle();
  assert.equal(broken.active, false);
});

test(
  "engine: ponders the opponent's position, then answers from it",
  { skip: !existsSync(wasmPath) && 'engine/c4web.wasm not built' },
  async () => {
    const engine = await loadEngine(await readFile(wasmPath));
    engine.run('new');
    // Red has just played its 7th disc; Yellow (the opponent) is to move.
    const game = '9x9 none 5 4 5 4 6 6 3';
    const p = createPonderer(async () => engine, { sliceMs: 60 });
    p.start(game);
    while (p.stats.slices < 4) await new Promise((r) => setTimeout(r, 0));
    p.stop();
    await p.idle();
    assert.ok(p.stats.depth >= 4, `pondered to depth ${p.stats.depth}`);
    const out = engine.run('think 9x9 none 100 5 4 5 4 6 6 3 7');
    assert.equal(out.ok, true, out.error);
    assert.match(out.action, /^\d+$/);
  }
);

test('auto-play: Training tables, and Arena tables against approved names only', () => {
  const ok = C4BGA.autoPlayAllowed;
  // Training (the gate has no rated flag).
  assert.equal(ok({ ok: true, analysis: false }), true);
  // Arena, every opponent approved.
  assert.equal(
    ok({ ok: true, analysis: false, rated: true, arena: true, approved: true }),
    true
  );
  // Other rated tables, even against approved names: suggest and Play it only.
  assert.equal(
    ok({
      ok: true,
      analysis: false,
      rated: true,
      arena: false,
      approved: true,
    }),
    false
  );
  // An Arena gate that doesn't say the opponents are approved.
  assert.equal(
    ok({ ok: true, analysis: false, rated: true, arena: true }),
    false
  );
  // Off tables (strangers, unknown mode, watching), replays, no gate.
  assert.equal(ok({ ok: false, label: 'Off: Arena game' }), false);
  assert.equal(ok({ ok: true, analysis: true }), false);
  assert.equal(ok(null), false);
  assert.equal(ok(undefined), false);
});

test('the same opponents, in any order, case or spacing', () => {
  const same = C4BGA.sameOpponents;
  assert.equal(same(['Deep4_engine'], ['deep4_ENGINE']), true);
  assert.equal(same(['Uesugi Senya'], ['uesugi senya']), true);
  assert.equal(same(['A', 'B'], ['b', 'a']), true);
  // Another name, even an approved one, isn't the same opponent.
  assert.equal(same(['Deep4_engine'], ['RazarSharp']), false);
  assert.equal(same(['A'], ['A', 'B']), false);
  // Nothing to compare: never the same.
  assert.equal(same([], []), false);
  assert.equal(same(null, ['A']), false);
  assert.equal(same(['A'], undefined), false);
});

test("Auto's fixed pause: every move takes at least the set time", () => {
  const wait = C4BGA.autoPauseMs;
  // A quick move (book, forced) waits out the rest of the pause.
  assert.equal(wait(1, 100, null), 900);
  assert.equal(wait(1, 0, 180), 1000);
  // A move that already took the pause or longer doesn't wait.
  assert.equal(wait(1, 1000, 180), 0);
  assert.equal(wait(1, 6500, 180), 0);
  // Off at 0 or when unset; capped at 10 seconds.
  assert.equal(wait(0, 0, null), 0);
  assert.equal(wait(undefined, 0, null), 0);
  assert.equal(wait(60, 0, null), 10_000);
  // Never on a low clock.
  assert.equal(wait(1, 0, C4BGA.LOW_CLOCK_SECONDS - 1), 0);
  assert.equal(wait(1, 0, C4BGA.LOW_CLOCK_SECONDS), 1000);
  // The same length every time: no randomness.
  const runs = new Set(Array.from({ length: 50 }, () => wait(2, 250, 120)));
  assert.deepEqual([...runs], [1750]);
});
