// Checks the practice board on a running docs site, without the extension:
// the BGA-shaped table is there (squares, clocks, players, BGA's game object),
// the built-in opponent answers (random and the engine), the pie decision's
// Swap colours button and the Confirm step work, and the clock runs.
// Takes screenshots along the way. The extension on this page is tested in
// extension/test/practice.test.mjs.
//
//   pnpm --filter docs build && pnpm --filter docs serve --port 3000 --no-open &
//   pnpm --filter docs check:practice [base-url] [out-dir]
//
// Needs a Playwright browser: `pnpm --filter docs exec playwright install chromium`.
import { mkdir } from 'node:fs/promises';
import path from 'node:path';
import { chromium } from 'playwright';

const base = (process.argv[2] || 'http://localhost:3000').replace(/\/$/, '');
const out = process.argv[3] || 'screenshots';
const TIMEOUT = 30_000;

await mkdir(out, { recursive: true });
const browser = await chromium.launch();
const errors = [];

function check(ok, what) {
  if (!ok) throw new Error(`practice board: ${what}`);
  console.log(`ok: ${what}`);
}

async function open(scheme, viewport = { width: 1280, height: 900 }) {
  const context = await browser.newContext({
    viewport,
    deviceScaleFactor: 2,
    colorScheme: scheme,
    reducedMotion: 'reduce',
  });
  const page = await context.newPage();
  page.on('pageerror', (e) => errors.push(`page error: ${e.message}`));
  page.on('console', (m) => {
    if (m.type() === 'error') errors.push(`console: ${m.text()}`);
  });
  await page.goto(`${base}/practice`, { waitUntil: 'networkidle' });
  await page.locator('#board .square').first().waitFor({ timeout: TIMEOUT });
  return { context, page };
}

const select = (page, name, value) =>
  page.locator(`select[name="${name}"]`).selectOption(value);
const discs = (page) => page.locator('#board .disc').count();
const untilDiscs = (page, n) =>
  page.waitForFunction(
    (k) => document.querySelectorAll('#board .disc').length >= k,
    n,
    { timeout: TIMEOUT }
  );
const state = (page) =>
  page.evaluate(() => ({ ...window.gameui.gamedatas.gamestate }));

try {
  // 1. The default table: 9x9 swap, a clock, BGA's game object.
  {
    const { context, page } = await open('light');
    check((await page.locator('#board .square').count()) === 81, '9x9 board');
    const g = await page.evaluate(() => ({
      game: window.gameui.game_name,
      size: window.bgaGameData.tableOptions[100].valueLabel,
      rule: window.bgaGameData.tableOptions[101].valueLabel,
      mode: window.bgaGameData.tableOptions[201].valueLabel,
      players: Object.keys(window.gameui.gamedatas.players).length,
    }));
    check(
      g.game === 'connectfour' &&
        g.size === '9x9' &&
        g.rule === 'Swap rule' &&
        g.mode === 'Training mode' &&
        g.players === 2,
      `BGA's game object: ${JSON.stringify(g)}`
    );
    check(
      (await page.locator('.timeToThink').count()) === 2,
      'two clocks on the table'
    );
    await page.waitForTimeout(2200);
    const clocks = await page.locator('.timeToThink').allTextContents();
    check(
      clocks.includes('3:00') && clocks.some((c) => /^2:5\d$/.test(c)),
      `the clock on move runs: ${clocks}`
    );
    check(
      /No helper badge yet/.test(
        await page.locator('[data-practice="helper"]').textContent()
      ),
      'without the extension, the page says so'
    );
    await page.screenshot({ path: path.join(out, 'practice-9x9-light.png') });
    await context.close();
  }

  // 2. 6x7, no rule, random opponent, confirm each move.
  {
    const { context, page } = await open('dark');
    await select(page, 'size', '6x7');
    await select(page, 'rule', 'none');
    await select(page, 'opponent', 'random');
    await page.locator('input[name="confirm"]').check();
    await page.waitForFunction(
      () => document.querySelectorAll('#board .square').length === 42
    );
    await page.locator('#square_4_1').click();
    check(
      (await state(page)).name === 'confirmMove',
      'a disc waits for Confirm'
    );
    await page.locator('#generalactions').getByText('Confirm').click();
    await untilDiscs(page, 2);
    check(
      (await state(page)).name === 'playerTurn',
      'the random opponent answers'
    );
    check(
      (await page.locator('#square_4_6 .disc').count()) === 1,
      'the disc landed at the bottom of column 4'
    );
    await page.screenshot({ path: path.join(out, 'practice-6x7-dark.png') });
    await context.close();
  }

  // 3. Pie, you second: the engine opens, you swap with BGA's button.
  {
    const { context, page } = await open('light');
    await select(page, 'rule', 'pie');
    await select(page, 'seat', 'second');
    await select(page, 'opponent', 'engine');
    await untilDiscs(page, 1);
    await page.waitForFunction(
      () => window.gameui.gamedatas.gamestate.name === 'playerTurnOrSwap',
      null,
      { timeout: TIMEOUT }
    );
    check(true, 'the engine opens, and the pie decision is yours');
    await page.locator('#generalactions').getByText('Swap colours').click();
    await page
      .locator('[data-practice="moves"]')
      .filter({ hasText: /swap/ })
      .waitFor({ timeout: TIMEOUT });
    await untilDiscs(page, 2);
    check(true, 'after your swap, the engine plays on');
    await context.close();
  }

  // 4. A phone.
  {
    const { context, page } = await open('light', { width: 390, height: 844 });
    await select(page, 'size', '10x10');
    await page.waitForFunction(
      () => document.querySelectorAll('#board .square').length === 100
    );
    const wide = await page.evaluate(
      () => document.getElementById('board').getBoundingClientRect().right
    );
    check(wide <= 390, `10x10 fits a phone (${Math.round(wide)} px)`);
    await page.screenshot({
      path: path.join(out, 'practice-10x10-mobile.png'),
      fullPage: true,
    });
    await context.close();
  }

  check(
    errors.length === 0,
    `no errors in the page${errors.length ? `:\n${errors.join('\n')}` : ''}`
  );
} finally {
  await browser.close();
}
