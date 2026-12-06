import MDXComponents from '@theme-original/MDXComponents';
import Board from '@site/src/components/Board';
import Game from '@site/src/components/Game';

/**
 * Board and Game are used on many pages, so they are registered here and
 * pages use them without an import line. Spreading @theme-original keeps
 * Docusaurus's own mapping. A missing registration fails loudly: MDX throws
 * "Expected component `X` to be defined" during the build, naming the file.
 */
export default {
  ...MDXComponents,
  Board,
  Game,
};
