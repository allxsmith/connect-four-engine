// Builds the extension into extension/dist/, the folder to load in Chrome
// (chrome://extensions > Developer mode > Load unpacked).
//
//   node scripts/build.mjs           build the engine (needs Rust and the
//                                    wasm32-unknown-unknown and
//                                    wasm32-wasip1-threads targets), then copy
//   node scripts/build.mjs --no-wasm copy the engine/*.wasm already built
//
// Two engine builds go in: engine/c4web.wasm on one thread (the service
// worker's fallback) and engine/c4web-threads.wasm on every core (the
// offscreen document's worker, src/offscreen.js), with its JavaScript side
// from web/js/ copied into src/.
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
const threadsWasm = join(ext, 'engine', 'c4web-threads.wasm');

const builds = [
  { target: 'wasm32-unknown-unknown', wasm },
  { target: 'wasm32-wasip1-threads', wasm: threadsWasm },
];
if (!process.argv.includes('--no-wasm')) {
  for (const b of builds) {
    console.log(`Building the engine for WebAssembly (${b.target})...`);
    execFileSync(
      'cargo',
      ['build', '--release', '--target', b.target, '-p', 'connect-four-web'],
      { cwd: root, stdio: 'inherit' }
    );
    mkdirSync(dirname(b.wasm), { recursive: true });
    copyFileSync(
      join(root, 'target', b.target, 'release', 'c4web.wasm'),
      b.wasm
    );
  }
}
for (const b of builds) {
  if (!existsSync(b.wasm)) {
    console.error(`No ${b.wasm}: run without --no-wasm first.`);
    process.exit(1);
  }
}

rmSync(dist, { recursive: true, force: true });
mkdirSync(dist);
cpSync(join(ext, 'manifest.json'), join(dist, 'manifest.json'));
cpSync(join(ext, 'icons'), join(dist, 'icons'), { recursive: true });
cpSync(join(ext, 'src'), join(dist, 'src'), { recursive: true });
mkdirSync(join(dist, 'engine'));
copyFileSync(wasm, join(dist, 'engine', 'c4web.wasm'));
copyFileSync(threadsWasm, join(dist, 'engine', 'c4web-threads.wasm'));
// The threads' JavaScript side, shared with the play page (web/js/).
for (const file of ['wasi-threads.js', 'pool.worker.js']) {
  copyFileSync(join(root, 'web', 'js', file), join(dist, 'src', file));
}
const files = readdirSync(dist, { recursive: true }).filter((f) =>
  f.includes('.')
);
console.log(
  `Built ${dist} (${files.length} files). Load it with chrome://extensions > Load unpacked.`
);
