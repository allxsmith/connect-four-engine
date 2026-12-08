// The practice board's table: a Connect Four game laid out the way Board Game
// Arena (BGA) lays out its table page, so the BGA helper extension can be
// tried when nobody is online to play.
//
// It copies only the parts of BGA's page that the extension reads (see
// extension/src/bga.js and page.js), with this project's own look:
// - squares #square_X_Y (X the column from 1, Y the row from 1 at the top),
//   each disc a div.disc.disccolor_RRGGBB inside its square, and the last
//   disc's square marked lastMove;
// - window.gameui (game_name, player_id, gamedatas.players and .gamestate,
//   isCurrentPlayerActive) and window.bgaGameData.tableOptions: 100 board
//   size ("9x9", rows x columns), 101 opening rule, 200 game speed, 201 game
//   mode ("Training mode", "Normal mode", "Arena mode");
// - game states playerTurn, playerTurnOrSwap (the pie or swap decision),
//   confirmMove and gameEnd;
// - #timeToThink_<player id> clocks (m:ss), #player_name_<player id>, and the
//   #generalactions buttons (Swap colours, Confirm).
//
// It is plain DOM code with no framework, so the docs page (React) and the
// extension's browser tests (a bare HTML page) run the very same table. The
// opponent is passed in: the docs page uses the engine, the tests anything.
//
// Rules are the engine's (engine/src/opening.rs): under pie the first player
// drops one disc, under swap three (red, yellow, red); then the second player
// either swaps colours or keeps them by dropping a disc.

export const SIZES = ['6x7', '8x9', '9x8', '9x9', '10x10'];
export const RULES = ['none', 'pie', 'swap'];
export const MODES = {
  training: 'Training mode',
  rated: 'Normal mode',
  arena: 'Arena mode',
};
const RULE_LABELS = { none: 'None', pie: 'Pie rule', swap: 'Swap rule' };
const RED = 'ff0000';
const YELLOW = 'ffff00';
// Player ids, as BGA's are: numbers, read as strings.
export const YOU_ID = '7000001';
export const BOT_ID = '7000002';

/** The defaults, and what each option takes. */
export const DEFAULTS = {
  size: '9x9',
  rule: 'swap',
  seat: 'first', // your seat: first or second
  mode: 'training', // training | rated | arena
  clock: '180+7', // seconds+increment, or '' for no clock (turn-based)
  confirm: false, // ask to confirm each move, as BGA can
  recolour: 'players', // after a swap: trade the players' colours, or the discs'
  youName: 'You',
  botName: 'PracticeBot',
  tableId: '',
  botDelayMs: 300,
};

function parseSize(size) {
  const m = /^(\d+)x(\d+)$/.exec(String(size));
  if (!m || !SIZES.includes(size))
    throw new Error(`unknown board size ${size}`);
  return { rows: Number(m[1]), cols: Number(m[2]) };
}

function parseClock(text) {
  const m = /^(\d+)(?:\+(\d+))?$/.exec(String(text || '').trim());
  return m ? { base: Number(m[1]), inc: Number(m[2] || 0) } : null;
}

/** m:ss, as BGA shows a real-time clock. */
export function formatClock(ms) {
  const s = Math.max(0, Math.floor(ms / 1000));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
}

/** Discs a rule puts down before the second player's colour decision. */
function decisionPly(rule) {
  return rule === 'pie' ? 1 : rule === 'swap' ? 3 : 0;
}

/**
 * Build a practice table inside `root`.
 *
 * options: see DEFAULTS.
 * hooks:
 *   opponent(game) -> Promise<action>: the other seat's move, one of
 *     game.legal ('1'..'N', or 'swap'/'keep' at the decision). game has
 *     {size, rule, actions (engine notation), legal, decision, clock
 *     ("seconds+increment" for the bot, or null)}. Answering 'keep' at the
 *     decision is followed by a second call for the disc.
 *   onChange(info): after every change, for the page around the table.
 *
 * Returns {game (a read-only view), destroy(), drop(col), swap(), confirm()}.
 */
