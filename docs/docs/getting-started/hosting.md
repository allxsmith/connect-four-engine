---
title: Hosting and previews
description: How the docs site is published to connect4.allxsmith.com with Cloudflare Pages, how pull request previews work, and the one-time setup.
---

The docs site is served by [Cloudflare Pages](https://developers.cloudflare.com/pages/)
at **https://connect4.allxsmith.com**. GitHub Actions builds it and uploads the
files; Cloudflare never builds or reads the repository itself. This is the
same setup as [bestax](https://github.com/allxsmith/bestax).

## What happens when

| Event                                                     | Result                                                                                                      |
| --------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- |
| A pull request from this repository that touches the docs | A preview at `https://<branch>.connect-four-engine.pages.dev`, linked in one comment that updates each push |
| A pull request from a fork, or from Dependabot            | The site is built and checked, and the preview is skipped (those runs get no secrets)                       |
| A push to `main` that touches the docs                    | The live site at `connect4.allxsmith.com` is updated                                                        |

All of it lives in [`.github/workflows/docs.yml`](https://github.com/allxsmith/connect-four-engine/blob/main/.github/workflows/docs.yml).
The `build` job runs the repository's code and holds no secrets. The `preview`
and `deploy` jobs hold the Cloudflare token and run no repository code: they
never check out the repository, they only download the built site and hand it
to `wrangler pages deploy`.

The build sets `DOCS_SITE_URL` to the address it will be served at, so
canonical links, the sitemap, `robots.txt` and `llms.txt` point at the preview
on a pull request and at `connect4.allxsmith.com` on `main`. Cloudflare marks
preview addresses `noindex`, so search engines only list the live site.

The branch part of a preview address is the branch name in lower case, with
anything other than letters, digits and hyphens turned into a hyphen, cut to
28 characters. A branch that would come out as `main` gets `pr-<number>`
instead, so a preview can never replace the live site.

If a pull request has no preview comment, check that it comes from a branch
in this repository (not a fork), that it changes a file under `docs/`, and that
the `Preview deployment` job ran.

## Caching and the installed app

`docs/static/_headers` tells Cloudflare how long browsers may keep each file.
Everything under `/assets/` has a content hash in its name and is kept for a
year; everything else, the HTML pages and `sw.js` included, is checked on
every visit.

The site is also an [installable app](./install-app.mdx) with a service
worker, `sw.js`, written by the build with a version made from the files it
keeps offline. Every deploy that changes the play page, the engine or the
site's scripts makes a new `sw.js`, so installed apps pick up the new site the
next time they open online. Previews on `pages.dev` are separate sites, with
their own service worker and cache, so trying a preview never touches the
live app.

These steps are already done for this repository, except where marked. They
are here so the setup can be rebuilt or copied.

### 1. The Pages project (done)

In the Cloudflare dashboard, **Workers & Pages**, **Create application**, then
the Pages **Drag and drop your files** option. The project is called
`connect-four-engine`: that name becomes `connect-four-engine.pages.dev` and is
the `--project-name` in the workflow. A placeholder page was uploaded to
create it. It is not connected to Git, and its production branch is `main`.

### 2. The custom domain (done)

In the project, **Custom domains**, **Set up a custom domain**,
`connect4.allxsmith.com`. Because `allxsmith.com` is on the same Cloudflare
account, Cloudflare adds the DNS record itself: a proxied `CNAME` from
`connect4` to `connect-four-engine.pages.dev`. Nothing else on the zone
changes. The certificate is issued automatically; the domain shows as
**Active** once it is.

### 3. An API token (owner)

**My Profile**, **API Tokens**, **Create Token**, **Create Custom Token**:

- **Permissions:** one row, **Account**, **Cloudflare Pages**, **Edit**.
- **Account Resources:** **Include**, the account that holds the project.
- Nothing else: no zone permissions, no other products.

The token is shown once. It goes straight into the GitHub secret below and is
never written anywhere else.

### 4. The account ID (owner)

On the Cloudflare dashboard's **Workers & Pages** page, in the **Account
details** box on the right, labelled **Account ID**. It is also the 32
character code in the dashboard's address, right after
`dash.cloudflare.com/`.

### 5. Two repository secrets (owner)

In the repository, **Settings**, **Secrets and variables**, **Actions**,
**New repository secret**, twice:

| Name                    | Value                      |
| ----------------------- | -------------------------- |
| `CLOUDFLARE_API_TOKEN`  | The token from step 3      |
| `CLOUDFLARE_ACCOUNT_ID` | The account ID from step 4 |

Use the **Actions** secrets only. Adding them to the Dependabot store would
hand a live deploy token to automated dependency pull requests.

Until both secrets exist, the `preview` and `deploy` jobs fail on the missing
token. The `build` job, and so the docs checks, pass either way.

## Running it by hand

With the token and account ID in `CLOUDFLARE_API_TOKEN` and
`CLOUDFLARE_ACCOUNT_ID` in your shell:

```sh
DOCS_SITE_URL=https://connect4.allxsmith.com pnpm build
npx wrangler pages deploy docs/build --project-name=connect-four-engine --branch=main
```

Use any other `--branch` for a preview instead of the live site.
