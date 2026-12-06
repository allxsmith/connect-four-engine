import { useEffect, useMemo, useRef, useState } from 'react';
import clsx from 'clsx';
import Link from '@docusaurus/Link';
import { playOut, threatCells } from '../Board/position';
import GetStarted from '../GetStarted';
import styles from './styles.module.css';

/**
 * A real game the engine played against itself on the BGA Arena setup (9x9,
 * swap rule, the first disc chosen at random): Red, Yellow and Red open in
 * columns 2, 4 and 5, the second
 * player swaps colours, and Red (now the second player) wins on move 53 with
 * four across the third row.
 */
export const HERO_SIZE = '9x9';
export const HERO_MOVES =
  '2,4,5,5,5,5,4,5,5,5,2,2,2,7,4,7,7,4,4,4,4,6,9,2,7,8,8,7,2,7,4,9,7,9,9,9,9,7,9,9,9,4,3,5,5,7,2,2,2,8,8,6,6';
const SWAP_AFTER = 3;

const STEP_MS = 340;
const HOLD_MS = 3800;
const CELL = 50;
const PAD = 14;
const R = 19;

/** The feature line. Hovering or focusing one lights up part of the board. */
const FEATURES = [
  {
    label: 'Every BGA variant',
    to: '/docs/variants/board-sizes',
    light: 'variants',
  },
  {
    label: 'Alpha-beta search',
    to: '/docs/how-it-works/search',
    light: 'search',
  },
  { label: 'Opening book', to: '/docs/opening-book/overview', light: 'book' },
  {
    label: 'Self-play tuned',
    to: '/docs/how-it-works/tuning',
    light: 'tuning',
  },
];

const LIGHT_NOTE = {
  variants: '6x7 · 8x9 · 9x8 · 9x9 · 10x10, with no rule, pie or swap',
  search: "Past the book, each move is the search's pick; column 6 makes four",
  book: 'The three opening discs, then the swap decision, taken from the book',
  tuning: 'Threat cells, the features the tuned evaluation weighs most',
};

function prefersReducedMotion() {
  return (
    typeof window !== 'undefined' &&
    window.matchMedia('(prefers-reduced-motion: reduce)').matches
  );
}