export function createPracticeTable(root, options = {}, hooks = {}) {
  const o = { ...DEFAULTS, ...options };
  const { rows, cols } = parseSize(o.size);
  if (!RULES.includes(o.rule)) throw new Error(`unknown rule ${o.rule}`);
  if (!MODES[o.mode]) throw new Error(`unknown table type ${o.mode}`);
  const clock = parseClock(o.clock);
  const dp = decisionPly(o.rule);
  const me = YOU_ID;
  const bot = BOT_ID;
  const seatId = {
    first: o.seat === 'second' ? bot : me,
    second: o.seat === 'second' ? me : bot,
  };
  const tableId =
    o.tableId || `practice-${Date.now().toString(36)}-${randomInt(1e6)}`;

  // The game, in the engine's terms. R moved first; colours on the board are
  // BGA hex colours, worked out from R/Y, the swap and the recolour style.
  const g = {
    actions: [],
    heights: Array(cols).fill(0),
    cells: Array.from({ length: cols }, () => []), // 'R' | 'Y', bottom up
    plies: 0,
    swapped: null, // null until decided (or forever under no rule)
    outcome: null, // {winner: 'first'|'second'|null, reason}
    pending: null, // a disc of yours waiting for Confirm
    last: null, // {col, row} of the last disc, row from 0 at the bottom
    win: null,
  };

  // ---------- rules ----------

  const sideToMove = () => (g.plies % 2 === 0 ? 'R' : 'Y');
  const seatOf = (color) => {
    const base = color === 'R' ? 'first' : 'second';
    return g.swapped === true ? (base === 'first' ? 'second' : 'first') : base;
  };
  const colorOf = (seat) => (seatOf('R') === seat ? 'R' : 'Y');
  const decisionPending = () =>
    dp > 0 && g.swapped === null && g.plies === dp && !g.outcome;
  function seatToAct() {
    if (decisionPending()) return 'second';
    if (g.plies < dp) return 'first';
    return seatOf(sideToMove());
  }
  function legal() {
    if (g.outcome) return [];
    const drops = [];
    for (let c = 0; c < cols; c++)
      if (g.heights[c] < rows) drops.push(String(c + 1));
    return decisionPending() ? ['swap', 'keep', ...drops] : drops;
  }
  /** BGA hex for an engine colour, after any swap. */
  function hex(color) {
    const flip = o.recolour === 'discs' && g.swapped === true;
    return (color === 'R') !== flip ? RED : YELLOW;
  }
  const otherSeat = (s) => (s === 'first' ? 'second' : 'first');
  const idOf = (seat) => seatId[seat];
  const seatOfId = (id) => (seatId.first === id ? 'first' : 'second');

  function fourAt(col, row) {
    const c = g.cells[col][row];
    const at = (x, y) =>
      x >= 0 && x < cols && y >= 0 && y < rows && g.cells[x][y] === c;
    for (const [dx, dy] of [
      [1, 0],
      [0, 1],
      [1, 1],
      [1, -1],
    ]) {
      const line = [[col, row]];
      for (let k = 1; at(col + dx * k, row + dy * k); k++)
        line.push([col + dx * k, row + dy * k]);
      for (let k = 1; at(col - dx * k, row - dy * k); k++)
        line.push([col - dx * k, row - dy * k]);
      if (line.length >= 4) return line;
    }
    return null;
  }

  // ---------- BGA's globals ----------

  const players = {};
  for (const seat of ['first', 'second']) {
    const id = idOf(seat);
    players[id] = {
      id,
      name: id === me ? o.youName : o.botName,
      color: seat === 'first' ? RED : YELLOW,
      player_no: seat === 'first' ? 1 : 2,
    };
  }
  const state = { name: 'playerTurn', active_player: idOf('first'), args: {} };
  const opt = (id, name, value, valueLabel) => ({
    id,
    name,
    value,
    valueLabel,
  });
  const speedLabel = clock
    ? `Real-time • Practice (+<span class="reftime_format">${clock.inc}</span> per turn)`
    : 'Turn-based • Practice (no clock)';
  const previous = {
    gameui: window.gameui,
    bgaGameData: window.bgaGameData,
    archive: window.g_archive_mode,
  };
  window.gameui = {
    game_name: 'connectfour',
    table_id: tableId,
    player_id: Number(me),
    isSpectator: false,
    practiceBoard: true,
    gamedatas: { players, gamestate: state, tableOptions: null },
    isCurrentPlayerActive: () =>
      state.active_player === me && state.name !== 'gameEnd',
  };
  window.g_archive_mode = false;
  window.bgaGameData = {
    tableId,
    gamename: 'connectfour',
    isArchiveMode: false,
    isSpectator: false,
    isRealTime: !!clock,
    practiceBoard: true,
    tableOptions: {
      100: opt(100, 'Board size', o.size.replace('x', ''), o.size),
      101: opt(101, 'Opening rule', o.rule, RULE_LABELS[o.rule]),
      200: opt(200, 'Game speed', clock ? 'realtime' : 'turnbased', speedLabel),
      201: opt(201, 'Game mode', o.mode, MODES[o.mode]),
    },
  };

  // ---------- the page ----------

  const el = (tag, attrs = {}, text) => {
    const e = document.createElement(tag);
    for (const [k, v] of Object.entries(attrs)) {
      if (k === 'class') e.className = v;
      else e.setAttribute(k, v);
    }
    if (text != null) e.textContent = text;
    return e;
  };
  root.replaceChildren();
  const wrap = el('div', {
    class: 'c4p-table',
    'data-size': o.size,
    style: `--c4p-cols: ${cols}; --c4p-rows: ${rows}`,
  });
  const titleBar = el('div', { id: 'pagemaintitlediv', class: 'c4p-title' });
  const title = el('span', { id: 'pagemaintitletext', role: 'status' });
  titleBar.append(title);
  const actions = el('div', { id: 'generalactions', class: 'c4p-actions' });
  titleBar.append(actions);

  const panels = el('div', { class: 'c4p-players' });
  const panel = {};
  const clockEl = {};
  for (const seat of ['first', 'second']) {
    const id = idOf(seat);
    const p = el('div', {
      id: `player_board_${id}`,
      class: 'c4p-player',
      'data-seat': seat,
    });
    const dot = el('span', { class: 'c4p-dot', 'aria-hidden': 'true' });
    const name = el('span', { id: `player_name_${id}`, class: 'c4p-name' });
    name.textContent = players[id].name;
    const role = el(
      'span',
      { class: 'c4p-role' },
      id === me ? '(you)' : '(opponent)'
    );
    p.append(dot, name, role);
    if (clock) {
      const t = el('span', {
        id: `timeToThink_${id}`,
        class: 'timeToThink c4p-clock',
      });
      t.textContent = formatClock(clock.base * 1000);
      clockEl[id] = t;
      p.append(t);
    }
    panel[id] = p;
    panels.append(p);
  }

  const board = el('div', {
    id: 'board',
    class: `c4p-board board${rows}${cols}`,
    role: 'grid',
    'aria-label': `Practice board, ${rows} rows by ${cols} columns`,
  });
  const squares = [];
  for (let y = 1; y <= rows; y++) {
    for (let x = 1; x <= cols; x++) {
      const sq = el('div', {
        id: `square_${x}_${y}`,
        class: 'square c4p-square',
        role: 'gridcell',
        'data-col': String(x),
        'aria-label': `Column ${x}`,
      });
      sq.addEventListener('click', () => api.drop(x));
      squares.push(sq);
      board.append(sq);
    }
  }
  wrap.append(titleBar, panels, board);
  root.append(wrap);

  const square = (x, y) => document.getElementById(`square_${x}_${y}`);

  function addButton(id, text, fn) {
    const a = el('a', { id, class: 'bgabutton c4p-button', href: '#' }, text);
    a.addEventListener('click', (e) => {
      e.preventDefault();
      fn();
    });
    actions.append(a);
  }

  // ---------- clocks ----------

  const left = {};
  if (clock) for (const id of [me, bot]) left[id] = clock.base * 1000;
  let ticking = null; // {id, since}
  let tickTimer = null;

  function stopClock() {
    if (!ticking) return;
    left[ticking.id] -= Date.now() - ticking.since;
    ticking = null;
  }
  function startClock(id) {
    if (!clock || g.outcome) return;
    stopClock();
    ticking = { id, since: Date.now() };
  }
  function remaining(id) {
    if (!clock) return null;
    let ms = left[id];
    if (ticking && ticking.id === id) ms -= Date.now() - ticking.since;
    return ms;
  }
  function drawClocks() {
    if (!clock) return;
    for (const id of [me, bot]) {
      const text = formatClock(remaining(id));
      if (clockEl[id].textContent !== text) clockEl[id].textContent = text;
    }
    if (ticking && remaining(ticking.id) <= 0) {
      const id = ticking.id;
      stopClock();
      left[id] = 0;
      clockEl[id].textContent = formatClock(0);
      finish({ winner: otherSeat(seatOfId(id)), reason: 'time' });
    }
  }
  if (clock) tickTimer = setInterval(drawClocks, 200);

  // ---------- moves ----------

  let turn = 0; // bumps on every state change, so stale bot replies are dropped
  let destroyed = false;

  function put(col) {
    const color = sideToMove();
    const row = g.heights[col];
    g.heights[col]++;
    g.cells[col][row] = color;
    g.plies++;
    g.last = { col, row };
    for (const e of board.querySelectorAll('.lastMove'))
      e.classList.remove('lastMove');
    const sq = square(col + 1, rows - row);
    const disc = el('div', {
      id: `disc_${g.plies}`,
      class: `disc disccolor_${hex(color)} c4p-drop`,
    });
    sq.append(disc);
    sq.classList.add('lastMove');
    const four = fourAt(col, row);
    if (four) g.win = four;
    return { col, row };
  }

  /** Apply an action for a seat. Returns false when it isn't legal. */
  function apply(seat, action) {
    if (g.outcome || seat !== seatToAct()) return false;
    const ok = legal();
    if (!ok.includes(action)) return false;
    if (action === 'swap') {
      g.swapped = true;
      g.actions.push('swap');
      if (o.recolour === 'players') {
        for (const p of Object.values(players))
          p.color = p.color === RED ? YELLOW : RED;
      } else {
        for (const d of board.querySelectorAll('.disc')) {
          d.className = d.className.replace(/disccolor_(\w{6})/, (m, c) =>
            c === RED ? `disccolor_${YELLOW}` : `disccolor_${RED}`
          );
        }
      }
      if (clock) left[idOf(seat)] += clock.inc * 1000;
      return true;
    }
    if (action === 'keep') {
      g.swapped = false;
      g.actions.push('keep');
      return true;
    }
    if (decisionPending()) {
      // Dropping a disc at the decision keeps the colours, as on BGA.
      g.swapped = false;
      g.actions.push('keep');
    }
    put(Number(action) - 1);
    g.actions.push(action);
    if (clock) left[idOf(seat)] += clock.inc * 1000;
    return true;
  }

  function finish(outcome) {
    g.outcome = outcome;
    stopClock();
    setState('gameEnd', state.active_player);
  }

  function afterMove() {
    if (g.win) {
      const winner = seatOf(g.cells[g.last.col][g.last.row]);
      for (const [x, y] of g.win)
        square(x + 1, rows - y).classList.add('c4p-win');
      return finish({ winner, reason: 'four' });
    }
    if (g.plies === rows * cols)
      return finish({ winner: null, reason: 'full' });
    const seat = seatToAct();
    setState(decisionPending() ? 'playerTurnOrSwap' : 'playerTurn', idOf(seat));
  }

  function setState(name, active) {
    turn++;
    state.name = name;
    state.active_player = active;
    actions.replaceChildren();
    const who = players[active].name;
    const yours = active === me;
    if (name === 'gameEnd') {
      const oc = g.outcome;
      title.textContent = !oc.winner
        ? 'End of game: a draw, the board is full'
        : `End of game: ${players[idOf(oc.winner)].name} ${
            idOf(oc.winner) === me ? 'win' : 'wins'
          }${oc.reason === 'time' ? ' on time' : ''}`;
    } else if (name === 'playerTurnOrSwap') {
      title.textContent = yours
        ? 'You must swap colours or choose a column'
        : `${who} must swap colours or choose a column`;
      if (yours) addButton('button_swap', 'Swap colours', () => api.swap());
    } else if (name === 'confirmMove') {
      title.textContent = 'Please confirm your move';
      addButton('button_confirm', 'Confirm', () => api.confirm());
    } else {
      title.textContent = yours
        ? 'You must choose a column'
        : `${who} must choose a column`;
    }
    for (const [id, p] of Object.entries(panel)) {
      p.classList.toggle('c4p-active', name !== 'gameEnd' && id === active);
      p.style.setProperty(
        '--c4p-dot',
        players[id].color === RED ? 'var(--c4-red)' : 'var(--c4-yellow)'
      );
    }
    wrap.classList.toggle(
      'c4p-yourturn',
      yours && (name === 'playerTurn' || name === 'playerTurnOrSwap')
    );
    if (name !== 'gameEnd') startClock(active);
    drawClocks();
    changed();
    const t = turn;
    if (name !== 'gameEnd' && active === bot)
      setTimeout(() => t === turn && !destroyed && botMove(t), o.botDelayMs);
  }

  async function botMove(t) {
    const seat = seatOfId(bot);
    for (let tries = 0; tries < 2; tries++) {
      if (t !== turn || destroyed || g.outcome) return;
      const view = gameView();
      view.clock = clock
        ? `${Math.max(0, Math.floor(remaining(bot) / 1000))}+${clock.inc}`
        : null;
      let action;
      try {
        action = hooks.opponent
          ? await hooks.opponent(view)
          : randomPick(view.legal.filter((a) => a !== 'keep'));
      } catch (err) {
        if (t !== turn || destroyed) return;
        // Fall back to a random move rather than stall the game.
        action = randomPick(view.legal.filter((a) => a !== 'keep'));
        changed({ botError: String(err?.message || err) });
      }
      if (t !== turn || destroyed || g.outcome) return;
      if (!apply(seat, String(action))) {
        action = randomPick(legal().filter((a) => a !== 'keep'));
        apply(seat, action);
      }
      if (action === 'keep' && !g.outcome) {
        // Keeping colours: now the disc.
        changed();
        continue;
      }
      return afterMove();
    }
  }

  function gameView() {
    return {
      size: o.size,
      rule: o.rule,
      rows,
      cols,
      actions: [...g.actions],
      legal: legal(),
      decision: decisionPending(),
      seatToAct: g.outcome ? null : seatToAct(),
    };
  }

  function changed(extra) {
    if (!hooks.onChange || destroyed) return;
    hooks.onChange({
      ...gameView(),
      tableId,
      stateName: state.name,
      activeName: players[state.active_player].name,
      yourTurn:
        state.active_player === me &&
        (state.name === 'playerTurn' || state.name === 'playerTurnOrSwap'),
      outcome: g.outcome && {
        ...g.outcome,
        you:
          g.outcome.winner == null
            ? 'draw'
            : idOf(g.outcome.winner) === me
              ? 'won'
              : 'lost',
      },
      yourColor: players[me].color === RED ? 'red' : 'yellow',
      ...extra,
    });
  }

  // ---------- what you can do ----------

  const api = {
    get game() {
      return {
        ...gameView(),
        stateName: state.name,
        outcome: g.outcome,
        tableId,
      };
    },
    /** Drop a disc in column x (from 1), as a click on the board does. */
    drop(x) {
      if (state.active_player !== me) return false;
      if (state.name !== 'playerTurn' && state.name !== 'playerTurnOrSwap')
        return false;
      const seat = seatOfId(me);
      const col = Number(x);
      if (!apply(seat, String(col))) return false;
      if (o.confirm && !g.win) {
        g.pending = { col };
        stopClock();
        setState('confirmMove', me);
        return true;
      }
      afterMove();
      return true;
    },
    swap() {
      if (state.name !== 'playerTurnOrSwap' || state.active_player !== me)
        return false;
      if (!apply(seatOfId(me), 'swap')) return false;
      afterMove();
      return true;
    },
    confirm() {
      if (state.name !== 'confirmMove') return false;
      g.pending = null;
      afterMove();
      return true;
    },
    destroy() {
      destroyed = true;
      turn++;
      clearInterval(tickTimer);
      root.replaceChildren();
      if (window.gameui && window.gameui.table_id === tableId) {
        window.gameui = previous.gameui;
        window.bgaGameData = previous.bgaGameData;
        window.g_archive_mode = previous.archive;
      }
    },
  };

  setState(
    decisionPending() ? 'playerTurnOrSwap' : 'playerTurn',
    idOf(seatToAct())
  );
  return api;
}

function randomInt(n) {
  return Math.floor(Math.random() * n);
}

export function randomPick(list) {
  return list[randomInt(list.length)];
}
