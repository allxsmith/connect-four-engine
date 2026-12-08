---
title: Contributing
description: How changes are made, and the rule that every change keeps these docs current.
---

## Docs change with the code

The documentation is kept current in every pull request. A change to the
engine's behaviour, the CLI or the opening book updates the matching page here
in the same pull request. The pull request template has a checklist item for
it: tick "Docs updated", or say why no docs change is needed.

| If you change                                | Update                                                                                                                      |
| -------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| A CLI command or flag (`engine/src/main.rs`) | Run `pnpm gen:cli` to regenerate the [CLI reference](../cli/usage.md), and update [the commands guide](../cli/commands.md). |
| The search, evaluation or time manager       | The matching page under [How it works](../how-it-works/overview.md).                                                        |
| The evaluation weights                       | [Self-play tuning](../how-it-works/tuning.md), with the match results.                                                      |
| The opening book                             | [Opening book](../opening-book/overview.mdx) numbers, from `c4 book info`.                                                  |
| A new stage or plan                          | The [roadmap](../roadmap/index.md).                                                                                         |

CI fails when the CLI reference is out of date with the engine's help text.

## Previews

A pull request from a branch in this repository that changes the docs gets a
comment with a preview of the site built from it, at
`https://<branch>.connect-four-engine.pages.dev`, updated on every push. Fork
pull requests are built and checked but get no preview. Merging to `main`
publishes the site at [connect4.allxsmith.com](https://connect4.allxsmith.com).
See [Hosting and previews](./hosting.md).

## Checks

Run what CI runs before you push:

```sh
cargo build --release
cargo test --release
cargo clippy --release --all-targets -- -D warnings
cargo build --release --target wasm32-unknown-unknown -p connect-four-web
pnpm install
pnpm gen:cli:check
pnpm format:check
pnpm build
pnpm --filter docs check:pwa   # the installable app: manifest, icons, service worker
```

When `extension/` changes, also run its builds and tests (see the
[BGA extension](./bga-extension.md#how-its-built-and-tested)):

```sh
pnpm --filter extension build
pnpm --filter extension test
pnpm --filter extension test:e2e
```

## Cutting a release

Releases are built and published by the
[Release workflow](https://github.com/allxsmith/connect-four-engine/actions/workflows/release.yml)
(`.github/workflows/release.yml`) when a version tag is pushed. Nobody
uploads files by hand.

1. In a pull request, set the new version. It lives in `Cargo.toml`, the
   extension's `manifest.json` and `package.json`, and `Cargo.lock`, and one
   command changes them all:

   ```sh
   node scripts/version.mjs set 0.2.0
   ```

   Versions are plain `X.Y.Z` numbers (Chrome takes nothing else in an
   extension's version).

2. Merge it, then tag that commit on `main` and push the tag:

   ```sh
   git switch main && git pull
   git tag v0.2.0
   git push origin v0.2.0
   ```

3. The workflow checks that the tag matches the version in the files (and
   stops if it doesn't), builds `c4` for five platforms, the extension and
   the WebAssembly module, writes `SHA256SUMS`, signs build provenance for
   every file, and publishes the release with generated notes.
   [Download a release](./download.md) lists the files.

To try the whole build without releasing anything, click **Run workflow** on
the Release workflow's page. A pull request that changes the workflow runs it
the same way. Both keep the files and `SHA256SUMS` as a workflow artifact
named `release-files`, and publish nothing.

## Measuring strength

A change meant to make the engine stronger needs a match to show it, not just
a feeling. Paired games with the seats exchanged remove the first-move
advantage. Check quickly with a fixed node count and a sequential test, then
confirm at a fixed time a move:

```sh
./target/release/c4 match --size 9x9 --rule swap --nodes 20000 --sprt 0,10 \
    --a "tuned,<change>" --b tuned
./target/release/c4 match --size 9x9 --rule swap --pairs 200 --time 0.1 \
    --a "tuned,<change>" --b tuned
```

Put the score, the wins, losses and draws, and the settings in the pull
request. [Measuring a change](../how-it-works/testing.md#measuring-a-change)
explains both.

A change that only makes the engine faster should search exactly the same
tree: `c4 bench --size 9x9 --depth 14` must print the same node counts and
best moves before and after, with more nodes a second.
