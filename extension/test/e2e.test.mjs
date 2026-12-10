// Browser tests: load the built extension (extension/dist) into Chromium and
// point it at a mock Board Game Arena table (test/mock-table.html), served
// at a boardgamearena.com address by Playwright's network routing. Nothing
// here ever reaches the real BGA.
//
//   pnpm --filter extension build && pnpm --filter extension test:e2e
import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { readFile, mkdtemp, rm } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';

const dist = fileURLToPath(new URL('../dist', import.meta.url));
const mock = await readFile(
  new URL('./mock-table.html', import.meta.url),
  'utf8'
);

let context;
let profile;
let extensionId;

before(async () => {
  assert.ok(
    existsSync(join(dist, 'engine', 'c4web.wasm')),
    'build the extension first'
  );
  profile = await mkdtemp(join(tmpdir(), 'c4bga-'));
  context = await chromium.launchPersistentContext(profile, {
    channel: 'chromium',
    headless: true,
    args: [`--disable-extensions-except=${dist}`, `--load-extension=${dist}`],
  });
  // Every boardgamearena.com request gets the mock table, and nothing else
  // leaves the machine.
  await context.route('**/*', (route) => {
    const url = new URL(route.request().url());
    if (
      url.hostname === 'boardgamearena.com' ||
      url.hostname.endsWith('.boardgamearena.com')
    ) {
      return route.fulfill({
        status: 200,
        contentType: 'text/html',
        body: mock,
      });
    }
    if (url.protocol === 'chrome-extension:') return route.continue();
    return route.abort();
  });
  let [worker] = context.serviceWorkers();
  if (!worker) worker = await context.waitForEvent('serviceworker');
  extensionId = new URL(worker.url()).host;
  // The options page opens itself on install: wait for it and close it, so
  // it can't take over a tab a test is using.
  for (let i = 0; i < 50; i++) {
    const options = context
      .pages()
      .find((p) => p.url().startsWith('chrome-extension://'));
    if (options) {
      await options.close();
      break;
    }
    await new Promise((r) => setTimeout(r, 100));
  }
});

after(async () => {
  await context?.close();
  if (profile) await rm(profile, { recursive: true, force: true });
});

async function setOptions(values) {
  const page = await context.newPage();
  await page.goto(`chrome-extension://${extensionId}/src/options.html`);
  await page.evaluate((v) => chrome.storage.sync.set(v), values);
  await page.close();
}

async function table(query) {
  const page = await context.newPage();
  page.on('pageerror', (e) => console.error('page error:', e.message));
  await page.goto(
    `https://boardgamearena.com/1/connectfour?${new URLSearchParams(query)}`
  );
  await page.waitForSelector('#c4bga-badge');
  return page;
}

const badge = (page) => page.locator('#c4bga-badge');
const flag = (page) => page.locator('#c4bga-badge .c4bga-flag');
const button = (page, name) =>
  page.locator(`#c4bga-badge [data-c4bga="${name}"]`);

async function discCount(page) {
  return page.locator('#board .disc').count();
}

async function untilGameEnds(page, ms = 150_000) {
  try {
    await page.waitForFunction(
      () => window.gameui.gamedatas.gamestate.name === 'gameEnd',
      null,
      { timeout: ms }
    );
  } catch (err) {
    // Say where it stuck: the mock's state and log, and the badge.
    const where = await page.evaluate(() => ({
      state: window.gameui.gamedatas.gamestate,
      log: window.mockLog,
      badge: document.getElementById('c4bga-badge')?.textContent,
    }));
    throw new Error(`${err.message}\n${JSON.stringify(where)}`);
  }
  return page.evaluate(() => ({
    winner: window.mockWinner,
    log: window.mockLog,
  }));
}

test('rated, Arena and spectated tables stay off, with no way to switch on', async () => {
  for (const q of [
    { mode: 'Normal' },
    { mode: 'Arena', size: '9x9', rule: 'swap' },
    { spectator: '1' },
  ]) {
    const page = await table(q);
    await assert.doesNotReject(flag(page).filter({ hasText: 'OFF' }).waitFor());
    assert.equal(await button(page, 'on').count(), 0, JSON.stringify(q));
    assert.match(await badge(page).textContent(), /Off:/);
    await page.close();
  }
});

