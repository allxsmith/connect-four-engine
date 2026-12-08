---
title: Install and build
description: Build the engine from source, run its tests, and run this docs site locally.
---

To run the engine without building it, [download a release](./download.md):
ready-built `c4` binaries for Linux, macOS and Windows, with SHA-256
checksums. This page is for building it from source.

The engine is a single Rust crate with no dependencies. You need a stable Rust
toolchain ([rustup](https://rustup.rs) installs one) and Git.

```sh
git clone https://github.com/allxsmith/connect-four-engine
cd connect-four-engine
cargo build --release
```

The binary is `target/release/c4`. Release builds use full link-time
optimisation, so the first build takes a little while; speed is most of an
engine's strength, so always use `--release`.

## Run the tests

```sh
cargo test --release
cargo clippy --release --all-targets -- -D warnings
```

The [testing page](../how-it-works/testing.md) lists what the tests cover.

## The repository

The repository is a monorepo: the engine and this site live side by side.

```text
connect-four-engine/
├── engine/              the Rust crate: src/, tests/, book/ (the opening book)
├── web/                 the engine as a WebAssembly module, for the play page
├── extension/           the Chrome extension for Board Game Arena
├── scripts/             version.mjs: the version in every file
├── release.config.mjs   semantic-release: when a merge makes a release
├── docs/                this site (Docusaurus)
│   ├── docs/            the pages, in Markdown and MDX
│   ├── src/             the theme, homepage, board components and play page
│   └── scripts/         gen-cli-docs.mjs writes the CLI reference,
│                        build-wasm.mjs builds the engine for the browser
├── Cargo.toml           the Cargo workspace (members: engine, web)
├── package.json         pnpm scripts for the site
└── pnpm-workspace.yaml  the pnpm workspace (packages: docs, extension)
```

Every Cargo command works from the repository root, and the binary lands in
the root `target/` folder.

## Run the docs site

The site needs Node.js 22 (the version is in `.nvmrc`) and pnpm, which
Corepack provides. Its [play page](./play-in-browser.md) runs the engine
compiled to WebAssembly, so the site also needs Rust's two WebAssembly targets;
`pnpm docs` and `pnpm build` build the engine for the browser first.

```sh
rustup target add wasm32-unknown-unknown wasm32-wasip1-threads
corepack enable
pnpm install
pnpm docs        # a live preview at http://localhost:3000
pnpm build       # the production build, in docs/build
```

The build fails on any broken link or anchor, so a moved page cannot leave a
dead link behind.
