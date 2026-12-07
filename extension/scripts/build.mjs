// Builds the extension into extension/dist/, the folder to load in Chrome
// (chrome://extensions > Developer mode > Load unpacked).
//
//   node scripts/build.mjs           build the engine (needs Rust and the
//                                    wasm32-unknown-unknown target), then copy
//   node scripts/build.mjs --no-wasm copy an engine/c4web.wasm already built
import { execFileSync } from 'node:child_process';
import {
  cpSync,
  existsSync,
  mkdirSync,
  rmSync,
  copyFileSync,
  readdirSync,
} from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const ext = join(dirname(fileURLToPath(import.meta.url)), '..');
const root = join(ext, '..');
const dist = join(ext, 'dist');
const wasm = join(ext, 'engine', 'c4web.wasm');

if (!process.argv.includes('--no-wasm')) {
  console.log('Building the engine for WebAssembly...');
  execFileSync(
    'cargo',
    [
      'build',
      '--release',
      '--target',
      'wasm32-unknown-unknown',
      '-p',
      'connect-four-web',
    ],
    { cwd: root, stdio: 'inherit' }
  );
  mkdirSync(dirname(wasm), { recursive: true });
  copyFileSync(
    join(root, 'target', 'wasm32-unknown-unknown', 'release', 'c4web.wasm'),
    wasm
  );
}
if (!existsSync(wasm)) {
  console.error('No engine/c4web.wasm: run without --no-wasm first.');
  process.exit(1);
}

rmSync(dist, { recursive: true, force: true });
mkdirSync(dist);
cpSync(join(ext, 'manifest.json'), join(dist, 'manifest.json'));
cpSync(join(ext, 'icons'), join(dist, 'icons'), { recursive: true });
cpSync(join(ext, 'src'), join(dist, 'src'), { recursive: true });
mkdirSync(join(dist, 'engine'));
copyFileSync(wasm, join(dist, 'engine', 'c4web.wasm'));
const files = readdirSync(dist, { recursive: true }).filter((f) =>
  f.includes('.')
);
console.log(
  `Built ${dist} (${files.length} files). Load it with chrome://extensions > Load unpacked.`
);