test('rated tables switch on only against approved opponents, and never auto-play', async () => {
  // Someone else on the list: still off.
  await setOptions({ approvedOpponents: 'SomeoneElse', allowAuto: true });
  let page = await table({
    size: '6x7',
    rule: 'none',
    mode: 'Normal',
    opponent: 'DadPlays',
  });
  await flag(page).filter({ hasText: 'OFF' }).waitFor();
  assert.equal(await button(page, 'on').count(), 0);
  assert.match(await badge(page).textContent(), /Off: rated game/);
  await page.close();

  // On the list (any case): can be switched on, suggests, no auto.
  await setOptions({
    approvedOpponents: 'someoneelse\n  dadplays ',
    allowAuto: true,
    startMode: 'suggest',
  });
  page = await table({
    size: '6x7',
    rule: 'none',
    mode: 'Normal',
    opponent: 'DadPlays',
  });
  assert.match(await badge(page).textContent(), /Rated game against DadPlays/);
  await button(page, 'on').click();
  await flag(page).filter({ hasText: 'SUGGEST' }).waitFor();
  await page
    .locator('#c4bga-badge [data-c4bga="move"]')
    .filter({ hasText: /^Column \d+$/ })
    .waitFor({ timeout: 30_000 });
  assert.equal(await button(page, 'mode-auto').isDisabled(), true);
  await page.waitForTimeout(2000);
  assert.equal(await discCount(page), 0, 'suggest mode must not play');
  // Confirm mode's "Play it" works there.
  await button(page, 'mode-confirm').click();
  await button(page, 'play').click();
  await page.waitForFunction(
    () => document.querySelectorAll('#board .disc').length >= 2
  );

  // Taking the name off the list switches it off mid-game.
  await setOptions({ approvedOpponents: '' });
  await flag(page).filter({ hasText: 'OFF' }).waitFor();
  assert.equal(await button(page, 'on').count(), 0);
  await page.close();
  await setOptions({ allowAuto: false });
});

test('Arena tables (9x9 swap) switch on only against approved opponents', async () => {
  await setOptions({ approvedOpponents: 'Uesugi Senya', allowAuto: true });
  let page = await table({
    size: '9x9',
    rule: 'swap',
    mode: 'Arena',
    opponent: 'Stranger',
  });
  await flag(page).filter({ hasText: 'OFF' }).waitFor();
  assert.equal(await button(page, 'on').count(), 0);
  assert.match(await badge(page).textContent(), /Off: Arena game/);
  await page.close();

  page = await table({
    size: '9x9',
    rule: 'swap',
    mode: 'Arena',
    opponent: 'uesugi senya',
  });
  assert.match(
    await badge(page).textContent(),
    /Arena game against uesugi senya, on your approved list/
  );
  await button(page, 'on').click();
  await flag(page).filter({ hasText: 'SUGGEST' }).waitFor();
  await page
    .locator('#c4bga-badge [data-c4bga="move"]')
    .filter({ hasText: /^Column \d+$/ })
    .waitFor({ timeout: 30_000 });
  await page.waitForTimeout(2000);
  assert.equal(await discCount(page), 0, 'suggest mode must not play');
  await page.close();
  await setOptions({ approvedOpponents: '', allowAuto: false });
});

