// Reading a Board Game Arena (BGA) Connect Four table, with no DOM access:
// the content script gathers raw facts from the page and this file turns them
// into a position the engine understands, or explains why it can't.
//
// It is a plain script, not a module: Chrome loads it into the content
// script's world before content.js, and the Node tests import it for its
// side effect. Everything is on globalThis.C4BGA.
//
// What BGA's page gives (read from a public replay, December 2026):
// - squares #square_X_Y, X the column from 1, Y the row from 1 at the TOP;
// - a disc is a div.disc.disccolor_RRGGBB inside its square (ff0000 red,
//   ffff00 yellow); the last disc's square has the class lastMove;
// - table option 100 is the board size ("6x7", rows x columns), 101 the
//   opening rule ("None", ...), 200 the game speed, 201 the game mode
//   ("Normal mode", "Training mode", "Arena mode");
// - game states playerTurn, confirmMove, playerTurnOrSwap (the pie or swap
//   decision: swap colours, or keep them by playing a disc) and gameEnd;
// - #timeToThink_<player id> shows a player's clock, m:ss.
(function (root) {
  'use strict';

  /** Engine colours: R moved first, Y second (the engine's own notation). */
  const R = 'R';
  const Y = 'Y';

  /**
   * Parse BGA's opening rule label into the engine's name, or null.
   * BGA labels: "None", and names with "pie" or "swap" in them.
   */
  function parseRule(label) {
    const s = String(label || '').toLowerCase();
    if (!s) return null;
    if (/\bswap\b/.test(s)) return 'swap';
    if (/\bpie\b/.test(s)) return 'pie';
    if (/\bnone\b|no opening|standard|normal/.test(s)) return 'none';
    return null;
  }

  /** "6x7" (rows x columns) -> {rows, cols}, or null. */
  function parseSize(label) {
    const m = /(\d+)\s*[x×]\s*(\d+)/i.exec(String(label || ''));
    return m ? { rows: Number(m[1]), cols: Number(m[2]) } : null;
  }

  /**
   * The game mode decides whether the helper may run at all: unrated
   * (training) games, and rated or Arena games against approved opponents
   * only (see approvedOpponents). Returns 'training', 'rated', 'arena' or 'unknown'.
   */
  function parseGameMode(label) {
    const s = String(label || '').toLowerCase();
    if (!s) return 'unknown';
    if (/arena/.test(s)) return 'arena';
    if (/training|friendly|unranked|not ranked|no ranking/.test(s))
      return 'training';
    if (/normal|ranked|elo/.test(s)) return 'rated';
    return 'unknown';
  }

  /**
   * A BGA username made comparable: HTML entities decoded (BGA's game data
   * can carry a name escaped), invisible characters dropped, trimmed, inner
   * spaces collapsed (non-breaking ones too), a leading @ dropped, lower
   * case. BGA names are matched without regard to case.
   */
  function normalizeName(name) {
    return String(name || '')
      .replace(/&nbsp;/gi, ' ')
      .replace(/&#(\d+);/g, (_, n) => String.fromCodePoint(Number(n)))
      .replace(/&#x([0-9a-f]+);/gi, (_, n) =>
        String.fromCodePoint(parseInt(n, 16))
      )
      .replace(/&quot;/gi, '"')
      .replace(/&lt;/gi, '<')
      .replace(/&gt;/gi, '>')
      .replace(/&amp;/gi, '&')
      .replace(/[\u200b-\u200d\u2060\ufeff]/g, '')
      .normalize('NFC')
      .trim()
      .replace(/^@+/, '')
      .replace(/\s+/g, ' ')
      .toLowerCase();
  }

  /**
   * The options page's "approved opponents for rated games" text, one BGA
   * username per line, as a list of normalized names with blanks and repeats
   * dropped. Also takes an array (one name per entry).
   */
  function parseApproved(text) {
    const lines = Array.isArray(text)
      ? text
      : String(text || '').split(/\r?\n/);
    const out = [];
    for (const line of lines) {
      const n = normalizeName(line);
      if (n && !out.includes(n)) out.push(n);
    }
    return out;
  }

  /**
   * Whether every opponent at a table is on the approved list, for rated
   * games. players: {id: {name}}, as page.js reads them; playerId: yours.
   * Returns {ok, opponents (their names as BGA shows them), unlisted}.
   * Not ok when the list is empty, when there is no opponent, or when an
   * opponent's name can't be read: when in doubt, the helper stays off.
   */
  function approvedOpponents(players, playerId, approved) {
    const list = parseApproved(approved);
    const opponents = [];
    const unlisted = [];
    let unreadable = false;
    for (const [id, p] of Object.entries(players || {})) {
      if (String(id) === String(playerId)) continue;
      const shown = String((p && p.name) || '').trim();
      if (!normalizeName(shown)) {
        unreadable = true;
        continue;
      }
      opponents.push(shown);
      if (!list.includes(normalizeName(shown))) unlisted.push(shown);
    }
    const ok =
      list.length > 0 &&
      opponents.length > 0 &&
      !unreadable &&
      unlisted.length === 0;
    return { ok, opponents, unlisted };
  }

  /**
   * Whether Auto (the helper playing its own moves) may be picked at a
   * table, from the content script's gate for it: at Training tables, and
   * at Arena tables where every opponent is on the approved list (the gate
   * says so with arena and approved). Never in replays, at other rated
   * tables, or at a table the helper is off at.
   */
  function autoPlayAllowed(gate) {
    if (!gate || !gate.ok || gate.analysis) return false;
    if (!gate.rated) return true;
    return !!(gate.arena && gate.approved);
  }

  /**
   * Whether two lists of opponents' names are the same people, in any order
   * and whatever the case or spacing. Auto at an Arena table is for the
   * opponents it was picked against: a different name, even an approved
   * one, takes a new pick.
   */
  function sameOpponents(a, b) {
    const norm = (list) =>
      (Array.isArray(list) ? list : []).map(normalizeName).sort().join('\n');
    if (!Array.isArray(a) || !Array.isArray(b) || !a.length) return false;
    return norm(a) === norm(b);
  }

  /** Below this many seconds on your clock, Auto never pauses. */
  const LOW_CLOCK_SECONDS = 30;

  /**
   * How long Auto still waits before playing a move, in ms. Each move takes
   * at least the fixed pause set in the options (pauseSeconds: 0 for none,
   * 10 at most), counted from when the engine started on it, so only quick
   * moves (book moves, forced blocks) wait. The pause is the same every time,
   * never random, the badge shows it, and there is none when the clock
   * (clockSeconds, null when there is no clock) is below LOW_CLOCK_SECONDS.
   */
  function autoPauseMs(pauseSeconds, thoughtMs, clockSeconds) {
    const pause = Math.min(10, Math.max(0, Number(pauseSeconds) || 0)) * 1000;
    if (!pause) return 0;
    if (clockSeconds != null && clockSeconds < LOW_CLOCK_SECONDS) return 0;
    return Math.max(0, Math.round(pause - Math.max(0, Number(thoughtMs) || 0)));
  }

  /** Seconds from a clock text: "1:21", "12:05", "1:02:03", "-0:05" (0). */
  function parseClock(text) {
    const s = String(text || '').trim();
    const m = /^(-)?(?:(\d+):)?(\d+):(\d{2})$/.exec(s);
    if (!m) return null;
    if (m[1]) return 0;
    const h = m[2] ? Number(m[2]) : 0;
    return h * 3600 + Number(m[3]) * 60 + Number(m[4]);
  }

  /**
   * The time added per move, in seconds, from the game speed label, e.g.
   * 'Real-time • Fast paced (+<span class="reftime_format">7</span> per turn'.
   * BGA writes the number as seconds in the markup and formats it as 0:07 on
   * screen, so both forms are read. Null when there is none.
   */
  function parseIncrement(label) {
    const s = String(label || '');
    const span = /reftime_format[^>]*>\s*([\d:]+)\s*</.exec(s);
    const plain = /\+\s*([\d:]+)\s*(?:per|\/)/.exec(s.replace(/<[^>]*>/g, ''));
    const v = (span && span[1]) || (plain && plain[1]);
    if (!v) return null;
    if (v.includes(':')) return parseClock(v);
    return Number(v);
  }

  /**
   * The engine's command-line clock, "seconds+increment", or null when the
   * page shows no clock (turn-based tables and replays).
   */
  function clockArg(seconds, increment) {
    if (seconds == null || !Number.isFinite(seconds)) return null;
    const inc = Number.isFinite(increment) && increment > 0 ? increment : 0;
    return `${Math.max(0, seconds)}+${inc}`;
  }

  /** Colour hex from a disc's class list ("disc disccolor_ff0000"). */
  function discColor(className) {
    const m = /disccolor_([0-9a-f]{6})/i.exec(String(className || ''));
    return m ? m[1].toLowerCase() : null;
  }

  /**
   * Build a grid from raw squares.
   * squares: [{x, y, color: 'ff0000'|null, last: bool}], x and y from 1, y=1
   * at the top. Returns {rows, cols, cells, last} with cells[col][h] the
   * colour of the disc h rows up from the bottom (h from 0), or an error.
   */
  function gridFromSquares(squares) {
    if (!Array.isArray(squares) || squares.length === 0) {
      return { error: 'no board on the page' };
    }
    let cols = 0;
    let rows = 0;
    for (const s of squares) {
      cols = Math.max(cols, s.x);
      rows = Math.max(rows, s.y);
    }
    if (squares.length !== rows * cols) {
      return {
        error: `the board has ${squares.length} squares, expected ${rows}x${cols}`,
      };
    }
    const at = Array.from({ length: cols }, () => Array(rows).fill(null));
    let last = null;
    for (const s of squares) {
      if (s.x < 1 || s.y < 1) return { error: `odd square ${s.x},${s.y}` };
      at[s.x - 1][s.y - 1] = s.color || null;
      if (s.last && s.color) last = { col: s.x - 1, color: s.color };
    }
    const colors = new Set();
    const cells = [];
    for (let c = 0; c < cols; c++) {
      const stack = [];
      let gap = false;
      // From the bottom row (y = rows) up.
      for (let y = rows; y >= 1; y--) {
        const v = at[c][y - 1];
        if (v) {
          if (gap) return { error: `a disc floats in column ${c + 1}` };
          stack.push(v);
          colors.add(v);
        } else {
          gap = true;
        }
      }
      cells.push(stack);
    }
    if (colors.size > 2)
      return { error: `more than two disc colours: ${[...colors].join(', ')}` };
    return { rows, cols, cells, last };
  }

  /**
   * Turn a grid of BGA colours into the engine's colours, R for whoever
   * moved first. Works whether a pie or swap switch recoloured the discs or
   * swapped the players: only the board counts.
   *
   * - Odd number of discs: the first mover has one more disc, and the other
   *   colour is to move.
   * - Even and not empty: the colour that did not drop the last disc is to
   *   move, and moved first.
   * - Empty: Red moves first.
   *
   * Returns {cells (R/Y), toMove (BGA colour), first (BGA colour), plies} or
   * an error.
   */
  function normalize(grid, hint) {
    const count = {};
    let plies = 0;
    for (const col of grid.cells) {
      for (const v of col) {
        count[v] = (count[v] || 0) + 1;
        plies++;
      }
    }
    const present = Object.keys(count);
    const other = (c) => {
      const known = present.filter((p) => p !== c);
      if (known.length) return known[0];
      return (
        (hint && hint.colors && hint.colors.find((p) => p !== c)) ||
        (c === 'ff0000' ? 'ffff00' : 'ff0000')
      );
    };
    let first;
    if (plies === 0) {
      first = (hint && hint.firstColor) || 'ff0000';
    } else if (plies % 2 === 1) {
      if (present.length === 1) first = present[0];
      else
        first = count[present[0]] > count[present[1]] ? present[0] : present[1];
      const second = other(first);
      if ((count[first] || 0) !== (count[second] || 0) + 1) {
        return {
          error: `disc counts don't add up (${count[first] || 0} and ${count[second] || 0})`,
        };
      }
    } else {
      if (present.length !== 2 || count[present[0]] !== count[present[1]]) {
        return { error: "disc counts don't add up" };
      }
      if (!grid.last)
        return { error: 'the last move is not marked on the board' };
      first = other(grid.last.color);
    }
    const second = other(first);
    const cells = grid.cells.map((col) =>
      col.map((v) => (v === first ? R : Y))
    );
    const toMove = plies % 2 === 0 ? first : second;
    return { cells, first, second, toMove, plies };
  }

  /**
   * A sequence of drops (columns from 0) that reaches the given engine
   * position, Red first, alternating, each disc on top of its column.
   * Found by taking discs off the top, last mover first, with a search when
   * the order is ambiguous. Prefers to take the marked last disc off first.
   * Returns an array, or null when no order exists (a misread board).
   */
  function dropOrder(cells, lastCol) {
    const heights = cells.map((c) => c.length);
    const total = heights.reduce((a, b) => a + b, 0);
    const seen = new Set();
    const out = [];
    function solve(n) {
      if (n === 0) return true;
      const key = heights.join(',');
      if (seen.has(key)) return false;
      const color = n % 2 === 1 ? R : Y; // the n-th disc (from 1) was R if odd
      const order = [];
      if (n === total && lastCol != null) order.push(lastCol);
      for (let c = 0; c < cells.length; c++)
        if (!order.includes(c)) order.push(c);
      for (const c of order) {
        const h = heights[c];
        if (h > 0 && cells[c][h - 1] === color) {
          heights[c]--;
          out.push(c);
          if (solve(n - 1)) return true;
          out.pop();
          heights[c]++;
        }
      }
      seen.add(key);
      return false;
    }
    if (!solve(total)) return null;
    return out.reverse();
  }

  /** How many discs the opening rule puts down before the decision. */
  function decisionPly(rule) {
    return rule === 'pie' ? 1 : rule === 'swap' ? 3 : null;
  }

  /**
   * Everything the engine needs, from what the content script read.
   *
   * read: {
   *   squares, stateName, rule, sizeLabel,
   *   hint: {firstColor, colors} (optional)
   * }
   * Returns {size, rule, actions (engine words), plies, toMove, first,
   * decision (bool), cells} or {error}.
   */
  function position(read) {
    const grid = gridFromSquares(read.squares);
    if (grid.error) return grid;
    const label = parseSize(read.sizeLabel);
    if (
      label &&
      !(
        (label.rows === grid.rows && label.cols === grid.cols) ||
        (label.rows === grid.cols && label.cols === grid.rows)
      )
    ) {
      return {
        error: `the table says ${read.sizeLabel} but the board is ${grid.rows}x${grid.cols}`,
      };
    }
    const rule = read.rule;
    if (!rule) return { error: 'unknown opening rule' };
    const norm = normalize(grid, read.hint);
    if (norm.error) return norm;
    const lastCol = grid.last ? grid.last.col : null;
    const drops = dropOrder(norm.cells, lastCol);
    if (!drops) return { error: 'no order of moves reaches this board' };
    const dp = decisionPly(rule);
    const decision = read.stateName === 'playerTurnOrSwap';
    if (decision && dp !== null && norm.plies !== dp) {
      return {
        error: `BGA asks for the ${rule} decision after ${norm.plies} discs; the engine expects it after ${dp}`,
      };
    }
    if (decision && dp === null) {
      return {
        error:
          'BGA asks for a colour switch, but the opening rule reads as none',
      };
    }
    const actions = drops.map((c) => String(c + 1));
    if (dp !== null && norm.plies >= dp && !decision) {
      // The decision is behind us. Exactly dp discs and no decision pending
      // means the second player switched without dropping; more means it
      // went one way or the other, which the engine's search doesn't need.
      actions.splice(dp, 0, norm.plies === dp ? 'swap' : 'keep');
    }
    return {
      size: `${grid.rows}x${grid.cols}`,
      rows: grid.rows,
      cols: grid.cols,
      rule,
      actions,
      plies: norm.plies,
      toMove: norm.toMove,
      first: norm.first,
      second: norm.second,
      decision,
      cells: norm.cells,
      heights: norm.cells.map((c) => c.length),
    };
  }

  /** A key for a position and whose turn it is, to skip repeat searches. */
  function positionKey(pos) {
    return `${pos.size}|${pos.rule}|${pos.actions.join(' ')}|${pos.decision ? 'd' : ''}`;
  }

  /**
   * The square to click for a drop in column `col` (from 0): the lowest
   * empty one, as {x, y} in BGA's numbering, or null when the column is full.
   */
  function landingSquare(pos, col) {
    const h = pos.heights[col];
    if (h == null || h >= pos.rows) return null;
    return { x: col + 1, y: pos.rows - h };
  }

  /** Human words for an engine evaluation from the engine's JSON answer. */
  function describe(result) {
    if (!result) return '';
    if (result.source === 'book')
      return result.note ? `book: ${result.note}` : 'opening book';
    const parts = [];
    if (result.scoreText) parts.push(result.scoreText);
    if (result.depth) parts.push(`depth ${result.depth}`);
    if (result.ms != null) parts.push(`${(result.ms / 1000).toFixed(1)} s`);
    return parts.join(' · ');
  }

  const api = {
    parseRule,
    parseSize,
    parseGameMode,
    normalizeName,
    parseApproved,
    approvedOpponents,
    autoPlayAllowed,
    sameOpponents,
    autoPauseMs,
    LOW_CLOCK_SECONDS,
    parseClock,
    parseIncrement,
    clockArg,
    discColor,
    gridFromSquares,
    normalize,
    dropOrder,
    decisionPly,
    position,
    positionKey,
    landingSquare,
    describe,
  };
  root.C4BGA = api;
})(globalThis);
