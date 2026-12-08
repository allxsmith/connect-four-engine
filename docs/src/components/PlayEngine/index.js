import { useCallback, useEffect, useId, useRef, useState } from 'react';
import clsx from 'clsx';
import Link from '@docusaurus/Link';
import { SIZES, playOut } from '../Board/position';
import boardStyles from '../Board/styles.module.css';
import EngineClient from './client';
import styles from './styles.module.css';

// Same drawing units as <Board>, so the play board matches the diagrams.
const CELL = 40;
const PAD = 10;
const R = 15;

const RULES = [
  { value: 'none', label: 'None (Red starts)' },
  { value: 'pie', label: 'Pie (switch after 1 disc)' },
  { value: 'swap', label: 'Swap (switch after 3 discs)' },
];

const TIMES = [
  { value: 250, label: '0.25 s' },
  { value: 1000, label: '1 s' },
  { value: 3000, label: '3 s' },
  { value: 10000, label: '10 s' },
];

const RULE_NAME = { pie: 'Pie opening', swap: 'Swap opening' };

const otherColour = (c) => (c === 'red' ? 'yellow' : 'red');
const cap = (s) => s.charAt(0).toUpperCase() + s.slice(1);

function formatNodes(n) {
  if (n >= 1e6) return `${(n / 1e6).toFixed(1)}M`;
  if (n >= 1e3) return `${Math.round(n / 1e3)}k`;
  return String(n);
}

/**
 * A board you can play against the engine, which runs in the browser:
 * the Rust engine compiled to WebAssembly, searching in a web worker, with
 * its opening book built in. Every BGA size and opening rule.
 */
