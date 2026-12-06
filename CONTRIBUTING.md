# Contributing

## Docs in every change

The docs site (`docs/`) is the project's documentation, and every pull request
keeps it current. If a change alters behaviour, a command, a flag, a file
format, a strength number or the plan, update the matching page in the same
pull request. If nothing needs to change, say why in the pull request.

The full guide, with the checks to run and how to measure a strength change,
is on the site: `docs/docs/getting-started/contributing.md`.

## Checks to run before a pull request

```sh
cargo build --release
cargo test --release
cargo clippy --all-targets -- -D warnings

pnpm install --frozen-lockfile
pnpm gen:cli:check      # the CLI usage page matches engine/src/main.rs
pnpm format:check
pnpm build              # strict: broken links fail the build
```

CI runs the same checks: the Rust job when `engine/` or `Cargo.*` change, the
docs job when `docs/`, `engine/src/main.rs` or the pnpm files change.
