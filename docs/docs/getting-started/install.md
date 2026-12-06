---
title: Install and build
description: Build the engine from source, run its tests, and run this docs site locally.
---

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
├── docs/                this site (Docusaurus)
│   ├── docs/            the pages, in Markdown and MDX
│   ├── src/             the theme, homepage and board components
│   └── scripts/         gen-cli-docs.mjs writes the CLI reference
├── Cargo.toml           the Cargo workspace (members: engine)
├── package.json         pnpm scripts for the site
└── pnpm-workspace.yaml  the pnpm workspace (packages: docs)
```

Every Cargo command works from the repository root, and the binary lands in
the root `target/` folder.

## Run the docs site

The site needs Node.js 22 (the version is in `.nvmrc`) and pnpm, which
Corepack provides.

```sh
corepack enable
pnpm install
pnpm docs        # a live preview at http://localhost:3000
pnpm build       # the production build, in docs/build
```

The build fails on any broken link or anchor, so a moved page cannot leave a
dead link behind.