export default function PlayEngine() {
  const [size, setSize] = useState('9x9');
  const [rule, setRule] = useState('swap');
  const [youAre, setYouAre] = useState('first');
  const [ms, setMs] = useState(1000);
  // The game so far: { a: '5' | 'swap' | 'keep', by: 'you' | 'engine' }.
  const [moves, setMoves] = useState([]);
  const [pos, setPos] = useState(null);
  const [thinking, setThinking] = useState(false);
  const [engineNote, setEngineNote] = useState(null);
  const [error, setError] = useState(null);
  const [book, setBook] = useState(null);
  const [threads, setThreads] = useState(null);
  const [hover, setHover] = useState(null);

  const clientRef = useRef(null);
  const genRef = useRef(0);
  const msRef = useRef(ms);
  msRef.current = ms;
  const shineId = `c4-play-${useId().replace(/[^a-zA-Z0-9_-]/g, '')}`;

  useEffect(() => {
    const client = new EngineClient();
    clientRef.current = client;
    client
      .request('version')
      .then((v) => {
        setBook(v.bookPositions);
        setThreads(v.threads || 1);
      })
      .catch((e) => setError(e.message));
    return () => {
      client.dispose();
      clientRef.current = null;
    };
  }, []);

  // After every change: ask the engine for the position, and let it move
  // when it is its turn. A newer change makes older answers stale (genRef).
  useEffect(() => {
    const client = clientRef.current;
    if (!client) return;
    const gen = ++genRef.current;
    const actions = moves.map((m) => m.a).join(' ');
    (async () => {
      try {
        const st = await client.request(`state ${size} ${rule} ${actions}`);
        if (gen !== genRef.current) return;
        setPos({ ...st, forMoves: moves.length });
        setError(null);
        if (st.outcome || st.seatToAct === youAre) return;
        setThinking(true);
        const t = await client.request(
          `think ${size} ${rule} ${msRef.current} ${actions}`
        );
        if (gen !== genRef.current) return;
        setThinking(false);
        setEngineNote(t);
        setMoves((m) => [...m, { a: t.action, by: 'engine' }]);
      } catch (e) {
        if (gen !== genRef.current || e.message === 'restarted') return;
        setThinking(false);
        setError(e.message);
        // A failed module may be left in a bad state: start a fresh one.
        client.restart();
      }
    })();
  }, [moves, size, rule, youAre]);

  const stopThinking = useCallback(() => {
    if (thinking) {
      clientRef.current?.restart();
      setThinking(false);
    }
  }, [thinking]);

  const newGame = useCallback(
    (change) => {
      stopThinking();
      change?.();
      setMoves([]);
      setEngineNote(null);
      setHover(null);
      clientRef.current?.request('new').catch(() => {});
    },
    [stopThinking]
  );

  const undo = () => {
    stopThinking();
    setMoves((m) => {
      const next = [...m];
      while (next.length && next[next.length - 1].by === 'engine') next.pop();
      next.pop();
      return next;
    });
    setEngineNote(null);
  };

  // pos must describe the moves on the board now, not the ones before a click.
  const yourTurn =
    pos &&
    pos.forMoves === moves.length &&
    !pos.outcome &&
    !thinking &&
    pos.seatToAct === youAre &&
    !error;
  const act = (a) => {
    if (!yourTurn || !pos.legal.includes(a)) return;
    setHover(null);
    setMoves((m) => [...m, { a, by: 'you' }]);
  };

  const onKeyDown = (e) => {
    if (!pos || e.target.tagName === 'SELECT') return;
    const n = e.key === '0' ? 10 : Number(e.key);
    if (Number.isInteger(n) && n >= 1 && n <= pos.cols) {
      e.preventDefault();
      act(String(n));
    }
  };

  // Drawing.
  const position = playOut(size, pos ? pos.drops : []);
  const { rows, cols, grid, discs, win, heights } = position;
  const width = cols * CELL + PAD * 2;
  const height = rows * CELL + PAD * 2;
  const x = (c) => PAD + c * CELL + CELL / 2;
  const y = (r) => PAD + (rows - 1 - r) * CELL + CELL / 2;
  const lastDisc = discs.length ? discs[discs.length - 1] : null;
  const winCells = new Set(
    win ? win.cells.map((p) => `${p.row}:${p.col}`) : []
  );
  const canDrop = (c) =>
    yourTurn && !pos.decision && pos.legal.includes(String(c + 1));
  const ghost =
    hover !== null && canDrop(hover)
      ? { row: heights[hover], col: hover, colour: pos.colorToMove }
      : null;

  // Who plays which colour.
  const yourColour =
    pos && (youAre === 'first' ? pos.firstColor : otherColour(pos.firstColor));
  const openingDrops = rule === 'swap' ? 3 : rule === 'pie' ? 1 : 0;
  const inOpening =
    pos && pos.swapped === null && rule !== 'none' && pos.plies < openingDrops;

  // The colour decision under pie or swap, once it is made.
  const decisionAt = moves.findIndex((m) => m.a === 'swap' || m.a === 'keep');
  const decided = decisionAt >= 0 ? moves[decisionAt] : null;
  const justDecided =
    decided &&
    decided.by === 'engine' &&
    !moves.slice(decisionAt + 1).some((m) => m.by === 'you');

  let status;
  if (error) {
    status = `The engine hit a problem: ${error}. Start a new game to try again.`;
  } else if (!pos || book === null) {
    status = 'Loading the engine…';
  } else if (pos.outcome) {
    if (!pos.outcome.winner) status = 'A draw: the board is full.';
    else if (pos.outcome.winner === youAre)
      status = `You win with ${cap(pos.outcome.color)}. Well played!`;
    else status = `The engine wins with ${cap(pos.outcome.color)}.`;
  } else if (thinking) {
    if (pos.decision)
      status = `${RULE_NAME[rule]}: the engine is deciding whether to switch colours…`;
    else if (inOpening)
      status =
        rule === 'swap'
          ? `Swap opening: the engine is placing disc ${pos.plies + 1} of 3…`
          : 'Pie opening: the engine is placing the first disc…';
    else status = `The engine is thinking (up to ${ms / 1000} s)…`;
  } else if (!yourTurn) {
    status = 'One moment…';
  } else if (pos.decision) {
    status = `Your call: the engine placed ${
      rule === 'swap' ? 'the three opening discs' : 'the first disc'
    }. Switch to take Red, or keep Yellow. Yellow moves next either way.`;
  } else if (inOpening) {
    status =
      rule === 'swap'
        ? `Swap opening: you place disc ${pos.plies + 1} of 3 (${cap(
            pos.colorToMove
          )}), then the engine picks a side.`
        : 'Pie opening: you place the first disc (Red), then the engine picks a side.';
  } else if (justDecided) {
    status = `The engine ${
      decided.a === 'swap' ? 'switched to Red' : 'kept Yellow'
    }, so you play ${cap(yourColour)}. Your move.`;
  } else {
    status = `Your move: you play ${cap(yourColour)}.`;
  }

  const moveList = moves.map((m, i) => {
    const text =
      m.a === 'swap' ? 'switch' : m.a === 'keep' ? 'keep' : `col ${m.a}`;
    return (
      <li key={i} className={m.by === 'you' ? styles.you : styles.engine}>
        {text}
      </li>
    );
  });

  return (
    <div className={styles.play} onKeyDown={onKeyDown}>
      <div className={styles.settings}>
        <label>
          Board
          <select
            name="size"
            value={size}
            onChange={(e) => newGame(() => setSize(e.target.value))}
          >
            {SIZES.map((s) => (
              <option key={s} value={s}>
                {s}
              </option>
            ))}
          </select>
        </label>
        <label>
          Opening rule
          <select
            name="rule"
            value={rule}
            onChange={(e) => newGame(() => setRule(e.target.value))}
          >
            {RULES.map((r) => (
              <option key={r.value} value={r.value}>
                {r.label}
              </option>
            ))}
          </select>
        </label>
        <label>
          You are
          <select
            name="seat"
            value={youAre}
            onChange={(e) => newGame(() => setYouAre(e.target.value))}
          >
            <option value="first">First player</option>
            <option value="second">Second player</option>
          </select>
        </label>
        <label>
          Engine time
          <select
            name="time"
            value={ms}
            onChange={(e) => setMs(Number(e.target.value))}
          >
            {TIMES.map((t) => (
              <option key={t.value} value={t.value}>
                {t.label} a move
              </option>
            ))}
          </select>
        </label>
      </div>

      <div className={styles.layout}>
        <div className={styles.boardCol}>
          <p
            className={clsx(styles.status, error && styles.statusError)}
            role="status"
            aria-live="polite"
          >
            {thinking && <span className={styles.spinner} aria-hidden />}
            {status}
          </p>
          {rule !== 'none' && pos && !error && (
            <OpeningGuide
              rule={rule}
              youAre={youAre}
              plies={pos.plies}
              deciding={!!pos.decision}
              decided={decided}
              yourColour={yourColour}
            />
          )}
          <svg
            className={clsx(boardStyles.svg, styles.svg)}
            viewBox={`0 0 ${width} ${height}`}
            role="img"
            aria-label={`${size} board, ${discs.length} discs played`}
            onMouseLeave={() => setHover(null)}
          >
            <defs>
              <radialGradient id={shineId} cx="35%" cy="30%" r="70%">
                <stop offset="0%" stopColor="#fff" stopOpacity="0.45" />
                <stop offset="55%" stopColor="#fff" stopOpacity="0" />
              </radialGradient>
            </defs>
            <rect
              className={boardStyles.frame}
              x="1"
              y="1"
              width={width - 2}
              height={height - 2}
              rx="14"
            />
            {grid.map((row, r) =>
              row.map((v, c) => (
                <circle
                  key={`${r}:${c}`}
                  className={boardStyles.cell}
                  cx={x(c)}
                  cy={y(r)}
                  r={R}
                />
              ))
            )}
            {ghost && (
              <circle
                className={clsx(
                  styles.ghost,
                  ghost.colour === 'red' ? boardStyles.red : boardStyles.yellow
                )}
                cx={x(ghost.col)}
                cy={y(ghost.row)}
                r={R}
              />
            )}
            {discs.map((d) => (
              <g
                key={`disc-${d.ply}`}
                className={d === lastDisc ? styles.drop : undefined}
                style={
                  d === lastDisc
                    ? { '--fall': `${(rows - d.row) * CELL}px` }
                    : undefined
                }
              >
                <circle
                  className={clsx(
                    boardStyles.cell,
                    d.colour === 1 ? boardStyles.red : boardStyles.yellow
                  )}
                  cx={x(d.col)}
                  cy={y(d.row)}
                  r={R}
                />
                <circle
                  cx={x(d.col)}
                  cy={y(d.row)}
                  r={R}
                  fill={`url(#${shineId})`}
                  pointerEvents="none"
                />
              </g>
            ))}
            {lastDisc && !winCells.size && (
              <circle
                className={boardStyles.last}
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
                  className={boardStyles.win}
                  cx={x(c)}
                  cy={y(r)}
                  r={R - 2}
                />
              );
            })}
            {Array.from({ length: cols }, (_, c) => (
              <rect
                key={`hit-${c}`}
                className={clsx(styles.hit, canDrop(c) && styles.hitLive)}
                x={PAD + c * CELL}
                y={0}
                width={CELL}
                height={height}
                onMouseEnter={() => setHover(c)}
                onClick={() => act(String(c + 1))}
              />
            ))}
          </svg>
          <div
            className={styles.columns}
            style={{ '--cols': cols, '--pad': `${(PAD / width) * 100}%` }}
          >
            {Array.from({ length: cols }, (_, c) => (
              <button
                key={`col-${c}`}
                type="button"
                className={styles.colButton}
                disabled={!canDrop(c)}
                onClick={() => act(String(c + 1))}
                onFocus={() => setHover(c)}
                onBlur={() => setHover(null)}
                aria-label={`Drop a disc in column ${c + 1}`}
              >
                {c + 1}
              </button>
            ))}
          </div>
          {yourTurn && pos.decision && (
            <div className={styles.decision}>
              <button
                type="button"
                className="button button--primary"
                onClick={() => act('swap')}
              >
                Switch to Red
              </button>
              <button
                type="button"
                className="button button--secondary"
                onClick={() => act('keep')}
              >
                Keep Yellow
              </button>
            </div>
          )}
          <div className={styles.actions}>
            <button
              type="button"
              className="button button--primary button--sm"
              onClick={() => newGame()}
            >
              New game
            </button>
            <button
              type="button"
              className="button button--secondary button--sm"
              onClick={undo}
              disabled={!moves.some((m) => m.by === 'you')}
            >
              Take back
            </button>
          </div>
        </div>

        <aside className={styles.panel} aria-label="The engine">
          <h3>The engine</h3>
          {engineNote ? (
            <EngineReport note={engineNote} />
          ) : (
            <p className={styles.muted}>
              {youAre === 'second'
                ? 'The engine opens.'
                : rule === 'none'
                  ? 'Your move first. The engine answers here with what it found.'
                  : 'You place the opening discs first. The engine answers here once it has picked a side.'}
            </p>
          )}
          <h3>Moves</h3>
          {moveList.length ? (
            <ol className={styles.moves}>{moveList}</ol>
          ) : (
            <p className={styles.muted}>None yet.</p>
          )}
          <p className={styles.small}>
            Keys 1 to {cols === 10 ? '9 and 0' : cols} drop a disc. The engine
            runs in your browser
            {threads !== null &&
              (threads > 1 ? ` on ${threads} cores` : ' on one core')}
            {book !== null &&
              ` with its ${book.toLocaleString()}-position opening book`}
            ; nothing is sent anywhere.{' '}
            <Link to="/docs/getting-started/play-in-browser">How it works</Link>
          </p>
        </aside>
      </div>
    </div>
  );
}

