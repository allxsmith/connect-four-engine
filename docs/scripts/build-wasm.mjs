// Builds the engine for the browser and puts it where the play page loads it
// from: docs/src/components/PlayEngine/wasm/ (not committed). The site's
// build and start scripts run this first, so the page always plays the
// engine in this checkout, opening book included. Two builds:
//
// - c4web.wasm (wasm32-unknown-unknown): one thread, for every browser.
// - c4web-threads.wasm (wasm32-wasip1-threads): every core, for pages that
//   are cross-origin isolated (docs/static/_headers sends the headers). Its
//   JavaScript side, web/js/wasi-threads.js and web/js/pool.worker.js, is
//   copied next to it.
//
// Needs Rust with both WebAssembly targets:
//   rustup target add wasm32-unknown-unknown wasm32-wasip1-threads
import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync, statSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, '../..');
const outDir = path.join(root, 'docs/src/components/PlayEngine/wasm');
const builds = [
  { target: 'wasm32-unknown-unknown', name: 'c4web.wasm' },
  { target: 'wasm32-wasip1-threads', name: 'c4web-threads.wasm' },
];

mkdirSync(outDir, { recursive: true });
for (const { target, name } of builds) {
  try {
    execFileSync(
      'cargo',
      ['build', '--release', '--target', target, '-p', 'connect-four-web'],
      { cwd: root, stdio: 'inherit' }
    );
  } catch (e) {
    console.error(
      `\nCould not build the engine for the browser (${e.message}).\n` +
        'The docs site needs Rust and its WebAssembly targets:\n' +
        '  https://rustup.rs, then:\n' +
        '  rustup target add wasm32-unknown-unknown wasm32-wasip1-threads\n'
    );
    process.exit(1);
  }
  const out = path.join(outDir, name);
  copyFileSync(path.join(root, 'target', target, 'release', 'c4web.wasm'), out);
  console.log(
    `engine for the browser: ${path.relative(root, out)} (${Math.round(statSync(out).size / 1024)} KB)`
  );
}
for (const file of ['wasi-threads.js', 'pool.worker.js']) {
  copyFileSync(path.join(root, 'web', 'js', file), path.join(outDir, file));
}
