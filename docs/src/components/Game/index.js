import { useState } from 'react';
import Board from '../Board';
import { parseMoves, parseSize } from '../Board/position';
import styles from './styles.module.css';

/**
 * Steps through a sequence of moves, with buttons and the arrow keys.
 *
 *   <Game size="9x9" moves="2,4,5,5,5,5" start={3} notes={{3: 'Swap here'}} />
 *
 * - start: how many moves are on the board at first (default all of them).
 * - notes: a note to show at a given move number.
 * - Board's own props (threats, columns...) pass through.
 */
export default function Game({
  size = '6x7',
  moves = '',
  start,
  notes = {},
  ...boardProps
}) {
  const { cols } = parseSize(size);
  const list = parseMoves(moves, cols);
  const [ply, setPly] = useState(
    start === undefined ? list.length : Math.min(start, list.length)
  );
  const go = (n) => setPly(Math.max(0, Math.min(list.length, n)));

  const onKeyDown = (e) => {
    const keys = {
      ArrowLeft: ply - 1,
      ArrowRight: ply + 1,
      Home: 0,
      End: list.length,
    };
    if (e.key in keys) {
      e.preventDefault();
      go(keys[e.key]);
    }
  };

  const note = notes[ply];
  return (
    <div
      className={styles.game}
      tabIndex={0}
      onKeyDown={onKeyDown}
      role="group"
      aria-label={`Game viewer, ${size}. Use the arrow keys to step through the moves.`}
    >
      <Board
        size={size}
        moves={list}
        plies={ply}
        compact
        toMove="auto"
        {...boardProps}
      />
      <div className={styles.controls}>
        <button
          type="button"
          className={styles.btn}
          onClick={() => go(0)}
          disabled={ply === 0}
          aria-label="First move"
        >
          ⏮
        </button>
        <button
          type="button"
          className={styles.btn}
          onClick={() => go(ply - 1)}
          disabled={ply === 0}
          aria-label="Previous move"
        >
          ◀
        </button>
        <span className={styles.counter} aria-live="polite">
          Move {ply} of {list.length}
          {ply > 0 && <> · column {list[ply - 1]}</>}
        </span>
        <button
          type="button"
          className={styles.btn}
          onClick={() => go(ply + 1)}
          disabled={ply === list.length}
          aria-label="Next move"
        >
          ▶
        </button>
        <button
          type="button"
          className={styles.btn}
          onClick={() => go(list.length)}
          disabled={ply === list.length}
          aria-label="Last move"
        >
          ⏭
        </button>
      </div>
      {note && <p className={styles.note}>{note}</p>}
      <p className={styles.moves}>
        <span className={styles.movesLabel}>Moves:</span>{' '}
        {list.map((c, i) => (
          <button
            type="button"
            key={i}
            className={i < ply ? styles.played : styles.unplayed}
            onClick={() => go(i + 1)}
            aria-label={`Go to move ${i + 1}, column ${c}`}
          >
            {c}
          </button>
        ))}
      </p>
    </div>
  );
}
