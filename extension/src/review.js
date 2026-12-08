// The post-game review: which moves of a finished game were mistakes, and
// what the engine would have played instead. No DOM access: the content
// script finds the game's moves on the page and asks the engine, this file
// does the rest. Like bga.js it is a plain script; everything is on
// globalThis.C4Review.
//
// How a move is judged. For each move the engine searches the position
// before it (its best move) and the positions after the move played and
// after its best move, all for the same time. Each side's winning chances
// after a move come from those searches: 1, 1/2 or 0 when the result is
// proven (a forced win, draw or loss), otherwise sigmoid(k * score) on the
// engine's own fitted scale. The move's cost is the chances it gave away
// against the best move:
//
//   cost < 5%    good (or best, when it is the engine's move)
//   5% to 10%    inaccuracy
//   10% to 20%   mistake
//   20% or more  blunder, and so is any move that turns a proven win into a
//                draw or loss, or a proven draw into a loss.
//
// Comparing two moves searched from the same position, rather than the
// score before a move with the score after it, keeps the search's odd/even
// depth swing out of the cost.
(function (root) {
  'use strict';

  const R = 'R';
  const Y = 'Y';
  const THRESHOLDS = { inaccuracy: 0.05, mistake: 0.1, blunder: 0.2 };
  const GRADES = ['best', 'good', 'inaccuracy', 'mistake', 'blunder'];
  const RANK = { loss: 0, draw: 1, win: 2 };

  /** The other side's result: a win for one is a loss for the other. */
  function flip(result) {
    return result === 'win' ? 'loss' : result === 'loss' ? 'win' : result;
  }

  /** How many opening discs the first player places before the decision. */
  function openingDiscs(rule) {
    return rule === 'pie' ? 1 : rule === 'swap' ? 3 : 0;
  }

  /**
   * Replay drops (columns from 1) on an empty board, Red first. Returns
   * {cells (R/Y per column, bottom up), winner (R, Y or null), full} or null
   * when a drop is off the board, into a full column, or after a four.
   */
  function replay(rows, cols, drops) {
    const cells = Array.from({ length: cols }, () => []);
    let winner = null;
    for (let i = 0; i < drops.length; i++) {
      const c = Number(drops[i]) - 1;
      if (winner || !Number.isInteger(c) || c < 0 || c >= cols) return null;
      if (cells[c].length >= rows) return null;
      const color = i % 2 === 0 ? R : Y;
      cells[c].push(color);
      if (fourAt(cells, cols, c, cells[c].length - 1, color)) winner = color;
    }
    const full = cells.every((col) => col.length === rows);
    return { cells, winner, full };
  }

  function fourAt(cells, cols, c, h, color) {
    const at = (x, y) => x >= 0 && x < cols && cells[x][y] === color;
    for (const [dx, dy] of [
      [1, 0],
      [0, 1],
      [1, 1],
      [1, -1],
    ]) {
      let n = 1;
      for (let k = 1; at(c + dx * k, h + dy * k); k++) n++;
      for (let k = 1; at(c - dx * k, h - dy * k); k++) n++;
      if (n >= 4) return true;
    }
    return false;
  }

  /** The winner on a board of R/Y columns (bottom up): R, Y or null. */
  function winnerOf(cells, rows) {
    const cols = cells.length;
    for (let c = 0; c < cols; c++) {
      for (let h = 0; h < cells[c].length && h < rows; h++) {
        if (fourAt(cells, cols, c, h, cells[c][h])) return cells[c][h];
      }
    }
    return null;
  }

  function sameCells(a, b) {
    if (!a || !b || a.length !== b.length) return false;
    for (let c = 0; c < a.length; c++) {
      if (a[c].length !== b[c].length) return false;
      for (let h = 0; h < a[c].length; h++)
        if (a[c][h] !== b[c][h]) return false;
    }
    return true;
  }

  /**
   * Whether the game on the board is over: BGA says so (its gameEnd state),
   * or the board has a four or is full. A review never starts otherwise.
   * pos: from C4BGA.position.
   */
  function gameOver(pos, stateName) {
    if (!pos || pos.error) return false;
    if (stateName === 'gameEnd') return true;
    if (winnerOf(pos.cells, pos.rows)) return true;
    return pos.heights.every((h) => h >= pos.rows);
  }

  /**
   * Pick the game's moves. candidates: [{source, drops, swapped}] in order of
   * trust (the page's game log, the moves watched live). The first whose
   * drops rebuild exactly the board on the page wins. Failing all of them,
   * the order is worked out from the board itself (C4BGA.position's order),
   * which reaches the same board but may not be the order played: such a
   * review says so. Returns {source, drops, swapped, exact}.
   */
  function pickMoves(pos, candidates) {
    for (const cand of candidates || []) {
      if (!cand || !Array.isArray(cand.drops)) continue;
      const r = replay(pos.rows, pos.cols, cand.drops);
      if (r && sameCells(r.cells, pos.cells)) {
        return {
          source: cand.source,
          drops: cand.drops.map(Number),
          swapped: cand.swapped == null ? null : !!cand.swapped,
          exact: true,
        };
      }
    }
    const drops = pos.actions.filter((a) => /^\d+$/.test(a)).map(Number);
    const dp = openingDiscs(pos.rule);
    // With exactly the opening discs down and the game over, the second
    // player switched (keeping means dropping a disc).
    const swapped = dp > 0 && drops.length === dp ? true : null;
    return { source: 'board', drops, swapped, exact: false };
  }

  /**
   * The moves the page's game log lists, from page.js's snapshot (BGA's
   * notifications: playDisc with a column, swapPieces) or from the log
   * panel's text, newest first ("... plays a disc in column 4"). Returns
   * {drops, swapped} or null.
   */
  function movesFromLogText(lines) {
    if (!Array.isArray(lines) || !lines.length) return null;
    const drops = [];
    let swapped = false;
    for (const line of [...lines].reverse()) {
      const s = String(line || '');
      const m = /\bcolumn\s+(\d+)/i.exec(s);
      if (m) drops.push(Number(m[1]));
      else if (/\bswap/i.test(s)) swapped = true;
    }
    return drops.length ? { drops, swapped } : null;
  }

  /**
   * Follow the board as the game is played, so the review knows the real
   * order of the discs. Called with every position read from the page; one
   * new disc at a time extends the list, anything else (the page opened
   * mid-game, a disc taken back) marks it incomplete.
   * track: {drops, heights, ok, atDecision, swapped} (start with newTrack()).
   */
  function newTrack() {
    return {
      drops: [],
      heights: null,
      ok: true,
      atDecision: null,
      swapped: null,
    };
  }

  function trackStep(track, pos, stateName) {
    if (!track.ok || !pos || pos.error) return track;
    const n = track.drops.length;
    const heights = pos.heights;
    if (!track.heights) {
      if (pos.plies !== 0) {
        track.ok = false; // opened after the first disc
        return track;
      }
      track.heights = heights.slice();
    }
    const dp = openingDiscs(pos.rule);
    if (pos.plies === n + 1) {
      const changed = [];
      for (let c = 0; c < heights.length; c++)
        if (heights[c] !== track.heights[c]) changed.push(c);
      if (
        changed.length !== 1 ||
        heights[changed[0]] !== track.heights[changed[0]] + 1
      ) {
        track.ok = false;
        return track;
      }
      if (dp > 0 && n === dp && track.swapped == null) {
        // The disc after the decision: dropped while BGA was still asking
        // for it means keep; a switch first ends the decision without one.
        if (track.atDecision === 'playerTurnOrSwap') track.swapped = false;
      }
      track.drops.push(changed[0] + 1);
      track.heights = heights.slice();
    } else if (pos.plies !== n) {
      track.ok = false;
      return track;
    }
    if (dp > 0 && pos.plies === dp && track.swapped == null) {
      if (stateName === 'playerTurnOrSwap') track.atDecision = stateName;
      else if (track.atDecision === 'playerTurnOrSwap' && stateName)
        track.swapped = true; // the decision ended with no new disc
    }
    const r = replay(pos.rows, pos.cols, track.drops);
    if (!r || !sameCells(r.cells, pos.cells)) track.ok = false;
    return track;
  }

  /** Grade a move from the chances after the best and the played move. */
  function grade({
    played,
    best,
    bestWin,
    playedWin,
    bestResult,
    playedResult,
  }) {
    const loss = Math.max(0, bestWin - playedWin);
    if (played === best) return { grade: 'best', loss: 0, reason: '' };
    if (bestResult && playedResult && RANK[playedResult] < RANK[bestResult]) {
      const reason =
        bestResult === 'win'
          ? playedResult === 'draw'
            ? 'turned a forced win into a draw'
            : 'threw away a forced win'
          : 'turned a draw into a loss';
      return { grade: 'blunder', loss: Math.max(loss, 0.5), reason };
    }
    let g = 'good';
    if (loss >= THRESHOLDS.blunder) g = 'blunder';
    else if (loss >= THRESHOLDS.mistake) g = 'mistake';
    else if (loss >= THRESHOLDS.inaccuracy) g = 'inaccuracy';
    const reason =
      g !== 'good' && bestResult === 'win' && playedResult !== 'win'
        ? 'missed a forced win'
        : '';
    return { grade: g, loss, reason };
  }

  /** "62%" for a winning chance. */
  function pct(w) {
    return `${Math.round(w * 100)}%`;
  }

  /** Words for a side's prospects after a move: a result, or chances. */
  function prospect(result, win) {
    if (result === 'win') return 'forced win';
    if (result === 'loss') return 'forced loss';
    if (result === 'draw') return 'forced draw';
    return `${pct(win)} to win`;
  }

  /**
   * Review a finished game.
   *
   * game: {size ("9x9"), rows, cols, rule, drops (columns from 1), swapped
   *   (true, false, or null when unknown)}
   * analyse(drops) -> Promise of the engine's `analyse` answer for the board
   *   after those drops ({over, best, win, result, scoreText}).
   * progress({done, total, phase}) is called as it goes; cancelled() stops
   *   it early (it then throws an Error with .cancelled).
   *
   * Returns {moves, summary}. moves lists every action in order:
   *   {n (1-based), kind: opening|decision|drop, color (R/Y of the player
   *    who made it, null when unknown), ply (discs before it), drops (the
   *    drops before it), played (column, or 'swap'/'keep'), best,
   *    grade (null for opening discs and an unjudged decision), loss,
   *    bestWin, playedWin, bestResult, playedResult, reason, bestPv}
   * summary: {R: {best, good, inaccuracy, mistake, blunder, judged}, Y: ...}
   */
  async function reviewGame(game, analyse, progress, cancelled) {
    const drops = game.drops.map(Number);
    const n = drops.length;
    const dp = Math.min(openingDiscs(game.rule), n);
    const hasDecision = openingDiscs(game.rule) > 0 && n >= dp;
    const step = (p) => progress && progress(p);
    const stop = () => {
      if (cancelled && cancelled()) {
        const e = new Error('review cancelled');
        e.cancelled = true;
        throw e;
      }
    };

    // Phase 1: every position from the end of the opening to the end of
    // the game, last first (the end is quick to prove, and what is proven
    // there helps the positions before it).
    const at = [];
    const total1 = n - dp + 1;
    let done = 0;
    for (let k = n; k >= dp; k--) {
      stop();
      at[k] = await analyse(drops.slice(0, k));
      step({ phase: 'positions', done: ++done, total: total1 });
    }

    // Phase 2: the engine's own move, where it differs from the one played.
    const alt = [];
    const todo = [];
    for (let i = dp; i < n; i++) {
      if (!at[i].over && at[i].best != null && at[i].best !== drops[i])
        todo.push(i);
    }
    done = 0;
    for (const i of todo) {
      stop();
      alt[i] = await analyse([...drops.slice(0, i), at[i].best]);
      step({ phase: 'better moves', done: ++done, total: todo.length });
    }

    const moves = [];
    // The opening discs, placed by the first player (who ends up with Red
    // unless the second player switched).
    const firstColor = game.swapped == null ? null : game.swapped ? Y : R;
    for (let i = 0; i < dp; i++) {
      moves.push({
        kind: 'opening',
        color: firstColor,
        ply: i,
        drops: drops.slice(0, i),
        played: drops[i],
        best: null,
        grade: null,
      });
    }
    if (hasDecision) {
      const a = at[dp];
      // Yellow is to move at the decision. The second player holds Yellow
      // if they keep, Red if they switch.
      const keepWin = a.win;
      const keepResult = a.result || null;
      const best = keepWin >= 0.5 ? 'keep' : 'swap';
      const m = {
        kind: 'decision',
        color: game.swapped == null ? null : game.swapped ? R : Y,
        ply: dp,
        drops: drops.slice(0, dp),
        played: game.swapped == null ? null : game.swapped ? 'swap' : 'keep',
        best,
        bestWin: Math.max(keepWin, 1 - keepWin),
        bestResult: best === 'keep' ? keepResult : flip(keepResult),
        grade: null,
      };
      if (m.played) {
        m.playedWin = m.played === 'keep' ? keepWin : 1 - keepWin;
        m.playedResult = m.played === 'keep' ? keepResult : flip(keepResult);
        Object.assign(
          m,
          grade({
            played: m.played,
            best: m.best,
            bestWin: m.bestWin,
            playedWin: m.playedWin,
            bestResult: m.bestResult,
            playedResult: m.playedResult,
          })
        );
      }
      moves.push(m);
    }
    for (let i = dp; i < n; i++) {
      const before = at[i];
      const after = at[i + 1];
      const playedWin = 1 - after.win;
      const playedResult = flip(after.result || null);
      const other = alt[i] || after;
      const m = {
        kind: 'drop',
        color: i % 2 === 0 ? R : Y,
        ply: i,
        drops: drops.slice(0, i),
        played: drops[i],
        best: before.best,
        bestWin: alt[i] ? 1 - other.win : playedWin,
        bestResult: alt[i] ? flip(other.result || null) : playedResult,
        playedWin,
        playedResult,
        bestPv: before.pv || [],
        scoreText: before.scoreText || '',
      };
      // A best move that searched worse than the one played (the searches
      // aren't perfect) counts the played move as the best.
      if (m.best !== m.played && m.bestWin <= m.playedWin) {
        const ranks =
          m.bestResult && m.playedResult
            ? RANK[m.playedResult] >= RANK[m.bestResult]
            : true;
        if (ranks) {
          m.bestWin = m.playedWin;
          m.bestResult = m.playedResult;
        }
      }
      Object.assign(m, grade(m));
      moves.push(m);
    }
    moves.forEach((m, i) => (m.n = i + 1));
    return { moves, summary: summarize(moves) };
  }

  function summarize(moves) {
    const out = {};
    for (const c of [R, Y]) {
      const s = { judged: 0 };
      for (const g of GRADES) s[g] = 0;
      for (const m of moves) {
        if (m.color !== c || !m.grade) continue;
        s[m.grade]++;
        s.judged++;
      }
      out[c] = s;
    }
    return out;
  }

  /** "1 blunder, 2 mistakes" (or "no mistakes") for one side's summary. */
  function summaryText(s) {
    const parts = [];
    for (const [g, one, many] of [
      ['blunder', 'blunder', 'blunders'],
      ['mistake', 'mistake', 'mistakes'],
      ['inaccuracy', 'inaccuracy', 'inaccuracies'],
    ]) {
      if (s[g]) parts.push(`${s[g]} ${s[g] === 1 ? one : many}`);
    }
    return parts.length ? parts.join(', ') : 'no mistakes';
  }

  /** Whether a graded move is worth stopping at. */
  function isMistake(m) {
    return (
      m.grade === 'inaccuracy' || m.grade === 'mistake' || m.grade === 'blunder'
    );
  }

  const GRADE_LABEL = {
    best: 'Best move',
    good: 'Good',
    inaccuracy: 'Inaccuracy',
    mistake: 'Mistake',
    blunder: 'Blunder',
  };

  /** Words for an action: "column 4", "switch colours", "keep colours". */
  function actionText(a) {
    if (a === 'swap') return 'switch colours';
    if (a === 'keep') return 'keep colours';
    return a == null ? '?' : `column ${a}`;
  }

  /**
   * One move's verdict in words: {headline, detail}.
   */
  function explain(m) {
    if (m.kind === 'opening') {
      return {
        headline: `Opening disc: ${actionText(m.played)}`,
        detail:
          'Placed by the first player before the switch decision; not judged.',
      };
    }
    if (m.kind === 'decision' && !m.played) {
      return {
        headline: 'Switch decision',
        detail: `Couldn't tell from the page whether colours were switched. The engine would ${actionText(m.best)} (${prospect(m.bestResult, m.bestWin)} after it).`,
      };
    }
    const label = GRADE_LABEL[m.grade] || '';
    const headline = `${actionText(m.played)}: ${label}`;
    if (m.grade === 'best') {
      return {
        headline,
        detail: `The engine's move too (${prospect(m.playedResult, m.playedWin)} after it).`,
      };
    }
    if (m.grade === 'good' && m.bestResult && m.bestResult === m.playedResult) {
      const how = {
        win: 'Still a forced win',
        draw: 'Still a forced draw',
        loss: 'Already lost: every move loses',
      }[m.bestResult];
      return {
        headline,
        detail: `${how}. The engine would play ${actionText(m.best)}.`,
      };
    }
    if (m.grade === 'good') {
      return {
        headline,
        detail: `Close to the engine's ${actionText(m.best)}: ${prospect(m.playedResult, m.playedWin)} after it, against ${prospect(m.bestResult, m.bestWin)}.`,
      };
    }
    const better = `Better: ${actionText(m.best)} (${prospect(m.bestResult, m.bestWin)}), against ${prospect(m.playedResult, m.playedWin)} after the move played.`;
    return {
      headline,
      detail: m.reason ? `It ${m.reason}. ${better}` : better,
    };
  }

  root.C4Review = {
    THRESHOLDS,
    flip,
    openingDiscs,
    replay,
    winnerOf,
    sameCells,
    gameOver,
    pickMoves,
    movesFromLogText,
    newTrack,
    trackStep,
    grade,
    reviewGame,
    summarize,
    summaryText,
    isMistake,
    actionText,
    explain,
  };
})(globalThis);
