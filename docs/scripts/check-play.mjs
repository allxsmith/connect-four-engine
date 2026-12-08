// Checks the play page on a running docs site: the engine (WebAssembly, in a
// web worker) loads, opens a game, answers a move and makes a swap decision,
// and the page explains the pie and swap openings as they happen. Then the
// installable app: the manifest, the service worker, a reload with no network
// that still plays, and the Install button as Chrome with an install dialog,
// as a browser without one and as Safari on an iPhone.
// Last, the page with the headers the site sends: cross-origin isolated, so
// the engine searches on every core. Takes screenshots along the way.
//
//   pnpm --filter docs build && pnpm --filter docs serve --port 3000 --no-open &
//   pnpm --filter docs check:play [base-url] [out-dir]
//
// Needs a Playwright browser: `pnpm --filter docs exec playwright install chromium`.
// CI runs this on pull requests that touch the docs, the engine or web/.
import { mkdir } from 'node:fs/promises';
import path from 'node:path';
import { chromium, devices } from 'playwright';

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
    check(
      /runs in your browser on one core/.test(
        await page.locator('aside').textContent()
      ),
      'without cross-origin isolation the engine says it uses one core'
    );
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

  // 4. The installable app, on a phone-sized screen: the service worker keeps
  // the page and the engine, so a reload with the network off still plays.
  {
    const { context, page } = await open('light', { width: 390, height: 844 });
    const manifest = await page.evaluate(async () => {
      const link = document.querySelector('link[rel="manifest"]');
      return (await fetch(link.href)).json();
    });
    check(
      manifest.start_url === 'play' && manifest.display === 'standalone',
      'the page links the app manifest (starts on /play, full screen)'
    );
    await page.evaluate(() => navigator.serviceWorker.ready);
    await page.waitForFunction(
      () => !!navigator.serviceWorker.controller,
      null,
      {
        timeout: TIMEOUT,
      }
    );
    check(true, 'the service worker installs and controls the page');
    const kept = await page.evaluate(async () => {
      const urls = [];
      for (const name of await caches.keys()) {
        const cache = await caches.open(name);
        for (const req of await cache.keys()) urls.push(req.url);
      }
      return urls;
    });
    check(
      kept.some((u) => /\/assets\/wasm\/c4web\.[0-9a-f]+\.wasm$/.test(u)) &&
        kept.some((u) => u.endsWith('/play')),
      `the service worker keeps the play page and the engine (${kept.length} files)`
    );

    // Manual steps: headless Chromium offers no install dialog.
    const install = page.getByRole('button', { name: 'Install the app' });
    await page.locator('[data-install-state="manual"]').waitFor();
    await install.click();
    await page.getByText('Chrome on Android:').waitFor({ timeout: TIMEOUT });
    check(
      /Chrome on Android/.test(
        await page
          .getByRole('region', { name: 'Install the app' })
          .textContent()
      ),
      'without an install dialog, the button shows the menu steps'
    );

    await context.setOffline(true);
    await page.reload({ waitUntil: 'load' });
    await select(page, 'size', '6x7');
    await select(page, 'rule', 'none');
    await select(page, 'seat', 'second');
    await waitStatus(page, /Your move/);
    await page.getByRole('button', { name: 'Drop a disc in column 4' }).click();
    await page.waitForFunction(
      () => document.querySelectorAll('aside ol li').length === 3,
      null,
      { timeout: TIMEOUT }
    );
    await waitStatus(page, /Your move/);
    check(true, 'offline, the play page reloads and the engine plays');
    await page.screenshot({ path: path.join(out, 'play-offline-mobile.png') });
    await page.goto(`${base}/`, { waitUntil: 'load' });
    check(
      (await page.locator('h1').count()) > 0,
      'offline, the home page opens from the cache'
    );
    await context.setOffline(false);
    await context.close();
  }

  // 5. The Install button where the browser has an install dialog (Chrome,
  // Edge, Samsung Internet): it opens that dialog. The test stands in for
  // the browser's beforeinstallprompt event.
  {
    const { context, page } = await open('dark', { width: 412, height: 915 });
    await page.evaluate(() => {
      const e = new Event('beforeinstallprompt', { cancelable: true });
      e.prompt = async () => {
        window.installPrompted = true;
      };
      e.userChoice = Promise.resolve({ outcome: 'dismissed', platform: 'web' });
      window.dispatchEvent(e);
    });
    await page.locator('[data-install-state="prompt"]').waitFor();
    await page.getByRole('button', { name: 'Install the app' }).click();
    await page.waitForFunction(() => window.installPrompted === true);
    check(true, "the button opens the browser's install dialog");
    await page
      .getByText(/Not installed\. You can install it any time/)
      .waitFor({ timeout: TIMEOUT });
    check(true, 'a dismissed dialog says how to install later');
    await context.close();
  }

  // 6. Safari on an iPhone has no install dialog: the button shows the Add to
  // Home Screen steps.
  {
    const context = await browser.newContext({
      ...devices['iPhone 13'],
      colorScheme: 'light',
      reducedMotion: 'reduce',
    });
    const page = await context.newPage();
    page.on('pageerror', (e) => errors.push(`page error: ${e.message}`));
    await page.goto(`${base}/docs/getting-started/install-app`, {
      waitUntil: 'networkidle',
    });
    await page.locator('[data-install-state="ios"]').waitFor();
    await page.getByRole('button', { name: 'Install the app' }).click();
    await page
      .getByRole('region', { name: 'Install the app' })
      .getByText('Add to Home Screen', { exact: true })
      .waitFor({ timeout: TIMEOUT });
    const steps = await page
      .getByRole('region', { name: 'Install the app' })
      .textContent();
    check(
      /Add to Home Screen/.test(steps) && /Share/.test(steps),
      'on an iPhone, the button shows the Add to Home Screen steps'
    );
    await page
      .getByRole('region', { name: 'Install the app' })
      .screenshot({ path: path.join(out, 'install-iphone.png') });
    await context.close();
  }

  // 7. With the headers the site sends (docs/static/_headers), the page is
  // cross-origin isolated and the engine searches on every core.
  {
    const context = await browser.newContext({ reducedMotion: 'reduce' });
    await context.route('**/*', async (route) => {
      const res = await route.fetch();
      await route.fulfill({
        response: res,
        headers: {
          ...res.headers(),
          'cross-origin-opener-policy': 'same-origin',
          'cross-origin-embedder-policy': 'require-corp',
        },
      });
    });
    const page = await context.newPage();
    page.on('pageerror', (e) => errors.push(`page error: ${e.message}`));
    page.on('console', (m) => {
      if (m.type() === 'error') errors.push(`console: ${m.text()}`);
    });
    await page.goto(`${base}/play`, { waitUntil: 'networkidle' });
    check(
      await page.evaluate(() => self.crossOriginIsolated),
      'with the headers the play page is cross-origin isolated'
    );
    const cores = await page.evaluate(() =>
      Math.min(navigator.hardwareConcurrency || 1, 8)
    );
    const want = cores > 1 ? `on ${cores} cores` : 'on one core';
    await page
      .locator('aside')
      .filter({ hasText: want })
      .waitFor({ timeout: TIMEOUT });
    check(true, `the engine says it searches ${want}`);
    await select(page, 'size', '6x7');
    await select(page, 'rule', 'none');
    await select(page, 'seat', 'second');
    await waitStatus(page, /Your move/);
    await page.getByRole('button', { name: 'Drop a disc in column 4' }).click();
    await page.waitForFunction(
      () => document.querySelectorAll('aside ol li').length === 3,
      null,
      { timeout: TIMEOUT }
    );
    check(true, 'the engine on every core answers a move');
    await context.close();
  }

  check(
    errors.length === 0,
    `no errors in the page${errors.length ? `:\n${errors.join('\n')}` : ''}`
  );
} finally {
  await browser.close();
}
