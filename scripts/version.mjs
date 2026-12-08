#!/usr/bin/env node
// The project's version lives in three files that have to agree: the Cargo
// workspace (Cargo.toml, so `c4 --version` and the WebAssembly module's
// `version` command), the Chrome extension's manifest.json and its
// package.json. On main they hold a placeholder; a release build writes the
// release's version into them.
//
//   node scripts/version.mjs                print the version (fails if the files disagree)
//   node scripts/version.mjs check v0.2.0   also fail unless the tag is v<version>
//   node scripts/version.mjs set 0.2.0      write a new version into all three
//                                           files and Cargo.lock (the Release
//                                           workflow runs this before it builds
//                                           a release, with the tag's version)
//
// Versions are plain X.Y.Z: Chrome takes only dot-separated numbers in an
// extension's version, so there are no pre-release suffixes.
import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const SEMVER = /^(0|[1-9]\d{0,8})\.(0|[1-9]\d{0,8})\.(0|[1-9]\d{0,8})$/;

const files = {
  cargo: join(root, 'Cargo.toml'),
  manifest: join(root, 'extension', 'manifest.json'),
  extPackage: join(root, 'extension', 'package.json'),
};

// The `version = "..."` line under [workspace.package].
const CARGO_VERSION = /(\[workspace\.package\][^[]*?\nversion = ")([^"]*)(")/;

function read() {
  const cargo = CARGO_VERSION.exec(readFileSync(files.cargo, 'utf8'));
  if (!cargo) fail('no version under [workspace.package] in Cargo.toml');
  return {
    'Cargo.toml': cargo[2],
    'extension/manifest.json': JSON.parse(readFileSync(files.manifest, 'utf8'))
      .version,
    'extension/package.json': JSON.parse(readFileSync(files.extPackage, 'utf8'))
      .version,
  };
}

function fail(message) {
  console.error(`version: ${message}`);
  process.exit(1);
}

function agreed() {
  const found = read();
  const values = new Set(Object.values(found));
  if (values.size !== 1) {
    fail(
      'the version files disagree:\n' +
        Object.entries(found)
          .map(([file, v]) => `  ${file}: ${v}`)
          .join('\n') +
        '\nRun: node scripts/version.mjs set X.Y.Z'
    );
  }
  const [version] = values;
  if (!SEMVER.test(version)) fail(`'${version}' is not a plain X.Y.Z version`);
  return version;
}

// Changes one JSON string value in place, so the file keeps its formatting.
function setJsonVersion(path, version) {
  const text = readFileSync(path, 'utf8');
  const next = text.replace(/("version"\s*:\s*")[^"]*(")/, `$1${version}$2`);
  if (next === text && JSON.parse(text).version !== version) {
    fail(`could not find "version" in ${path}`);
  }
  writeFileSync(path, next);
}

const [command, arg] = process.argv.slice(2);

if (!command) {
  console.log(agreed());
} else if (command === 'check') {
  const version = agreed();
  if (arg !== undefined && arg !== `v${version}`) {
    fail(
      `the tag '${arg}' does not match the version in the files (${version}): ` +
        `tag v${version}, or run node scripts/version.mjs set ${String(arg).replace(/^v/, '')} first`
    );
  }
  console.log(version);
} else if (command === 'set') {
  if (!arg || !SEMVER.test(arg))
    fail('usage: node scripts/version.mjs set X.Y.Z');
  const cargo = readFileSync(files.cargo, 'utf8');
  writeFileSync(files.cargo, cargo.replace(CARGO_VERSION, `$1${arg}$3`));
  setJsonVersion(files.manifest, arg);
  setJsonVersion(files.extPackage, arg);
  // The workspace members' versions are in Cargo.lock too.
  execFileSync('cargo', ['update', '--workspace', '--offline'], {
    cwd: root,
    stdio: 'inherit',
  });
  console.log(`version ${agreed()} in Cargo.toml, Cargo.lock and extension/`);
} else {
  fail(`unknown command '${command}' (no command, check TAG, or set X.Y.Z)`);
}
