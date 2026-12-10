import { useEffect, useRef, useState } from 'react';
import Link from '@docusaurus/Link';
import EngineClient from '../PlayEngine/client';
import { DEFAULTS, SIZES, createPracticeTable, randomPick } from './table';
import styles from './styles.module.css';

const RULES = [
  { value: 'none', label: 'None' },
  { value: 'pie', label: 'Pie (switch after 1 disc)' },
  { value: 'swap', label: 'Swap (switch after 3 discs)' },
];

const OPPONENTS = [
  { value: 'random', label: 'Random: any legal move' },
  { value: 'casual', label: 'Casual: the engine, with slips' },
  { value: 'engine', label: 'Engine: full strength' },
];

const CLOCKS = [
  { value: '180+7', label: '3 min + 7 s a move' },
  { value: '60+3', label: '1 min + 3 s a move' },
  { value: '600+10', label: '10 min + 10 s a move' },
  { value: '', label: 'No clock (like turn-based)' },
];

const MODES = [
  { value: 'training', label: 'Training mode (unrated)' },
  { value: 'rated', label: 'Normal mode (rated)' },
  { value: 'arena', label: 'Arena mode' },
];

const MODE_NOTE = {
  training:
    'An unrated table: the helper offers to switch on, and Auto works once you allow it in its options.',
  rated:
    "A rated table, to check your approved list: the helper switches on only when the opponent's username is on it, and never auto-plays.",
  arena:
    "An Arena table, rated like Normal mode: the helper switches on only when the opponent's username is on your approved list, and never auto-plays.",
};

/**
 * The practice board: a Board Game Arena style table (see ./table.js) with
 * settings around it, and a built-in opponent. The table itself is plain DOM
 * that React leaves alone, so the BGA helper extension can read and click it
 * as it does on BGA.
 */
