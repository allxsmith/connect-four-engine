// Checks the play page on a running docs site: the engine (WebAssembly, in a
// web worker) loads, opens a game, answers a move and makes a swap decision,
// and the page explains the pie and swap openings as they happen.
// Takes screenshots of the page along the way.
//
//   pnpm --filter docs build && pnpm --filter docs serve --port 3000 --no-open &
//   pnpm --filter docs check:play [base-url] [out-dir]
//
// Needs a Playwright browser: `pnpm --filter docs exec playwright install chromium`.
// CI runs this on pull requests that touch the docs, the engine or web/.
import { mkdir } from 'node:fs/promises';
import path from 'node:path';
import { chromium } from 'playwright';

const base = (process.argv[2] || 'http://localhost:3000').replace(/\/$/, '');
const out = process.argv[3] || 'screenshots';
const TIMEOUT = 30_000;

await mkdir(out, { recursive: true });
const browser = await chromium.launch();
const errors = [];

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
  await page.goto(`${base}/play`, { waitUntil: 'networkidle' });
  return { context, page };
}

const status = (page) => page.getByRole('status');
const moves = (page) => page.locator('aside ol li');
const select = (page, name, value) =>
  page.locator(`select[name="${name}"]`).selectOption(value);
const guide = (page) => page.getByRole('region', { name: /opening explained/ });
const waitStatus = (page, re) =>
  status(page).filter({ hasText: re }).waitFor({ timeout: TIMEOUT });

function check(ok, what) {
  if (!ok) throw new Error(`play page: ${what}`);
  console.log(`ok: ${what}`);
}

try {
  // 1. 6x7, no opening rule, engine first: it opens, then answers our move.
  {
    const { context, page } = await open('light');
    await waitStatus(page, /Swap opening: you place disc 1 of 3 \(Red\)/);
    check(true, 'the engine loads (9x9 swap, you first)');
    await select(page, 'size', '6x7');
    await select(page, 'rule', 'none');
    await select(page, 'seat', 'second');
    await waitStatus(page, /Your move/);
    check((await moves(page).count()) === 1, 'the engine opens as Red');
    await page.getByRole('button', { name: 'Drop a disc in column 4' }).click();
    await page.waitForFunction(
      () => document.querySelectorAll('aside ol li').length === 3,
      null,
      { timeout: TIMEOUT }
    );
    await waitStatus(page, /Your move/);
    check(true, 'the engine answers a move');
    await page.screenshot({ path: path.join(out, 'play-6x7-light.png') });
    await context.close();
  }

  // 2. 9x9 swap, you first: three opening discs, then the engine decides.
  {
    const { context, page } = await open('dark');
    await waitStatus(page, /Swap opening: you place disc 1 of 3 \(Red\)/);
    check(
      /You place the first three discs: Red, Yellow, Red\. Then the engine picks a side/.test(
        await guide(page).textContent()
      ),
      'the page explains the swap opening before the first disc'
    );
    const drop = (col) =>
      page
        .getByRole('button', { name: `Drop a disc in column ${col}` })
        .click();
    await drop(5);
    await waitStatus(page, /Swap opening: you place disc 2 of 3 \(Yellow\)/);
    check(true, 'the status asks you for the yellow opening disc');
    await drop(5);
    await waitStatus(page, /Swap opening: you place disc 3 of 3 \(Red\)/);
    await drop(4);
    await page.waitForFunction(
      () => {
        const items = [...document.querySelectorAll('aside ol li')];
        return items.length >= 4 && /switch|keep/.test(items[3].textContent);
      },
      null,
      { timeout: TIMEOUT }
    );
    check(true, 'the engine makes the swap decision');
    await waitStatus(
      page,
      /The engine (kept Yellow|switched to Red), so you play/
    );
    check(
      /(kept Yellow|switched to take Red), so you play/.test(
        await guide(page).textContent()
      ),
      'the page says what the engine decided and which colour you play'
    );
    await page.screenshot({ path: path.join(out, 'play-9x9-swap-dark.png') });
    await context.close();
  }

  // 3. 10x10 pie, you second: the engine opens, you decide.
  {
    const { context, page } = await open('light', { width: 390, height: 844 });
    await select(page, 'size', '10x10');
    await select(page, 'rule', 'pie');
    await select(page, 'seat', 'second');
    await page
      .getByRole('button', { name: 'Keep Yellow' })
      .waitFor({ timeout: TIMEOUT });
    await waitStatus(page, /Your call: the engine placed the first disc/);
    check(
      /The engine places the first disc\. Then you decide/.test(
        await guide(page).textContent()
      ),
      'the page explains the pie decision that is yours'
    );
    check(true, 'you get the pie decision on 10x10');
    await page.getByRole('button', { name: 'Switch to Red' }).click();
    await page.waitForFunction(
      () => document.querySelectorAll('aside ol li').length >= 3,
      null,
      { timeout: TIMEOUT }
    );
    check(true, 'the engine plays on after you switch');
    await page.screenshot({
      path: path.join(out, 'play-10x10-pie-mobile.png'),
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