test('Arena auto-play against an approved opponent, and off when the opponent changes', async () => {
  // Without the option, Auto can't be picked even against an approved name.
  await setOptions({ approvedOpponents: 'Uesugi Senya', allowAuto: false });
  const arena = { size: '9x9', rule: 'swap', mode: 'Arena' };
  let page = await table({ ...arena, opponent: 'uesugi senya' });
  await button(page, 'on').click();
  await flag(page).filter({ hasText: 'SUGGEST' }).waitFor();
  assert.equal(await button(page, 'mode-auto').isDisabled(), true);
  await page.close();

  // With it, Auto plays at the Arena table, badge and Stop on show.
  await setOptions({
    approvedOpponents: 'Uesugi Senya\nDeep4_engine',
    allowAuto: true,
  });
  page = await table({ ...arena, opponent: 'uesugi senya' });
  await button(page, 'on').click();
  assert.equal(await button(page, 'mode-auto').isDisabled(), false);
  await button(page, 'mode-auto').click();
  await flag(page).filter({ hasText: 'AUTO-PLAY ON' }).waitFor();
  assert.equal(await button(page, 'stop').count(), 1);
  await page.waitForFunction(
    () => document.querySelectorAll('#board .disc').length >= 2,
    null,
    { timeout: 60_000 }
  );
  // The opponent becomes a stranger: the helper switches off.
  await page.evaluate(() => {
    const me = String(window.gameui.player_id);
    for (const [id, p] of Object.entries(window.mock.players))
      if (id !== me) p.name = 'Stranger';
  });
  await flag(page).filter({ hasText: 'OFF' }).waitFor();
  assert.match(await badge(page).textContent(), /Off: Arena game/);
  await page.close();

  // The opponent becomes another approved name: Auto stops, back to suggest.
  page = await table({ ...arena, opponent: 'uesugi senya' });
  await button(page, 'on').click();
  await button(page, 'mode-auto').click();
  await flag(page).filter({ hasText: 'AUTO-PLAY ON' }).waitFor();
  await page.evaluate(() => {
    const me = String(window.gameui.player_id);
    for (const [id, p] of Object.entries(window.mock.players))
      if (id !== me) p.name = 'Deep4_engine';
  });
  await flag(page).filter({ hasText: 'SUGGEST' }).waitFor();
  // Still on, and Auto can be picked again by hand against the new name.
  assert.equal(
    await button(page, 'mode-auto').getAttribute('aria-pressed'),
    'false'
  );
  assert.equal(await button(page, 'mode-auto').isDisabled(), false);
  await page.close();
  await setOptions({ approvedOpponents: '', allowAuto: false });
});

test('suggest mode shows the move and never plays it', async () => {
  await setOptions({ allowAuto: false, startMode: 'suggest' });
  const page = await table({ size: '6x7', rule: 'none', mode: 'Training' });
  assert.match(await flag(page).textContent(), /OFF/);
  await button(page, 'on').click();
  await flag(page).filter({ hasText: 'SUGGEST' }).waitFor();
  await page
    .locator('#c4bga-badge [data-c4bga="move"]')
    .filter({ hasText: /^Column \d+$/ })
    .waitFor({ timeout: 30_000 });
  assert.equal(await page.locator('.c4bga-suggest').count(), 1);
  // Auto can't be picked while the options don't allow it.
  assert.equal(await button(page, 'mode-auto').isDisabled(), true);
  // "Play it" keeps its place in the row, greyed out, so nothing shifts.
  assert.equal(await button(page, 'play').count(), 1);
  assert.equal(await button(page, 'play').isDisabled(), true);
  await page.waitForTimeout(2500);
  assert.equal(await discCount(page), 0, 'suggest mode must not play');
  await page.close();
});

test('confirm mode plays only when "Play it" is pressed', async () => {
  await setOptions({ allowAuto: false, startMode: 'confirm' });
  const page = await table({ size: '6x7', rule: 'none', mode: 'Training' });
  await button(page, 'on').click();
  await flag(page).filter({ hasText: 'CONFIRM' }).waitFor();
  await page
    .locator('#c4bga-badge [data-c4bga="play"]:not([disabled])')
    .waitFor({ timeout: 30_000 });
  assert.equal(await discCount(page), 0);
  await button(page, 'play').click();
  // Our disc, then the mock opponent's.
  await page.waitForFunction(
    () => document.querySelectorAll('#board .disc').length >= 2
  );
  // On the opponent's turn the button stays in place, greyed out.
  assert.equal(await button(page, 'play').count(), 1);
  await page.close();
});

