import { useId } from 'react';
import clsx from 'clsx';
import {
  colourName,
  describe,
  parseCells,
  parseSize,
  playOut,
  threatCells,
} from './position';
import styles from './styles.module.css';

const CELL = 40;
const PAD = 10;
const R = 15;

function cellKey(row, col) {
  return `${row}:${col}`;
}

/**
 * A Connect Four position, drawn in SVG at build time.
 *
 *   <Board size="9x9" moves="5,5,4" />
 *
 * - size: rows x columns, as BGA writes them (6x7, 8x9, 9x8, 9x9, 10x10).
 * - moves: columns from 1, comma separated or plain digits, as in the CLI.
 * - win: outline a four-in-a-row if the moves made one (default true).
 * - threats: "red", "yellow" or "both" marks the cells that would complete
 *   four for that colour; or a list of "col:row" cells (rows from 1 at the
 *   bottom) to mark by hand.
 * - highlight: "col:row" cells to ring, for pointing at something.
 * - columns: show the column numbers (default true).
 * - last: ring the last disc played (default true).
 * - toMove: a label for whose move it is; "auto" works it out from the moves.
 * - caption: a line under the board.
 */
export default function Board({
  size = '6x7',
  moves = '',
  win = true,
  threats,
  highlight,
  columns = true,
  last = true,
  toMove,
  caption,
  plies,
  className,
  compact = false,
}) {
  const shineId = `c4-shine-${useId().replace(/[^a-zA-Z0-9_-]/g, '')}`;
  parseSize(size);
  const all = playOut(size, moves);
  const position =
    plies === undefined ? all : playOut(size, all.moves.slice(0, plies));
  const { rows, cols, grid, discs } = position;

  const width = cols * CELL + PAD * 2;
  const height = rows * CELL + PAD * 2 + (columns ? 22 : 0);
  const x = (c) => PAD + c * CELL + CELL / 2;
  const y = (r) => PAD + (rows - 1 - r) * CELL + CELL / 2;

  const winCells = new Set(
    win && position.win
      ? position.win.cells.map((p) => cellKey(p.row, p.col))
      : []
  );

  const threatMarks = [];
  if (typeof threats === 'string' && /^(red|yellow|both)$/.test(threats)) {
    if (threats !== 'yellow') {
      threatCells(grid, 1).forEach((p) =>
        threatMarks.push({ ...p, colour: 1 })
      );
    }
    if (threats !== 'red') {
      threatCells(grid, 2).forEach((p) =>
        threatMarks.push({ ...p, colour: 2 })
      );
    }
  } else if (threats) {
    parseCells(threats).forEach((p) =>
      threatMarks.push({ row: p.row - 1, col: p.col - 1, colour: 0 })
    );
  }
  const rings = parseCells(highlight).map((p) => ({
    row: p.row - 1,
    col: p.col - 1,
  }));

  const lastDisc = last && discs.length ? discs[discs.length - 1] : null;
  const side = discs.length % 2 === 0 ? 'Red' : 'Yellow';
  const moveLabel =
    toMove === 'auto' ? (position.win ? null : `${side} to move`) : toMove;
  const label = describe(size, position, toMove === 'auto' ? side : null);

  return (
    <figure
      className={clsx(styles.figure, compact && styles.compact, className)}
    >
      <svg
        className={styles.svg}
        viewBox={`0 0 ${width} ${height}`}
        role="img"
        aria-label={label}
      >
        <defs>
          <radialGradient id={shineId} cx="35%" cy="30%" r="70%">
            <stop offset="0%" stopColor="#fff" stopOpacity="0.45" />
            <stop offset="55%" stopColor="#fff" stopOpacity="0" />
          </radialGradient>
        </defs>
        <rect
          className={styles.frame}
          x="1"
          y="1"
          width={width - 2}
          height={rows * CELL + PAD * 2 - 2}
          rx="14"
        />
        {grid.map((row, r) =>
          row.map((v, c) => (
            <circle
              key={cellKey(r, c)}
              className={clsx(
                styles.cell,
                v === 1 && styles.red,
                v === 2 && styles.yellow
              )}
              cx={x(c)}
              cy={y(r)}
              r={R}
            />
          ))
        )}
        {discs.map((d) => (
          <circle
            key={`shine-${d.ply}`}
            cx={x(d.col)}
            cy={y(d.row)}
            r={R}
            fill={`url(#${shineId})`}
            pointerEvents="none"
          />
        ))}
        {threatMarks.map((t) => (
          <circle
            key={`threat-${t.colour}-${cellKey(t.row, t.col)}`}
            className={clsx(
              styles.threat,
              t.colour === 1 && styles.threatRed,
              t.colour === 2 && styles.threatYellow
            )}
            cx={x(t.col)}
            cy={y(t.row)}
            r={R - 7}
          />
        ))}
        {lastDisc && !winCells.size && (
          <circle
            className={styles.last}
            cx={x(lastDisc.col)}
            cy={y(lastDisc.row)}
            r={5}
          />
        )}
        {[...winCells].map((k) => {
          const [r, c] = k.split(':').map(Number);
          return (
            <circle
              key={`win-${k}`}
              className={styles.win}
              cx={x(c)}
              cy={y(r)}
              r={R - 2}
            />
          );
        })}
        {rings.map((p) => (
          <circle
            key={`ring-${cellKey(p.row, p.col)}`}
            className={styles.ring}
            cx={x(p.col)}
            cy={y(p.row)}
            r={R + 2}
          />
        ))}
        {columns &&
          Array.from({ length: cols }, (_, c) => (
            <text
              key={`col-${c}`}
              className={styles.colNum}
              x={x(c)}
              y={rows * CELL + PAD * 2 + 16}
              textAnchor="middle"
            >
              {c + 1}
            </text>
          ))}
      </svg>
      {(caption || moveLabel || position.win) && (
        <figcaption className={styles.caption}>
          {position.win && (
            <span className={styles.badge}>
              {colourName(position.win.colour)} wins
            </span>
          )}
          {!position.win && moveLabel && (
            <span className={styles.badge}>{moveLabel}</span>
          )}
          {caption && <span>{caption}</span>}
        </figcaption>
      )}
    </figure>
  );
}
