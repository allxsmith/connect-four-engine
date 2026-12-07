// @ts-check
// The Connect Four engine's documentation site.
// See https://docusaurus.io/docs/api/docusaurus-config

import { themes as prismThemes } from 'prism-react-renderer';

const repo = 'https://github.com/allxsmith/connect-four-engine';

// The live site is https://connect4.allxsmith.com, and each pull request gets
// a preview on pages.dev, so CI sets DOCS_SITE_URL to the address a build will
// be served at (.github/workflows/docs.yml). The placeholder only feeds the
// sitemap, canonical links and robots.txt of local builds.
const siteUrl =
  process.env.DOCS_SITE_URL || 'https://connect-four-engine.local';
const baseUrl = process.env.DOCS_BASE_URL || '/';

/** @type {import('@docusaurus/types').Config} */
const config = {
  title: 'Connect Four Engine',
  tagline:
    'A Rust engine for every Board Game Arena variant: five board sizes, pie and swap openings, alpha-beta search, an opening book and self-play tuning.',
  favicon: 'img/favicon.svg',

  url: siteUrl,
  baseUrl,
  organizationName: 'allxsmith',
  projectName: 'connect-four-engine',
  trailingSlash: false,

  onBrokenLinks: 'throw',
  onBrokenAnchors: 'throw',
  markdown: {
    hooks: {
      onBrokenMarkdownLinks: 'throw',
    },
  },

  i18n: {
    defaultLocale: 'en',
    locales: ['en'],
  },

  presets: [
    [
      'classic',
      /** @type {import('@docusaurus/preset-classic').Options} */
      ({
        docs: {
          sidebarPath: './sidebars.js',
          editUrl: `${repo}/edit/main/docs`,
          showLastUpdateTime: false,
        },
        blog: false,
        theme: {
          customCss: './src/css/custom.css',
        },
      }),
    ],
  ],

  plugins: [
    // Writes robots.txt with the site's own sitemap and llms.txt addresses.
    './src/plugins/robots-txt.js',
    // Hashed file name for the engine's WebAssembly module (the play page).
    './src/plugins/wasm-asset.js',
    // Installable app: manifest and home screen icons on every page, and a
    // service worker that keeps the play page and the engine offline.
    './src/plugins/pwa.js',
    [
      'docusaurus-plugin-llms',
      {
        // /llms.txt (an index), /llms-full.txt (every page in one file) and a
        // markdown twin of every page, per llmstxt.org. Without the twins the
        // .md links in llms.txt would 404.
        generateLLMsTxt: true,
        generateLLMsFullTxt: true,
        generateMarkdownFiles: true,
        excludeImports: true,
        removeDuplicateHeadings: true,
        docsDir: 'docs',
        title: 'Connect Four Engine',
        description:
          'A Connect Four engine in Rust for every Board Game Arena variant (6x7, 8x9, 9x8, 9x9, 10x10; no opening rule, pie or swap). Build it, play it from the command line, and read how its search, evaluation, opening book and tuning work.',
        includeBlog: false,
        includeOrder: [
          'getting-started/intro*',
          'getting-started/install*',
          'getting-started/first-game*',
          'getting-started/*',
          'cli/overview*',
          'cli/usage*',
          'cli/*',
          'variants/*',
          'how-it-works/*',
          'opening-book/*',
          'roadmap/*',
        ],
        includeUnmatchedLast: true,
      },
    ],
  ],

  themeConfig:
    /** @type {import('@docusaurus/preset-classic').ThemeConfig} */
    ({
      colorMode: {
        defaultMode: 'light',
        disableSwitch: false,
        respectPrefersColorScheme: true,
      },
      announcementBar: {
        // Docusaurus remembers a dismissal by id: give every new announcement
        // a new id, or readers who closed the last one never see it.
        id: 'install-app-2026-12',
        content:
          'New: <a href="/docs/getting-started/install-app">install the engine as an app</a> on your phone, and <a href="/play">play it</a> offline.',
        isCloseable: true,
      },
      image: 'img/social-card.png',
      metadata: [
        {
          name: 'keywords',
          content:
            'connect four, connect 4, connect four engine, connect four solver, board game arena, bga, rust, alpha-beta, minimax, bitboard, opening book, swap rule, pie rule, 9x9, 10x10, self-play tuning',
        },
        { name: 'twitter:card', content: 'summary_large_image' },
      ],
      docs: {
        sidebar: {
          hideable: true,
          autoCollapseCategories: true,
        },
      },
      navbar: {
        title: 'Connect Four Engine',
        logo: {
          alt: 'Connect Four Engine logo: four discs in a row',
          src: 'img/logo.svg',
          srcDark: 'img/logo-dark.svg',
        },
        items: [
          {
            type: 'docSidebar',
            sidebarId: 'gettingStarted',
            position: 'left',
            label: 'Getting started',
          },
          {
            type: 'docSidebar',
            sidebarId: 'variants',
            position: 'left',
            label: 'BGA variants',
          },
          {
            type: 'docSidebar',
            sidebarId: 'howItWorks',
            position: 'left',
            label: 'How it works',
          },
          {
            type: 'docSidebar',
            sidebarId: 'openingBook',
            position: 'left',
            label: 'Opening book',
          },
          {
            type: 'docSidebar',
            sidebarId: 'cli',
            position: 'left',
            label: 'CLI',
          },
          {
            type: 'docSidebar',
            sidebarId: 'roadmap',
            position: 'left',
            label: 'Roadmap',
          },
          {
            to: '/play',
            label: 'Play',
            position: 'right',
            className: 'header-play-link',
          },
          {
            href: repo,
            position: 'right',
            className: 'header-github-link',
            'aria-label': 'GitHub repository',
          },
        ],
      },
      footer: {
        style: 'dark',
        logo: {
          alt: 'Connect Four Engine',
          src: 'img/wordmark-white.svg',
          width: 220,
          height: 47,
        },
        links: [
          {
            title: 'Docs',
            items: [
              { label: 'Getting started', to: '/docs/getting-started/intro' },
              { label: 'Play the engine', to: '/play' },
              {
                label: 'Install the app',
                to: '/docs/getting-started/install-app',
              },
              { label: 'BGA variants', to: '/docs/variants/board-sizes' },
              { label: 'How it works', to: '/docs/how-it-works/overview' },
              { label: 'CLI reference', to: '/docs/cli/usage' },
            ],
          },
          {
            title: 'Project',
            items: [
              { label: 'Roadmap', to: '/docs/roadmap' },
              {
                label: 'Contributing',
                to: '/docs/getting-started/contributing',
              },
              { label: 'Issues', href: `${repo}/issues` },
              { label: 'Releases', href: `${repo}/releases` },
            ],
          },
          {
            title: 'More',
            items: [
              { label: 'GitHub', href: repo },
              { label: 'llms.txt', href: 'pathname:///llms.txt' },
              { label: 'Board Game Arena', href: 'https://boardgamearena.com' },
            ],
          },
        ],
        copyright: `Copyright © ${new Date().getFullYear()} allxsmith. <br/>Source code licensed <a href="https://opensource.org/licenses/mit-license.php">MIT</a>. Website content licensed <a href="https://creativecommons.org/licenses/by-nc-sa/4.0/">CC BY-NC-SA 4.0</a>.<br/>Built with <a href="https://docusaurus.io/">Docusaurus</a>. Not affiliated with Board Game Arena.`,
      },
      prism: {
        theme: prismThemes.oneLight,
        darkTheme: prismThemes.nightOwl,
        additionalLanguages: ['rust', 'toml', 'bash'],
      },
    }),
};

export default config;
