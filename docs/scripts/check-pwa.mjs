// Checks the installable app in a built site, with no browser:
// - the web app manifest has what Chrome and Safari need to install the play
//   page (name, start page, standalone display, 192 and 512 px icons, a
//   maskable icon), and every icon is a PNG of the size it claims;
// - build/sw.js parses, and its precache list holds the play page, the home
//   page, the manifest, the icons, the engine's WebAssembly module and every
//   script and style of the build, each one a file that exists.
//
//   pnpm --filter docs build && pnpm --filter docs check:pwa [build-dir]
//
// The play page check (check-play.mjs) covers the same app in a browser.
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import path from 'node:path';
import vm from 'node:vm';

const build = path.resolve(process.argv[2] || 'build');

function check(ok, what) {
  if (!ok) {
    console.error(`app check failed: ${what}`);
    process.exit(1);
  }
  console.log(`ok: ${what}`);
}

// Width and height from a PNG's header (the IHDR chunk).
function pngSize(file) {
  const b = readFileSync(file);
  const sig = '89504e470d0a1a0a';
  if (b.subarray(0, 8).toString('hex') !== sig) return null;
  return `${b.readUInt32BE(16)}x${b.readUInt32BE(20)}`;
}

const walk = (dir) =>
  readdirSync(dir, { withFileTypes: true }).flatMap((e) =>
    e.isDirectory() ? walk(path.join(dir, e.name)) : [path.join(dir, e.name)]
  );

// The manifest.
const manifestFile = path.join(build, 'manifest.webmanifest');
check(existsSync(manifestFile), 'the build has manifest.webmanifest');
const manifest = JSON.parse(readFileSync(manifestFile, 'utf8'));
check(manifest.name && manifest.short_name, 'the manifest names the app');
check(manifest.start_url === 'play', 'the app starts on the play page');
check(manifest.display === 'standalone', 'the app opens full screen');
check(/^#[0-9a-f]{6}$/i.test(manifest.theme_color), 'the app has a colour');
for (const icon of manifest.icons) {
  const file = path.join(build, icon.src);
  check(
    existsSync(file) && pngSize(file) === icon.sizes,
    `icon ${icon.src} is a ${icon.sizes} PNG`
  );
}
const sizes = (purpose) =>
  manifest.icons.filter((i) => i.purpose === purpose).map((i) => i.sizes);
check(
  sizes('any').includes('192x192') && sizes('any').includes('512x512'),
  'the manifest has 192 and 512 px icons'
);
check(
  sizes('maskable').includes('512x512'),
  'the manifest has a maskable icon'
);
check(
  pngSize(path.join(build, 'img/app/apple-touch-icon.png')) === '180x180',
  'the Apple touch icon is 180x180'
);

// Every page links the manifest and the touch icon.
const play = readFileSync(path.join(build, 'play.html'), 'utf8');
check(
  /<link[^>]*rel="?manifest"?[^>]*href="?\/manifest\.webmanifest/.test(play),
  'the play page links the manifest'
);
check(
  /<link[^>]*rel="?apple-touch-icon"?[^>]*href="?\/img\/app\/apple-touch-icon\.png/.test(
    play
  ),
  'the play page links the Apple touch icon'
);

// The service worker.
const swFile = path.join(build, 'sw.js');
check(existsSync(swFile), 'the build has sw.js');
const sw = readFileSync(swFile, 'utf8');
execFileSync(process.execPath, ['--check', swFile]);
check(true, 'sw.js parses');
const head = {};
vm.runInNewContext(
  sw
    .split('\n')
    .filter((l) => /^const C4_(VERSION|PRECACHE) = /.test(l))
    .join('\n') + '\nresult.version = C4_VERSION; result.list = C4_PRECACHE;',
  { result: head }
);
check(/^[0-9a-f]{12}$/.test(head.version), `sw.js version ${head.version}`);
const list = new Set(head.list);
for (const url of [
  'play',
  '',
  'manifest.webmanifest',
  'img/app/icon-192.png',
  'img/app/icon-512.png',
  'img/app/icon-maskable-512.png',
  'img/app/apple-touch-icon.png',
]) {
  check(list.has(url), `sw.js keeps ${url || 'the home page'} offline`);
}
const built = walk(path.join(build, 'assets'))
  .map((p) => path.relative(build, p).split(path.sep).join('/'))
  .filter((p) => /\.(js|css|wasm|woff2?)$/.test(p));
check(
  built.some((p) => /^assets\/wasm\/c4web\.[0-9a-f]{8}\.wasm$/.test(p)) &&
    built.every((p) => list.has(p)),
  `sw.js keeps the engine and all ${built.length} scripts, styles and fonts offline`
);
for (const url of list) {
  const file = url === '' ? 'index.html' : url === 'play' ? 'play.html' : url;
  if (!existsSync(path.join(build, file))) {
    check(false, `sw.js lists ${url}, which is not in the build`);
  }
}
check(true, `every one of the ${list.size} files in sw.js is in the build`);
