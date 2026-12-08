// @ts-check
// One sidebar per navbar entry, as on bestax.io, rather than one long list.

/** @type {import('@docusaurus/plugin-content-docs').SidebarsConfig} */
const sidebars = {
  gettingStarted: [
    'getting-started/intro',
    'getting-started/download',
    'getting-started/install',
    'getting-started/first-game',
    'getting-started/play-in-browser',
    'getting-started/install-app',
    'getting-started/bga-extension',
    'getting-started/practice-board',
    'getting-started/contributing',
    'getting-started/hosting',
  ],
  variants: [
    'variants/board-sizes',
    'variants/opening-rules',
    'variants/arena',
  ],
  howItWorks: [
    'how-it-works/overview',
    'how-it-works/bitboards',
    'how-it-works/search',
    'how-it-works/evaluation',
    'how-it-works/neural-eval',
    'how-it-works/time-manager',
    'how-it-works/pondering',
    'how-it-works/tuning',
    'how-it-works/testing',
  ],
  openingBook: [
    'opening-book/overview',
    'opening-book/building',
    'opening-book/format',
    'opening-book/swap-table',
  ],
  cli: ['cli/overview', 'cli/commands', 'cli/usage'],
  roadmap: ['roadmap/index'],
};

export default sidebars;