export default function BoardHero({ title, tagline }) {
  const game = useMemo(() => playOut(HERO_SIZE, HERO_MOVES), []);
  const total = game.moves.length;
  const { rows, cols } = game;

  // The server renders the finished game; the client replays it.
  const [ply, setPly] = useState(total);
  const [fading, setFading] = useState(false);
  const [light, setLight] = useState(null);
  const heroRef = useRef(null);
  const visible = useRef(true);

  useEffect(() => {
    const hero = heroRef.current;
    const observer = new IntersectionObserver(([entry]) => {
      visible.current = entry.isIntersecting;
    });
    observer.observe(hero);
    return () => observer.disconnect();
  }, []);

  // One clock drives the whole game: each tick drops the next disc, and the
  // finished game holds, fades and starts again.
  useEffect(() => {
    if (prefersReducedMotion()) return undefined;
    setPly(0);
    let current = 0;
    let holdUntil = 0;
    const timer = setInterval(() => {
      if (!visible.current || document.hidden) return;
      const now = Date.now();
      if (current < total) {
        current += 1;
        setPly(current);
        if (current === total) holdUntil = now + HOLD_MS;
        return;
      }
      if (now < holdUntil) return;
      if (!holdUntil) return;
      holdUntil = 0;
      setFading(true);
      setTimeout(() => {
        current = 0;
        setPly(0);
        setFading(false);
      }, 700);
    }, STEP_MS);
    return () => clearInterval(timer);
  }, [total]);

  const shown = game.discs.slice(0, ply);
  const done = ply === total;
  const grid = useMemo(() => {
    const g = Array.from({ length: rows }, () => Array(cols).fill(0));
    shown.forEach((d) => {
      g[d.row][d.col] = d.colour;
    });
    return g;
  }, [shown, rows, cols]);
  const threats = useMemo(
    () =>
      light === 'tuning'
        ? [
            ...threatCells(grid, 1).map((p) => ({ ...p, colour: 1 })),
            ...threatCells(grid, 2).map((p) => ({ ...p, colour: 2 })),
          ]
        : [],
    [light, grid]
  );

  const width = cols * CELL + PAD * 2;
  const height = rows * CELL + PAD * 2;
  const x = (c) => PAD + c * CELL + CELL / 2;
  const y = (r) => PAD + (rows - 1 - r) * CELL + CELL / 2;
  const winCol = game.moves[total - 1] - 1;

  return (
    <header ref={heroRef} className={styles.hero}>
      <div className={styles.glow} aria-hidden="true" />
      <div className={clsx('container', styles.inner)}>
        <div className={styles.copy}>
          <p className={styles.kicker}>
            <span className={styles.dotRed} />
            <span className={styles.dotYellow} />
            <span className={styles.dotRed} />
            <span className={styles.dotYellow} />
            Built for Board Game Arena
          </p>
          <h1 className={styles.title}>{title}</h1>
          <p className={styles.tagline}>{tagline}</p>
          <ul className={styles.features}>
            {FEATURES.map((f) => (
              <li key={f.light}>
                <Link
                  to={f.to}
                  className={clsx(
                    styles.feature,
                    light === f.light && styles.featureOn
                  )}
                  onMouseEnter={() => setLight(f.light)}
                  onMouseLeave={() => setLight(null)}
                  onFocus={() => setLight(f.light)}
                  onBlur={() => setLight(null)}
                >
                  {f.label}
                </Link>
              </li>
            ))}
          </ul>
          <div className={styles.actions}>
            <Link
              className={clsx('button button--lg', styles.primary)}
              to="/docs/getting-started/intro"
            >
              Get started
            </Link>
            <Link
              className={clsx('button button--lg', styles.secondary)}
              to="/docs/variants/arena"
            >
              Play the Arena setup
            </Link>
          </div>
          <GetStarted />
        </div>

        <div className={styles.boardWrap}>
          <svg
            className={clsx(
              styles.board,
              light === 'variants' && styles.boardLit
            )}
            viewBox={`0 0 ${width} ${height}`}
            role="img"
            aria-label="A 9x9 Connect Four game the engine played against itself under the swap rule: after the three opening discs the second player swaps colours, and Red wins on move 53 with four in a row across the third row."
          >
            <defs>
              <mask id="hero-holes">
                <rect x="0" y="0" width={width} height={height} fill="#fff" />
                {Array.from({ length: rows }, (_, r) =>
                  Array.from({ length: cols }, (__, c) => (
                    <circle
                      key={`${r}-${c}`}
                      cx={x(c)}
                      cy={y(r)}
                      r={R}
                      fill="#000"
                    />
                  ))
                )}
              </mask>
              <radialGradient id="hero-shine" cx="35%" cy="30%" r="70%">
                <stop offset="0%" stopColor="#fff" stopOpacity="0.5" />
                <stop offset="60%" stopColor="#fff" stopOpacity="0" />
              </radialGradient>
            </defs>

            {light === 'search' && (
              <rect
                className={styles.columnBand}
                x={PAD + winCol * CELL + 3}
                y={PAD - 4}
                width={CELL - 6}
                height={rows * CELL + 8}
                rx="10"
              />
            )}

            <g className={clsx(styles.discs, fading && styles.fading)}>
              {shown.map((d) => (
                <g
                  key={d.ply}
                  className={styles.disc}
                  style={{ '--fall': `${-(y(d.row) + CELL)}px` }}
                >
                  <circle
                    className={d.colour === 1 ? styles.red : styles.yellow}
                    cx={x(d.col)}
                    cy={y(d.row)}
                    r={R + 1}
                  />
                  <circle
                    cx={x(d.col)}
                    cy={y(d.row)}
                    r={R + 1}
                    fill="url(#hero-shine)"
                  />
                </g>
              ))}
            </g>

            <rect
              className={styles.frame}
              x="0"
              y="0"
              width={width}
              height={height}
              rx="18"
              mask="url(#hero-holes)"
            />

            {light === 'book' &&
              game.discs
                .slice(0, Math.min(SWAP_AFTER, ply))
                .map((d) => (
                  <circle
                    key={`book-${d.ply}`}
                    className={styles.bookRing}
                    cx={x(d.col)}
                    cy={y(d.row)}
                    r={R + 4}
                  />
                ))}
            {threats.map((t) => (
              <circle
                key={`t-${t.colour}-${t.row}-${t.col}`}
                className={
                  t.colour === 1 ? styles.threatRed : styles.threatYellow
                }
                cx={x(t.col)}
                cy={y(t.row)}
                r={R - 6}
              />
            ))}
            {done &&
              !fading &&
              game.win.cells.map((p) => (
                <circle
                  key={`win-${p.row}-${p.col}`}
                  className={styles.win}
                  cx={x(p.col)}
                  cy={y(p.row)}
                  r={R + 3}
                />
              ))}
          </svg>
          <div className={styles.boardBar} aria-hidden="true">
            <span className={styles.chip}>9x9 · swap · BGA Arena</span>
            {ply >= SWAP_AFTER && ply < SWAP_AFTER + 6 && (
              <span className={clsx(styles.chip, styles.swapChip)}>Swap!</span>
            )}
            <span className={styles.chip}>
              {done ? 'Red wins on move 53' : `Move ${ply} of ${total}`}
            </span>
          </div>
          <p className={styles.lightNote} aria-live="polite">
            {light ? LIGHT_NOTE[light] : ' '}
          </p>
        </div>
      </div>
    </header>
  );
}