function EngineReport({ note }) {
  const what =
    note.action === 'swap'
      ? 'switched colours'
      : note.action === 'keep'
        ? 'kept its colour'
        : `played column ${note.action}`;
  return (
    <div className={styles.report}>
      <p>
        <strong>It {what}</strong>
        {note.source === 'book' ? ', from its opening book.' : '.'}
      </p>
      {note.source === 'search' &&
        note.action !== 'swap' &&
        note.action !== 'keep' && (
          <dl className={styles.stats}>
            <dt>Evaluation</dt>
            <dd>{note.scoreText} (its view)</dd>
            <dt>Depth</dt>
            <dd>
              {note.depth} plies{note.solved ? ', solved' : ''}
            </dd>
            <dt>Searched</dt>
            <dd>
              {formatNodes(note.nodes)} positions in{' '}
              {(note.ms / 1000).toFixed(1)} s
            </dd>
            {note.pv?.length > 1 && (
              <>
                <dt>Expects</dt>
                <dd>{note.pv.slice(1, 9).join(' ')}</dd>
              </>
            )}
          </dl>
        )}
      {note.note && <p className={styles.small}>{cap(note.note)}.</p>}
    </div>
  );
}

/**
 * What the pie or swap opening asks of each side, with the step the game is
 * on. Under both rules the first player places the opening discs and the
 * second player then picks a colour, so the page says who does what.
 */
