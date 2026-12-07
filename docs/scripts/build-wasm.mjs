// Builds the engine for the browser and puts the module where the play page
// loads it from: docs/src/components/PlayEngine/wasm/c4web.wasm (not
// committed). The site's build and start scripts run this first, so the page
// always plays the engine in this checkout, opening book included.
//
// Needs Rust with the WebAssembly target:
//   rustup target add wasm32-unknown-unknown
import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync, statSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, '../..');
const target = 'wasm32-unknown-unknown';
const built = path.join(root, 'target', target, 'release', 'c4web.wasm');
const outDir = path.join(root, 'docs/src/components/PlayEngine/wasm');

try {
  execFileSync(
    'cargo',
    ['build', '--release', '--target', target, '-p', 'connect-four-web'],
    { cwd: root, stdio: 'inherit' }
  );
} catch (e) {
  console.error(
    `\nCould not build the engine for the browser (${e.message}).\n` +
      'The docs site needs Rust and its WebAssembly target:\n' +
      '  https://rustup.rs, then: rustup target add wasm32-unknown-unknown\n'
  );
  process.exit(1);
}

mkdirSync(outDir, { recursive: true });
const out = path.join(outDir, 'c4web.wasm');
copyFileSync(built, out);
console.log(
  `engine for the browser: ${path.relative(root, out)} (${Math.round(statSync(out).size / 1024)} KB)`
);
