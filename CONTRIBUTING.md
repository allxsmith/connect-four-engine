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
cargo build --release --target wasm32-unknown-unknown -p connect-four-web
cargo build --release --target wasm32-wasip1-threads -p connect-four-web

pnpm install --frozen-lockfile
pnpm gen:cli:check      # the CLI usage page matches engine/src/main.rs
pnpm format:check
pnpm build              # strict: broken links fail the build
pnpm --filter docs check:pwa   # app manifest, icons and the service worker's offline list

# When extension/ changes
pnpm --filter extension build     # engine to WebAssembly, then extension/dist/
pnpm --filter extension test      # unit tests
pnpm --filter extension test:e2e  # browser tests (pnpm --filter extension exec playwright install chromium)
```

## Commit messages and releases

Commit messages follow [Conventional Commits](https://www.conventionalcommits.org):
`fix: ...` makes a patch release, `feat: ...` a minor release, `feat!: ...` (or
a `BREAKING CHANGE:` line) a major one, and `docs:`, `ci:`, `chore:`, `test:`
or `refactor:` no release. With a merge commit every commit in the pull
request counts; with squash and merge, the pull request's title does.

Releases are automatic: on every merge to `main`, semantic-release
(`release.config.mjs`, run by `.github/workflows/release.yml`) decides from
those messages whether to release, tags the merged commit, and publishes
`c4` for Linux, macOS and Windows, the Chrome extension and the WebAssembly
module with `SHA256SUMS` and build provenance. It never commits to `main`, so
`main` can be a protected branch. Details: "Releases" in
`docs/docs/getting-started/contributing.md`.

## CI

CI runs the same checks: the Rust job when `engine/`, `web/` or `Cargo.*`
change, the docs job when `docs/`, the engine, `web/` or the pnpm files
change (the site builds the engine for its play page), and the extension job
when `extension/`, the engine, `web/` or the pnpm files change.
