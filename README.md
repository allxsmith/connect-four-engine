# Connect Four Engine

A Connect Four engine built to play every variant Board Game Arena (BGA)
offers: all five board sizes (6x7, 8x9, 9x8, 9x9, 10x10) and the none, pie and
swap opening rules. It is written in Rust with no dependencies: bitboards up
to 10x10, alpha-beta search, an evaluation tuned by self-play, an opening book,
a time manager for BGA clocks, and pondering (it keeps thinking on the
opponent's time).

**Play it in your browser** at
[connect4.allxsmith.com/play](https://connect4.allxsmith.com/play): the same
engine compiled to WebAssembly, every BGA size and opening rule. It installs
as an app on a phone's home screen and plays offline
([how](https://connect4.allxsmith.com/docs/getting-started/install-app)).

**On Board Game Arena**, a Chrome extension (`extension/`) shows the engine's
move in friendly games: at unrated tables, or at rated and Arena tables against
opponents you list in its options, with auto-play as an opt-in at unrated
tables only: see
[the extension's page](https://connect4.allxsmith.com/docs/getting-started/bga-extension).
BGA forbids automated play, so it is for friendly games only.

**The documentation lives in the docs site** at
[connect4.allxsmith.com](https://connect4.allxsmith.com) (source in `docs/`). Run it locally with
`pnpm install && pnpm docs`, or read the Markdown under `docs/docs/`.

## Download

Ready-built `c4` binaries for Linux, macOS and Windows, the Chrome extension
and the WebAssembly module are on the
[Releases page](https://github.com/allxsmith/connect-four-engine/releases),
each with SHA-256 checksums in `SHA256SUMS` and signed build provenance. How
to check them:
[Download a release](https://connect4.allxsmith.com/docs/getting-started/download).

## Quick start

Or build it from source:

```sh
cargo build --release

# Play it on the Arena setup (9x9, swap rule), 1 second a move
./target/release/c4 play --size 9x9 --rule swap --you first --time 1
```

Everything else (every command, the variants, how the engine thinks, the
opening book, tuning and the roadmap) is in the docs:

- Getting started: `docs/docs/getting-started/`
- CLI reference: `docs/docs/cli/` (the usage page is generated from `c4 --help`)
- How it works: `docs/docs/how-it-works/`
- Roadmap: `docs/docs/roadmap/`

## Repository layout

| Path                                  | What it holds                                                         |
| ------------------------------------- | --------------------------------------------------------------------- |
| `engine/`                             | The Rust engine: library `c4engine`, binary `c4`, tests, opening book |
| `web/`                                | The engine as a WebAssembly module, for the site's play page          |
| `docs/`                               | The Docusaurus site                                                   |
| `extension/`                          | Chrome extension: the engine on Board Game Arena, for friendly games  |
| `release.config.mjs`                  | semantic-release: when a merge makes a release, and its notes         |
| `scripts/version.mjs`                 | The version in every file, and the release tag check                  |
| `Cargo.toml`                          | Cargo workspace (members: `engine`, `web`), shared release profile    |
| `package.json`, `pnpm-workspace.yaml` | pnpm workspace for the docs site and the extension                    |

## Common commands

```sh
cargo build --release              # build the engine (binary: target/release/c4)
cargo test --release               # run the engine's tests
cargo clippy --all-targets -- -D warnings

rustup target add wasm32-unknown-unknown   # once: the site builds the engine for the browser
pnpm install                       # once, for the docs site (Node 22, pnpm 10)
pnpm docs                          # docs site with live reload
pnpm build                         # production build of the docs site
pnpm gen:cli                       # regenerate the CLI usage page from engine/src/main.rs
pnpm format                        # prettier for the docs
pnpm --filter extension build      # the BGA extension, into extension/dist/
pnpm --filter extension test       # its unit tests
node scripts/version.mjs           # the version in Cargo.toml and the extension
```

## Contributing

Every change keeps the docs current, and commit messages follow
[Conventional Commits](https://www.conventionalcommits.org) (`feat:`, `fix:`,
`docs:` ...), which decide when a release goes out: see `CONTRIBUTING.md`.

## License

Code: MIT, see `LICENSE`. Docs content: CC BY-NC-SA 4.0. Not affiliated with
Board Game Arena.