export default function PracticeTable() {
  const [opts, setOpts] = useState({
    size: '9x9',
    rule: 'swap',
    seat: 'first',
    opponent: 'casual',
    clock: '180+7',
    mode: 'training',
    confirm: false,
    recolour: 'players',
    botName: DEFAULTS.botName,
  });
  const [nameDraft, setNameDraft] = useState(DEFAULTS.botName);
  const [game, setGame] = useState(null);
  const [round, setRound] = useState(0);
  const [helper, setHelper] = useState(false);
  const [botError, setBotError] = useState(null);
  const host = useRef(null);
  const client = useRef(null);
  const opponentRef = useRef(opts.opponent);
  opponentRef.current = opts.opponent;

  // One engine for the page's opponent, kept across games.
  useEffect(() => {
    const c = new EngineClient();
    client.current = c;
    return () => {
      c.dispose();
      client.current = null;
    };
  }, []);

  // A new table for every change of settings, and for New table.
  useEffect(() => {
    setBotError(null);
    client.current?.request('new').catch(() => {});
    const table = createPracticeTable(
      host.current,
      { ...opts, youName: 'You' },
      {
        opponent: (g) => opponentMove(client.current, opponentRef.current, g),
        onChange: (info) => {
          setGame(info);
          if (info.botError) setBotError(info.botError);
        },
      }
    );
    return () => table.destroy();
  }, [opts, round]);

  // Whether the extension is on the page: its badge.
  useEffect(() => {
    const check = () => setHelper(!!document.getElementById('c4bga-badge'));
    check();
    const t = setInterval(check, 1000);
    return () => clearInterval(t);
  }, []);

  const set = (key) => (e) =>
    setOpts((o) => ({
      ...o,
      [key]: e.target.type === 'checkbox' ? e.target.checked : e.target.value,
    }));
  const commitName = () => {
    const name = nameDraft.trim() || DEFAULTS.botName;
    setNameDraft(name);
    if (name !== opts.botName) setOpts((o) => ({ ...o, botName: name }));
  };

  let status = 'Setting up the table…';
  if (game) {
    if (game.outcome) {
      status =
        game.outcome.you === 'draw'
          ? 'A draw: the board is full.'
          : game.outcome.you === 'won'
            ? `You won${game.outcome.reason === 'time' ? ' on time' : ''}.`
            : `${opts.botName} won${game.outcome.reason === 'time' ? ' on time' : ''}.`;
    } else if (game.yourTurn) {
      status = game.decision
        ? 'Your turn: swap colours, or keep them by dropping a disc.'
        : `Your turn (${game.yourColor}).`;
    } else if (game.stateName === 'confirmMove') {
      status = 'Confirm your move.';
    } else {
      status = `${opts.botName} is thinking…`;
    }
  }

  return (
    <div className={styles.practice}>
      <p
        className={helper ? styles.helperOn : styles.helperOff}
        data-practice="helper"
      >
        {helper
          ? 'The BGA helper is running on this page: its badge is at the top right.'
          : 'No helper badge yet. Install the extension, or reload this page after installing it.'}{' '}
        <Link to="/docs/getting-started/practice-board">
          How to use this page
        </Link>
      </p>

      <form className={styles.settings} onSubmit={(e) => e.preventDefault()}>
        <label>
          Board
          <select name="size" value={opts.size} onChange={set('size')}>
            {SIZES.map((s) => (
              <option key={s} value={s}>
                {s}
              </option>
            ))}
          </select>
        </label>
        <label>
          Opening rule
          <select name="rule" value={opts.rule} onChange={set('rule')}>
            {RULES.map((r) => (
              <option key={r.value} value={r.value}>
                {r.label}
              </option>
            ))}
          </select>
        </label>
        <label>
          You are
          <select name="seat" value={opts.seat} onChange={set('seat')}>
            <option value="first">First player</option>
            <option value="second">Second player</option>
          </select>
        </label>
        <label>
          Opponent
          <select
            name="opponent"
            value={opts.opponent}
            onChange={set('opponent')}
          >
            {OPPONENTS.map((r) => (
              <option key={r.value} value={r.value}>
                {r.label}
              </option>
            ))}
          </select>
        </label>
        <label>
          Clock
          <select name="clock" value={opts.clock} onChange={set('clock')}>
            {CLOCKS.map((r) => (
              <option key={r.value} value={r.value}>
                {r.label}
              </option>
            ))}
          </select>
        </label>
        <label>
          Table type
          <select name="mode" value={opts.mode} onChange={set('mode')}>
            {MODES.map((r) => (
              <option key={r.value} value={r.value}>
                {r.label}
              </option>
            ))}
          </select>
        </label>
        <label>
          {"Opponent's username"}
          <input
            name="botName"
            value={nameDraft}
            maxLength={40}
            onChange={(e) => setNameDraft(e.target.value)}
            onBlur={commitName}
            onKeyDown={(e) => e.key === 'Enter' && commitName()}
          />
        </label>
        <label className={styles.check}>
          <input
            type="checkbox"
            name="confirm"
            checked={opts.confirm}
            onChange={set('confirm')}
          />
          Confirm each move
        </label>
        <details className={styles.more}>
          <summary>More</summary>
          <label>
            After a swap, recolour
            <select
              name="recolour"
              value={opts.recolour}
              onChange={set('recolour')}
            >
              <option value="players">the players (discs stay)</option>
              <option value="discs">the discs (players stay)</option>
            </select>
          </label>
          <p>
            BGA can show a colour switch either way. The helper reads both, so
            try both.
          </p>
        </details>
      </form>
      <p className={styles.modeNote}>{MODE_NOTE[opts.mode]}</p>

      <div className={styles.bar}>
        <p className={styles.status} aria-live="polite" data-practice="status">
          {status}
        </p>
        <button
          type="button"
          className="button button--primary button--sm"
          onClick={() => setRound((r) => r + 1)}
        >
          New table
        </button>
      </div>
      {botError && (
        <p className={styles.error}>
          {`The opponent's engine hit a problem (${botError}), so it played a random move.`}
        </p>
      )}

      <div ref={host} className={styles.host} />

      {game && (
        <p className={styles.moves} data-practice="moves">
          Moves so far:{' '}
          <code>{game.actions.length ? game.actions.join(' ') : 'none'}</code>{' '}
          <span className={styles.hint}>
            (columns from 1, plus swap or keep: the engine&apos;s notation)
          </span>
        </p>
      )}
    </div>
  );
}

/**
 * The practice opponent's move.
 * - random: any legal action, swap and keep included.
 * - casual: the engine at 0.2 s, but one move in three is random.
 * - engine: the engine on the table's clock, or 1 s a move with no clock.
 */
async function opponentMove(client, level, g) {
  const legal = g.legal;
  const drops = legal.filter((a) => /^\d+$/.test(a));
  if (level === 'random' || !client) {
    if (g.decision) return Math.random() < 0.5 ? 'swap' : 'keep';
    return randomPick(drops);
  }
  if (level === 'casual' && !g.decision && Math.random() < 1 / 3)
    return randomPick(drops);
  const moves = g.actions.join(' ');
  const cmd =
    level === 'engine' && g.clock
      ? `clock ${g.size} ${g.rule} ${g.clock} ${moves}`
      : `think ${g.size} ${g.rule} ${level === 'engine' ? 1000 : 200} ${moves}`;
  const res = await client.request(cmd.trim());
  return res.action;
}
