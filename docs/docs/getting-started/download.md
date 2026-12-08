---
title: Download a release
description: Ready-built downloads of the c4 engine for Linux, macOS and Windows, the Chrome extension and the WebAssembly module, and how to check them with SHA-256 checksums.
---

Each release on the repository's
[Releases page](https://github.com/allxsmith/connect-four-engine/releases)
has the engine ready to run, so you don't need Rust to use it. A new release
comes out by itself when a fix or a feature is merged
([how](./contributing.md#releases)), with notes on what changed. The
[latest release](https://github.com/allxsmith/connect-four-engine/releases/latest)
is always at the top.

## What's in a release

`X.Y.Z` is the release's version, the same in every file name.

| File                                          | What it is                                                                                                                            |
| --------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------- |
| `c4-vX.Y.Z-x86_64-unknown-linux-musl.tar.gz`  | `c4` for Linux on x86-64. Static, so it runs on any distribution.                                                                     |
| `c4-vX.Y.Z-aarch64-unknown-linux-musl.tar.gz` | `c4` for Linux on ARM64 (Raspberry Pi 4 and 5 with a 64-bit OS, ARM servers).                                                         |
| `c4-vX.Y.Z-aarch64-apple-darwin.tar.gz`       | `c4` for macOS on Apple silicon (M1 and later).                                                                                       |
| `c4-vX.Y.Z-x86_64-apple-darwin.tar.gz`        | `c4` for macOS on Intel.                                                                                                              |
| `c4-vX.Y.Z-x86_64-pc-windows-msvc.zip`        | `c4.exe` for Windows on x86-64.                                                                                                       |
| `connect-four-bga-extension-vX.Y.Z.zip`       | The [Chrome extension for Board Game Arena](./bga-extension.md), to load unpacked.                                                    |
| `c4web-vX.Y.Z.wasm`                           | The engine as a WebAssembly module, the one the [play page](./play-in-browser.md) runs.                                               |
| `c4web-threads-vX.Y.Z.wasm`                   | The same engine for several threads (shared memory, `wasm32-wasip1-threads`), the one the play page runs where it can use every core. |
| `SHA256SUMS`                                  | The SHA-256 checksum of every file above.                                                                                             |

Each `c4` archive holds the binary, the licence and the README. The opening
book and the neural networks are built into the binary, so it needs no other
files. The x86-64 builds need a processor from about 2009 or later (one with
the POPCNT instruction), which is every x86-64 computer still in use.

GitHub also adds the source code of each release as a zip and a tarball.

## Check a download

`SHA256SUMS` has one line per file: its SHA-256 hash and its name. A file you
downloaded is the one the release built if its hash matches its line. Put
`SHA256SUMS` in the same folder as your downloads, then:

```sh
# Linux
sha256sum --check --ignore-missing SHA256SUMS

# macOS
shasum -a 256 --check --ignore-missing SHA256SUMS
```

Each file you have prints `OK`. Anything else (`FAILED`, or no line at all)
means the file isn't the one in the release: download it again.

On Windows, in PowerShell:

```powershell
Get-FileHash .\c4-vX.Y.Z-x86_64-pc-windows-msvc.zip
Select-String x86_64-pc-windows-msvc SHA256SUMS
```

The two hashes have to be the same (`Get-FileHash` prints it in capitals,
`SHA256SUMS` in small letters).

### Build provenance

Every file in a release also has a signed record, made by GitHub when the
release workflow built it, saying which workflow run, commit and tag it came
from. With the [GitHub CLI](https://cli.github.com) you can check it:

```sh
gh attestation verify c4-vX.Y.Z-aarch64-apple-darwin.tar.gz \
    --repo allxsmith/connect-four-engine
```

The checksum shows the file is the one in the release; the provenance shows
the release's files were built by this repository's workflow from its source,
not uploaded from somewhere else.

## Run c4

Unpack the archive and run the binary from its folder:

```sh
tar -xzf c4-vX.Y.Z-aarch64-apple-darwin.tar.gz
cd c4-vX.Y.Z-aarch64-apple-darwin
./c4 --version
./c4 play --size 9x9 --rule swap --you first --time 1
```

On Windows, unzip it and run `.\c4.exe` the same way in PowerShell. Put the
binary somewhere on your `PATH` to run it as plain `c4`. The
[first game](./first-game.mdx) and the [CLI reference](../cli/overview.md)
take it from there.

The binaries aren't signed with an Apple or Microsoft certificate, so the
first run may be stopped:

- **macOS** says it can't check the app for malicious software. After
  checking the download's checksum, clear the download flag once:
  `xattr -d com.apple.quarantine ./c4`.
- **Windows** SmartScreen may say it protected your PC. Click **More info**,
  then **Run anyway**.

## The Chrome extension

Unzip `connect-four-bga-extension-vX.Y.Z.zip` into a folder of its own, then
follow [Install](./bga-extension.md#install) on the extension's page: Load
unpacked, and pick that folder (the one with `manifest.json` in it).

## The WebAssembly module

`c4web-vX.Y.Z.wasm` has no JavaScript glue and no dependencies. It takes a
text command and answers in JSON through three exports (`c4_input`, `c4_run`
and `c4_output`), and imports one function, `env.c4_now_ms`, a millisecond
clock. The commands (`state`, `think`, `clock`, `new` and `version`) are
described at the top of
[`web/src/lib.rs`](https://github.com/allxsmith/connect-four-engine/blob/main/web/src/lib.rs),
and the play page's
[worker](https://github.com/allxsmith/connect-four-engine/blob/main/docs/src/components/PlayEngine/engine.worker.js)
is a complete example of loading and calling it. It needs a browser with
WebAssembly SIMD: Chrome 91, Firefox 89, Safari 16.4 or later.

`c4web-threads-vX.Y.Z.wasm` speaks the same commands, plus `threads N`, and
searches on several threads. It is a WASI module: it imports a shared memory
(`env.memory`), a few WASI functions and WASI's `thread-spawn`, which
[`web/js/wasi-threads.js`](https://github.com/allxsmith/connect-four-engine/blob/main/web/js/wasi-threads.js)
provides in a browser or in Node, with a pool of workers for the threads. It
needs a cross-origin isolated page; see
[Every core](./play-in-browser.md#every-core).

## Builds between releases

Each run of the
[Extension workflow](https://github.com/allxsmith/connect-four-engine/actions/workflows/extension.yml)
on `main` keeps the extension it built as an artifact for 30 days, for trying
a change before it is released. These have no checksums or provenance; use a
release unless you need something newer. To build anything yourself, see
[Install and build](./install.md).