function OpeningGuide({ rule, youAre, plies, deciding, decided, yourColour }) {
  const youPlace = youAre === 'first';
  const placer = youPlace ? 'You' : 'The engine';
  const decider = youPlace ? 'the engine' : 'you';
  const discs = rule === 'swap' ? ['Red', 'Yellow', 'Red'] : ['Red'];

  let text;
  if (decided) {
    const who = decided.by === 'you' ? 'You' : 'The engine';
    text = `${who} ${
      decided.a === 'swap' ? 'switched to take Red' : 'kept Yellow'
    }, so you play ${cap(yourColour)} from here.`;
  } else if (rule === 'swap') {
    text = `${placer} ${youPlace ? 'place' : 'places'} the first three discs: Red, Yellow, Red. Then ${decider} ${
      youPlace ? 'picks' : 'pick'
    } a side: switch to take Red, or keep Yellow. Yellow moves next either way.${
      youPlace
        ? ' Keep it even: the engine takes whichever side looks better.'
        : ''
    }`;
  } else {
    text = `${placer} ${youPlace ? 'place' : 'places'} the first disc. Then ${decider} ${
      youPlace ? 'decides' : 'decide'
    } whether to switch and take it as Red. Yellow moves next either way.${
      youPlace
        ? ' A strong first disc is one the engine will take, so pick with care.'
        : ''
    }`;
  }

  const steps = [
    ...discs.map((c) => `${youPlace ? 'You' : 'Engine'}: ${c}`),
    `${youPlace ? 'Engine' : 'You'}: switch or keep`,
  ];
  const now = decided ? steps.length : deciding ? discs.length : plies;

  return (
    <section
      className={styles.guide}
      aria-label={`${RULE_NAME[rule]} explained`}
    >
      <p>
        <strong>{RULE_NAME[rule]}.</strong> {text}
      </p>
      <ol className={styles.steps}>
        {steps.map((step, i) => (
          <li
            key={step + i}
            className={clsx(
              i < now && styles.stepDone,
              i === now && styles.stepNow
            )}
            aria-current={i === now ? 'step' : undefined}
          >
            {step}
          </li>
        ))}
      </ol>
    </section>
  );
}
