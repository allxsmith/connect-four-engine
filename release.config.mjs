// semantic-release: works out the next version from the commits merged to
// main since the last release, and releases it. It runs in the Release
// workflow (.github/workflows/release.yml) on every push to main.
//
// Commits follow Conventional Commits (https://www.conventionalcommits.org):
//   fix: ...          -> patch release (1.2.3 -> 1.2.4)
//   feat: ...         -> minor release (1.2.3 -> 1.3.0)
//   feat!: ... or a "BREAKING CHANGE:" footer -> major release (2.0.0)
//   docs:, ci:, chore:, test:, refactor:, style:, build: -> no release
//   perf: ...         -> patch release (a faster engine is worth shipping)
// Commits that don't follow the format are ignored.
//
// For a release, semantic-release pushes the tag vX.Y.Z on the merged commit
// and makes a draft GitHub Release with the notes below. It never pushes a
// commit, so main can be a protected branch. The workflow then checks out the
// tag, writes the version into Cargo.toml, Cargo.lock and the extension for
// the build (scripts/version.mjs set), builds every file, adds them and
// SHA256SUMS to the draft, and publishes it. The version files on main stay
// as they are.
//
// The notes body is a lodash template: <%= %> inserts a value. Don't write a
// dollar sign before a brace in it (lodash reads that as a template too).

const files = [
  ['x86_64-unknown-linux-musl.tar.gz', '`c4` for Linux on x86-64 (static)'],
  ['aarch64-unknown-linux-musl.tar.gz', '`c4` for Linux on ARM64 (static)'],
  ['aarch64-apple-darwin.tar.gz', '`c4` for macOS on Apple silicon'],
  ['x86_64-apple-darwin.tar.gz', '`c4` for macOS on Intel'],
  ['x86_64-pc-windows-msvc.zip', '`c4.exe` for Windows on x86-64'],
];

const body = [
  '<%= nextRelease.notes %>',
  '',
  '## Downloads',
  '',
  '| File | What it is |',
  '| --- | --- |',
  ...files.map(
    ([suffix, what]) =>
      `| \`c4-v<%= nextRelease.version %>-${suffix}\` | ${what} |`
  ),
  '| `connect-four-bga-extension-v<%= nextRelease.version %>.zip` | The Chrome extension for Board Game Arena (unzip, then Load unpacked) |',
  '| `c4web-v<%= nextRelease.version %>.wasm` | The engine as a WebAssembly module |',
  '| `SHA256SUMS` | SHA-256 checksums of the files above |',
  '',
  'Check a download before you use it, in the folder you downloaded to:',
  '',
  '```sh',
  'sha256sum --check --ignore-missing SHA256SUMS      # Linux',
  'shasum -a 256 --check --ignore-missing SHA256SUMS  # macOS',
  '```',
  '',
  "On Windows, `Get-FileHash FILE` in PowerShell prints the hash to compare with the file's line in `SHA256SUMS`.",
  'Every file also has signed build provenance: `gh attestation verify FILE --repo allxsmith/connect-four-engine`.',
  'More in the docs: https://connect4.allxsmith.com/docs/getting-started/download',
].join('\n');

export default {
  branches: ['main'],
  tagFormat: 'v<%= version %>',
  plugins: [
    [
      '@semantic-release/commit-analyzer',
      {
        preset: 'conventionalcommits',
        releaseRules: [{ type: 'perf', release: 'patch' }],
      },
    ],
    [
      '@semantic-release/release-notes-generator',
      { preset: 'conventionalcommits' },
    ],
    [
      '@semantic-release/github',
      {
        draftRelease: true,
        releaseBodyTemplate: body,
        // Leave issues and pull requests alone: no comments, no labels, and no
        // issue opened when a release fails (the failed run shows it).
        successComment: false,
        failComment: false,
        releasedLabels: false,
      },
    ],
  ],
};
