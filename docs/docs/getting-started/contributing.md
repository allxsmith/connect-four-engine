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
cargo build --release --target wasm32-wasip1-threads -p connect-four-web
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

## Releases

Releases happen by themselves. On every merge to `main` the
[Release workflow](https://github.com/allxsmith/connect-four-engine/actions/workflows/release.yml)
runs [semantic-release](https://semantic-release.gitbook.io), which reads the
commit messages merged since the last release and decides whether they make a
new one. Nobody tags or uploads anything by hand.

### Write commit messages that say what changed

Commit messages follow [Conventional Commits](https://www.conventionalcommits.org):
a type, a colon, then what changed.

| Commit message starts with                         | Release                    | Example                                         |
| -------------------------------------------------- | -------------------------- | ----------------------------------------------- |
| `fix:`                                             | Patch: 1.2.3 to 1.2.4      | `fix: read the clock on BGA's turn-based games` |
| `perf:`                                            | Patch                      | `perf: share the hash between search threads`   |
| `feat:`                                            | Minor: 1.2.3 to 1.3.0      | `feat: neural evaluation for 10x10`             |
| `feat!:`, or a `BREAKING CHANGE:` line in the body | Major: 1.2.3 to 2.0.0      | `feat!: new opening book format`                |
| `docs:`, `ci:`, `chore:`, `test:`, `refactor:`     | None                       | `docs: explain the swap rule`                   |
| anything else                                      | None (it's simply ignored) | `Update README`                                 |

A scope in brackets is fine too: `feat(extension): ...`. How a pull request
is merged decides which messages count:

- **Merge commit** (GitHub's default, and how this repository has merged so
  far): every commit in the pull request is read, so each one needs the
  format. One `feat:` among them is enough for a minor release.
- **Squash and merge**: only the squashed commit's message counts, which
  GitHub takes from the pull request's title. Give the title the format.

Several merges can go into one release: nothing is lost if a pull request
releases nothing, its changes ship with the next one that does.

### What a release does

When the commits call for a release, the workflow:

1. works out the version (the first release is `1.0.0`);
2. tags the merged commit `vX.Y.Z` and opens a draft GitHub Release;
3. checks out the tag, writes its version into `Cargo.toml`, `Cargo.lock` and
   the extension's `manifest.json` and `package.json` for the build (with
   `scripts/version.mjs`), builds `c4` for five platforms, the extension and
   the WebAssembly module, writes `SHA256SUMS` and signs build provenance;
4. publishes the GitHub Release with notes made from the commit messages,
   grouped into features and fixes. [Download a release](./download.md) lists
   the files.

The rules are in `release.config.mjs`. The release never commits to `main`:
the version files there keep a placeholder (`0.1.0`), so a build from source
calls itself that, and only release builds carry a release's version.

### Protecting main

Branch protection on `main` (pull requests only, required checks, no force
pushes) is fine: a release only pushes a tag and makes a GitHub Release. Two
things would stop it:

- a tag ruleset that limits who can create `v*` tags, unless GitHub Actions
  may bypass it;
- **Workflow permissions** set to read-only in the repository's Actions
  settings. The Release workflow asks for `contents: write` itself, so the
  default setting is fine.

If a build fails after the tag is made, the release stays a draft on the
Releases page. Fix the cause if it's in the repository, or use **Re-run failed
jobs** on that workflow run (not **Re-run all jobs**, which would try to
release the same version again).

### Try it without releasing

Click **Run workflow** on the Release workflow's page to build everything
from any branch without releasing. A pull request that changes the release
setup does the same. Both keep the files and `SHA256SUMS` as a workflow
artifact named `release-files`.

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
