// Browser tests on the practice board: the built extension (extension/dist)
// in Chromium, on the docs site's practice table
// (docs/src/components/PracticeTable/table.js, the very file the site uses),
// served at https://connect4.allxsmith.com/practice by Playwright's network
// routing on a bare test page (test/practice-harness.html). Nothing here
// reaches the real site or BGA.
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
const harness = await readFile(
  new URL('./practice-harness.html', import.meta.url),
  'utf8'
);
const tableJs = await readFile(
  new URL('../../docs/src/components/PracticeTable/table.js', import.meta.url),
  'utf8'
);

const SITE = 'https://connect4.allxsmith.com';

let context;
let profile;
let extensionId;

before(async () => {
  assert.ok(
    existsSync(join(dist, 'engine', 'c4web.wasm')),
    'build the extension first'
  );
  profile = await mkdtemp(join(tmpdir(), 'c4practice-'));
  context = await chromium.launchPersistentContext(profile, {
    channel: 'chromium',
    headless: true,
    args: [`--disable-extensions-except=${dist}`, `--load-extension=${dist}`],
  });
  await context.route('**/*', (route) => {
    const url = new URL(route.request().url());
    if (url.protocol === 'chrome-extension:') return route.continue();
    if (url.hostname === 'connect4.allxsmith.com') {
      if (url.pathname === '/practice-table.js') {
        return route.fulfill({
          status: 200,
          contentType: 'text/javascript',
          body: tableJs,
        });
      }
      return route.fulfill({
        status: 200,
        contentType: 'text/html',
        body: harness,
      });
    }
    return route.abort();
  });
  let [worker] = context.serviceWorkers();
  if (!worker) worker = await context.waitForEvent('serviceworker');
  extensionId = new URL(worker.url()).host;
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

async function practice(query) {
  const page = await context.newPage();
  page.on('pageerror', (e) => console.error('page error:', e.message));
  await page.goto(`${SITE}/practice?${new URLSearchParams(query)}`);
  await page.waitForSelector('#c4bga-badge');
  return page;
}

const badge = (page) => page.locator('#c4bga-badge');
const flag = (page) => page.locator('#c4bga-badge .c4bga-flag');
const button = (page, name) =>
  page.locator(`#c4bga-badge [data-c4bga="${name}"]`);
const discs = (page) => page.locator('#board .disc').count();

async function untilGameEnds(page, ms = 150_000) {
  try {
    await page.waitForFunction(
      () => window.gameui?.gamedatas.gamestate.name === 'gameEnd',
      null,
      { timeout: ms }
    );
  } catch (err) {
    const where = await page.evaluate(() => ({
      state: window.gameui?.gamedatas.gamestate,
      actions: window.practiceInfo?.actions,
      badge: document.getElementById('c4bga-badge')?.textContent,
    }));
    throw new Error(`${err.message}\n${JSON.stringify(where)}`);
  }
  return page.evaluate(() => window.practiceInfo);
}

test('the practice board reads as a Training table, and suggest never plays', async () => {
  await setOptions({ allowAuto: false, startMode: 'suggest', thinkSeconds: 1 });
  const page = await practice({ size: '6x7', rule: 'none' });
  assert.match(
    await badge(page).textContent(),
    /Practice board \(Training mode\)/
  );
  assert.match(await flag(page).textContent(), /OFF/);
  await button(page, 'on').click();
  await flag(page).filter({ hasText: 'SUGGEST' }).waitFor();
  await page
    .locator('#c4bga-badge [data-c4bga="move"]')
    .filter({ hasText: /^Column \d+$/ })
    .waitFor({ timeout: 30_000 });
  assert.equal(await page.locator('.c4bga-suggest').count(), 1);
  await page.waitForTimeout(2000);
  assert.equal(await discs(page), 0, 'suggest mode must not play');
  await page.close();
});

test('confirm mode plays on "Play it", and the table answers', async () => {
  await setOptions({ allowAuto: false, startMode: 'confirm', thinkSeconds: 1 });
  const page = await practice({ size: '9x9', rule: 'swap', seat: 'first' });
  await button(page, 'on').click();
  await button(page, 'play').waitFor({ timeout: 30_000 });
  await button(page, 'play').click();
  // Under swap the first player places three discs in a row.
  await page.waitForFunction(
    () => document.querySelectorAll('#board .disc').length === 1
  );
  await page.close();
});

test('rated and Arena practice tables switch on only against approved opponents, and Auto only at Arena ones', async () => {
  await setOptions({ approvedOpponents: '', allowAuto: true });
  let page = await practice({ mode: 'rated', botName: 'DadPlays' });
  await flag(page).filter({ hasText: 'OFF' }).waitFor();
  assert.equal(await button(page, 'on').count(), 0);
  assert.match(await badge(page).textContent(), /Off: rated game/);
  await page.close();

  await setOptions({ approvedOpponents: 'dadplays', startMode: 'suggest' });
  page = await practice({ mode: 'rated', botName: 'DadPlays', size: '6x7' });
  assert.match(
    await badge(page).textContent(),
    /Practice board: rated game against DadPlays/
  );
  await button(page, 'on').click();
  await flag(page).filter({ hasText: 'SUGGEST' }).waitFor();
  assert.equal(await button(page, 'mode-auto').isDisabled(), true);
  await page.close();

  // Arena: a stranger stays off; an approved name switches on, and Auto
  // can be picked there (for showing the engine to a friend).
  page = await practice({ mode: 'arena', botName: 'Stranger' });
  await flag(page).filter({ hasText: 'OFF' }).waitFor();
  assert.equal(await button(page, 'on').count(), 0);
  assert.match(await badge(page).textContent(), /Off: Arena game/);
  await page.close();

  page = await practice({ mode: 'arena', botName: 'DadPlays', size: '6x7' });
  assert.match(
    await badge(page).textContent(),
    /Practice board: Arena game against DadPlays/
  );
  await button(page, 'on').click();
  await flag(page).filter({ hasText: 'SUGGEST' }).waitFor();
  assert.equal(await button(page, 'mode-auto').isDisabled(), false);
  await button(page, 'mode-auto').click();
  await flag(page).filter({ hasText: 'AUTO-PLAY ON' }).waitFor();
  await page.waitForFunction(
    () => document.querySelectorAll('#board .disc').length >= 2,
    null,
    { timeout: 60_000 }
  );
  await page.close();
  await setOptions({ approvedOpponents: '', allowAuto: false });
});

// The fixed pause: every auto-played move takes at least the set time, even
// a book move the engine answers at once, and the badge says it's pausing.
test("auto-play's fixed pause: each move takes at least the set time", async () => {
  await setOptions({ allowAuto: true, autoPauseSeconds: 2 });
  const page = await practice({ size: '6x7', rule: 'none', seat: 'first' });
  await button(page, 'on').click();
  await button(page, 'mode-auto').click();
  await flag(page).filter({ hasText: 'AUTO-PLAY ON' }).waitFor();
  await page
    .locator('#c4bga-badge [data-c4bga="detail"]')
    .filter({ hasText: /Fixed pause: every move takes at least 2 s/ })
    .waitFor({ timeout: 30_000 });
  await page.waitForFunction(() => window.practiceTimes.length >= 6, null, {
    timeout: 60_000,
  });
  // The opponent answers in about 50 ms; our moves wait out the pause.
  const gaps = await page.evaluate(() =>
    window.practiceTimes.slice(1, 6).map((t, i) => t - window.practiceTimes[i])
  );
  assert.ok(
    gaps.filter((g) => g >= 1900).length >= 2,
    `no 2 second pauses: ${gaps.map(Math.round).join(', ')}`
  );
  await page.close();
  await setOptions({ allowAuto: false, autoPauseSeconds: 1 });
});

// After each move auto-play checks, 5 seconds on, that the move registered.
// A think on the next move that runs past that check (as on a clock, once
// out of the book) must not read as a move the table never took.
test('auto-play keeps going when a think runs past the check that its move registered', async () => {
  await setOptions({ allowAuto: true, thinkSeconds: 12 });
  const page = await practice({
    size: '8x9',
    rule: 'none',
    table: 'long-think',
  });
  await button(page, 'on').click();
  await button(page, 'mode-auto').click();
  await flag(page).filter({ hasText: 'AUTO-PLAY ON' }).waitFor();
  // Wait for a move that came more than 5 seconds after the opponent's, and
  // the opponent's answer to it. Auto-play stopping on the way fails this.
  const longThink = () => {
    const t = window.practiceTimes;
    for (let i = 1; i < t.length - 1; i++)
      if (t[i] - t[i - 1] > 5200) return true;
    return false;
  };
  await page
    .waitForFunction(longThink, null, { timeout: 120_000 })
    .catch(() => {});
  assert.match(
    await flag(page).textContent(),
    /AUTO-PLAY ON/,
    await badge(page).textContent()
  );
  assert.ok(
    await page.evaluate(longThink),
    `no think ran past 5 seconds: ${await page.evaluate(() => window.practiceInfo.actions.join(' '))}`
  );
  await page.close();
});

// Auto-play whole games on every size and rule, from both seats, with both
// ways of showing a colour switch and with the opponent both keeping and
// swapping: the helper must never misread the table or stop.
const GAMES = [];
for (const [i, size] of ['6x7', '8x9', '9x8', '9x9', '10x10'].entries()) {
  for (const [j, rule] of ['none', 'pie', 'swap'].entries()) {
    const n = i * 3 + j;
    GAMES.push({
      size,
      rule,
      seat: n % 2 ? 'second' : 'first',
      recolour: n % 4 < 2 ? 'players' : 'discs',
      botDecision: Math.floor(n / 2) % 2 ? 'swap' : 'keep',
      confirm: n % 5 === 0 ? '1' : '0',
      table: `auto-${size}-${rule}`,
    });
  }
}
// One game on a clock, so the helper thinks on its own clock.
GAMES.push({
  size: '9x9',
  rule: 'swap',
  seat: 'second',
  recolour: 'players',
  botDecision: 'keep',
  clock: '60+3',
  table: 'auto-clock',
});

for (const g of GAMES) {
  test(`auto-play wins: ${g.size} ${g.rule}, you ${g.seat}, opponent ${
    g.rule === 'none' ? 'plays' : g.botDecision + 's'
  }, recolour ${g.recolour}${g.confirm === '1' ? ', confirm moves' : ''}${
    g.clock ? `, clock ${g.clock}` : ''
  }`, async () => {
    await setOptions({ allowAuto: true, thinkSeconds: 0.3 });
    const page = await practice(g);
    await button(page, 'on').click();
    await button(page, 'mode-auto').click();
    await flag(page).filter({ hasText: 'AUTO-PLAY ON' }).waitFor();
    const info = await untilGameEnds(page);
    assert.match(
      await flag(page).textContent(),
      /AUTO-PLAY ON/,
      await badge(page).textContent()
    );
    assert.equal(
      info.outcome.you,
      'won',
      `the engine should beat the practice bot: ${info.actions.join(' ')}`
    );
    if (g.rule !== 'none') {
      assert.ok(
        info.actions.includes('swap') || info.actions.includes('keep'),
        'the colour decision was made'
      );
    }
    await page.close();
  });
}