test('auto-play needs the option and a choice at the table, and plays a whole game', async () => {
  await setOptions({
    allowAuto: true,
    startMode: 'suggest',
    reviewSeconds: 0.1,
  });
  const page = await table({
    size: '6x7',
    rule: 'none',
    mode: 'Training',
    confirm: '1',
  });
  // No review while the game is on.
  assert.equal(await button(page, 'review').count(), 0, 'review mid-game');
  await button(page, 'on').click();
  // Switching on never starts auto by itself.
  await flag(page).filter({ hasText: 'SUGGEST' }).waitFor();
  await button(page, 'mode-auto').click();
  await flag(page).filter({ hasText: 'AUTO-PLAY ON' }).waitFor();
  assert.equal(await button(page, 'stop').count(), 1);
  const { winner, log } = await untilGameEnds(page);
  assert.equal(
    winner,
    '1',
    `the engine should beat the mock: ${JSON.stringify(log)}`
  );
  assert.ok(
    log.some((e) => e.confirmed),
    'BGA confirm step pressed'
  );
  assert.ok(!log.some((e) => e.illegal), 'no illegal clicks');
  // The game was logged.
  const opt = await context.newPage();
  await opt.goto(`chrome-extension://${extensionId}/src/options.html`);
  await opt.waitForTimeout(1000);
  const logs = await opt.evaluate(() =>
    chrome.storage.local.get('c4bgaLogs').then((x) => x.c4bgaLogs || [])
  );
  await opt.close();
  assert.ok(
    logs.some((l) => l.tableId === '424242' && l.events.some((e) => e.played)),
    'game logged'
  );

  // The game is over: review it, in the order it was played.
  await button(page, 'review').click();
  const summary = page.locator('#c4bga-badge [data-c4bga="summary"]');
  await summary.waitFor({ timeout: 120_000 });
  assert.match(await summary.textContent(), /\d/);
  assert.equal(
    await page.locator('#c4bga-badge [data-c4bga="order"]').count(),
    0,
    'move order known'
  );
  const verdict = page.locator('#c4bga-badge [data-c4bga="verdict"]');
  assert.ok((await verdict.textContent()).length > 0);
  // Stepping moves on; closing goes back to the badge.
  const first = await page.locator('#c4bga-badge').textContent();
  await button(page, 'review-next').click();
  await page.waitForFunction(
    (t) => document.getElementById('c4bga-badge').textContent !== t,
    first
  );
  await button(page, 'review-close').click();
  await button(page, 'review').waitFor();
  await page.close();
});

for (const [rule, swapStyle] of [
  ['swap', 'players'],
  ['swap', 'discs'],
  ['pie', 'players'],
  ['pie', 'discs'],
]) {
  test(`${rule} rule, deciding as second player (BGA recolours ${swapStyle})`, async () => {
    await setOptions({ allowAuto: true });
    const page = await table({
      size: '9x9',
      rule,
      mode: 'Training',
      seat: '2',
      swapStyle,
      table: `${rule}-${swapStyle}`,
    });
    await button(page, 'on').click();
    await button(page, 'mode-auto').click();
    await flag(page).filter({ hasText: 'AUTO-PLAY ON' }).waitFor();
    const { winner, log } = await untilGameEnds(page);
    assert.ok(!log.some((e) => e.illegal), JSON.stringify(log));
    // Auto-play must still be on: no misread or stop along the way.
    assert.match(
      await flag(page).textContent(),
      /AUTO-PLAY ON/,
      await badge(page).textContent()
    );
    assert.equal(
      winner,
      '2',
      `the engine should beat the mock: ${JSON.stringify(log)}`
    );
    await page.close();
  });
}

test('a board it cannot read stops auto-play', async () => {
  await setOptions({ allowAuto: true });
  const page = await table({
    size: '6x7',
    rule: 'none',
    mode: 'Training',
    seat: '2',
    table: 'misread',
  });
  await button(page, 'on').click();
  await button(page, 'mode-auto').click();
  await flag(page).filter({ hasText: 'AUTO-PLAY ON' }).waitFor();
  await page.evaluate(() => window.mock.floatDisc());
  await flag(page).filter({ hasText: 'SUGGEST' }).waitFor({ timeout: 10_000 });
  assert.match(await badge(page).textContent(), /misread|stopped/i);
  await page.close();
});

test('replays: analysis only, no play buttons', async () => {
  const page = await table({
    size: '6x7',
    rule: 'none',
    mode: 'Normal',
    archive: '1',
  });
  await button(page, 'on').click();
  await page
    .locator('#c4bga-badge [data-c4bga="move"]')
    .filter({ hasText: /^Column \d+$/ })
    .waitFor({ timeout: 30_000 });
  for (const b of ['mode-auto', 'mode-confirm', 'play', 'review'])
    assert.equal(await button(page, b).count(), 0, b);
  await page.close();
});
