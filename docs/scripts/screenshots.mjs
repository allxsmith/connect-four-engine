// Takes screenshots of a running docs site, for reviewing a pull request.
//
//   pnpm --filter docs build && pnpm --filter docs serve --port 3000 --no-open &
//   pnpm --filter docs screenshots [base-url] [out-dir]
//
// Needs a Playwright browser: `pnpm --filter docs exec playwright install chromium`.
// CI runs this on pull requests that touch the docs and uploads the pictures
// as a workflow artifact; nothing is published.
import { mkdir } from 'node:fs/promises';
import path from 'node:path';
import { chromium } from 'playwright';

const base = (process.argv[2] || 'http://localhost:3000').replace(/\/$/, '');
const out = process.argv[3] || 'screenshots';

const desktop = { width: 1280, height: 800 };
const mobile = { width: 390, height: 844 };

// focus: scroll this heading or element to the top before the picture.
const shots = [
  { name: 'home-light', url: '/', scheme: 'light' },
  { name: 'home-dark', url: '/', scheme: 'dark' },
  { name: 'home-variants', url: '/', scheme: 'light', focus: 'h2' },
  {
    name: 'evaluation-threats',
    url: '/docs/how-it-works/evaluation',
    scheme: 'light',
    focus: '#threats',
  },
  {
    name: 'opening-rules-swap',
    url: '/docs/variants/opening-rules',
    scheme: 'dark',
    focus: '#swap',
  },
  {
    name: 'install-terminal',
    url: '/docs/getting-started/install',
    scheme: 'light',
  },
  { name: 'cli-reference', url: '/docs/cli/usage', scheme: 'dark' },
  { name: 'not-found', url: '/no-such-page', scheme: 'light' },
  { name: 'home-mobile', url: '/', scheme: 'light', viewport: mobile },
];

await mkdir(out, { recursive: true });
const browser = await chromium.launch();
try {
  for (const shot of shots) {
    const context = await browser.newContext({
      viewport: shot.viewport || desktop,
      deviceScaleFactor: 2,
      colorScheme: shot.scheme,
      // The hero then shows the finished game instead of a frame mid-animation.
      reducedMotion: 'reduce',
    });
    const page = await context.newPage();
    await page.goto(base + shot.url, { waitUntil: 'networkidle' });
    await page.evaluate(() => document.fonts.ready);
    if (shot.focus) {
      await page
        .locator(shot.focus)
        .first()
        .evaluate((el) =>
          window.scrollTo(
            0,
            el.getBoundingClientRect().top + window.scrollY - 80
          )
        );
      await page.waitForTimeout(300);
    }
    const file = path.join(out, `${shot.name}.png`);
    await page.screenshot({ path: file });
    console.log(file);
    await context.close();
  }
} finally {
  await browser.close();
}
