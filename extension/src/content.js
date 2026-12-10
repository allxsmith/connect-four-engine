// The extension's content script on Board Game Arena (BGA) pages. It reads
// the Connect Four board, asks the engine (running in the extension's
// service worker) for a move, and shows it in a badge on the page.
//
// What it will and won't do:
// - It stays off until you switch it on at a table, by hand, for that game.
// - It only switches on at unrated (Training mode) tables you are playing
//   at, at rated or Arena tables where every opponent is on your approved
//   list in the options, or in replays (analysis only). Other rated and
//   Arena tables, and unknown ones, get an "off" badge and nothing else.
// - Auto is for Training tables, and for Arena tables where every opponent
//   is on your approved list (to show a friend the engine playing). At
//   other rated tables it suggests or confirms only. At an Arena table Auto
//   is for the opponents it was picked against: if the names can't be read,
//   or change, even to another approved name, it drops back to suggest.
// - Suggest mode (the default) only shows the move. Confirm mode adds a
//   "Play it" button. Auto mode plays by itself, and only when you allowed
//   it in the extension's options and picked it at this table; it shows a
//   red AUTO-PLAY ON badge and a Stop button the whole time.
// - The badge is always on the page while it runs: nothing is hidden, and
//   there is no fake human timing. Auto plays as soon as the engine has
//   answered, except that each move takes at least a fixed pause (1 second
//   by default, set in the options, 0 for none). The pause is the same every
//   move, never random, the badge says when it is pausing, and there is no
//   pause when your clock is low (C.autoPauseMs).
// - Once a game is over (BGA's end of game, or a four or a full board on
//   the page), any game, rated or not, can be reviewed: the engine goes
//   through the moves and marks the mistakes. Never while a game is on.
(function () {
  'use strict';
  if (window.__c4bgaContent) return;
  window.__c4bgaContent = true;

  const C = globalThis.C4BGA;
  const CR = globalThis.C4Review;
  const DEFAULTS = {
    allowAuto: false,
    startMode: 'suggest',
    thinkSeconds: 3,
    ruleOverride: '',
    keepLogs: true,
    approvedOpponents: '',
    autoPauseSeconds: 1,
    reviewSeconds: 0.5,
    ponder: true,
  };
  const PLAY_STATES = new Set(['playerTurn', 'playerTurnOrSwap']);
  // This project's practice board (connect4.allxsmith.com/practice and its
  // pull request previews): a table laid out like BGA's, with a built-in
  // opponent, for trying the helper. It goes through the same checks as a
  // BGA table; only the badge's words say where you are.
  const PRACTICE =
    /^(?:connect4\.allxsmith\.com|(?:[a-z0-9-]+\.)?connect-four-engine\.pages\.dev)$/.test(
      location.hostname
    );
  const LOG_KEY = 'c4bgaLogs';
  const MAX_GAMES = 100;

  let settings = { ...DEFAULTS };
  let snap = null;
  // Per table: reset whenever the table changes.
  let table = null;
  let request = null; // key of the position the engine is working on
  let suggestion = null; // {key, action, column, result, pos}
  let played = null; // {key, at, action, confirmed}
  let problem = null; // {text, since}
  let engineTable = null;
  let pondering = null; // the game the engine is pondering, if any
  let pauseTimer = null; // Auto's fixed pause before a quick move

  chrome.storage.sync.get(DEFAULTS).then((s) => {
    settings = { ...DEFAULTS, ...s };
    update();
  });
  chrome.storage.onChanged.addListener((changes, area) => {
    if (area !== 'sync') return;
    for (const [k, v] of Object.entries(changes)) settings[k] = v.newValue;
    if (!settings.allowAuto && table && table.mode === 'auto')
      setMode('suggest');
    update();
  });

  document.addEventListener('c4bga:snapshot', (e) => {
    try {
      snap = JSON.parse(e.detail);
    } catch (err) {
      snap = null;
    }
    update();
  });
  function refresh() {
    // page.js answers synchronously with a c4bga:snapshot event, which runs
    // update(); without page.js (no game on the page) nothing happens.
    document.dispatchEvent(new CustomEvent('c4bga:request'));
  }
  refresh();
  setInterval(refresh, 1000);
  let moTimer = null;
  new MutationObserver((records) => {
    const ours = records.every((r) => {
      const t = r.target;
      return (
        (t.closest && t.closest('#c4bga-badge')) ||
        (r.type === 'attributes' &&
          /c4bga-/.test(String(r.oldValue || '') + t.className))
      );
    });
    if (ours) return;
    clearTimeout(moTimer);
    // Ask page.js for a fresh snapshot rather than reading the board against
    // an old one: a disc can land a moment before the game's state changes.
    moTimer = setTimeout(refresh, 150);
  }).observe(document.documentElement, {
    subtree: true,
    childList: true,
    attributes: true,
    attributeFilter: ['class'],
    attributeOldValue: true,
  });

  // ---------- reading the page ----------

  function readSquares() {
    const out = [];
    for (const el of document.querySelectorAll('[id^="square_"]')) {
      const m = /^square_(\d+)_(\d+)$/.exec(el.id);
      if (!m) continue;
      const disc = el.querySelector('.disc');
      out.push({
        x: Number(m[1]),
        y: Number(m[2]),
        color: disc ? C.discColor(disc.className) : null,
        last:
          el.classList.contains('lastMove') ||
          !!(disc && disc.classList.contains('lastMove')),
      });
    }
    return out;
  }

  /** Players' names, from BGA's game object or, failing that, the page. */
  function withNames(players) {
    const out = {};
    for (const [id, p] of Object.entries(players || {})) {
      let name = String((p && p.name) || '').trim();
      if (!name) {
        const e = document.getElementById(`player_name_${id}`);
        name = e ? String(e.textContent || '').trim() : '';
      }
      out[id] = { ...p, name };
    }
    return out;
  }

  /** Whether the helper may run at this table, and in what role. */
  function gate(s) {
    if (s.archive)
      return { ok: true, analysis: true, label: 'Replay: analysis only' };
    if (s.spectator || !s.playerId || !s.players[s.playerId]) {
      return { ok: false, label: 'Off: you are watching, not playing' };
    }
    const mode = C.parseGameMode(s.mode && s.mode.label);
    if (mode === 'training')
      return {
        ok: true,
        analysis: false,
        label: PRACTICE
          ? 'Practice board (Training mode)'
          : 'Training mode table',
      };
    // Arena games are rated too: both go by the approved list. Rated tables
    // stay suggest and Play it only; Arena tables against approved names
    // may also auto-play (see C.autoPlayAllowed).
    if (mode === 'rated' || mode === 'arena') {
      const arena = mode === 'arena';
      const check = C.approvedOpponents(
        withNames(s.players),
        s.playerId,
        settings.approvedOpponents
      );
      if (!check.ok)
        return {
          ok: false,
          label: arena ? 'Off: Arena game' : 'Off: rated game',
        };
      const kind = arena ? 'Arena' : 'rated';
      return {
        ok: true,
        analysis: false,
        rated: true,
        arena,
        approved: true,
        opponents: check.opponents,
        label: `${PRACTICE ? `Practice board: ${kind}` : arena ? 'Arena' : 'Rated'} game against ${check.opponents.join(', ')}, on your approved list`,
      };
    }
    return { ok: false, label: "Off: can't tell whether this table is rated" };
  }

  function ruleOf(s) {
    return settings.ruleOverride || C.parseRule(s.rule && s.rule.label);
  }

  /** Seconds left on your clock, or null when the page shows none. */
  function myClockSeconds(s) {
    if (!s.playerId) return null;
    const el = document.getElementById(`timeToThink_${s.playerId}`);
    return el ? C.parseClock(el.textContent) : null;
  }

  function myClock(s) {
    if (!s.playerId) return null;
    return C.clockArg(
      myClockSeconds(s),
      C.parseIncrement(s.speed && s.speed.label)
    );
  }

  function findButton(re) {
    const scope = document.getElementById('generalactions') || document;
    for (const b of scope.querySelectorAll('a, button')) {
      if (b.offsetParent === null && !b.getClientRects().length) continue;
      if (re.test(b.id) || re.test(b.textContent || '')) return b;
    }
    return null;
  }

  // ---------- the main loop ----------

  function update() {
    const s = snap;
    if (
      !s ||
      s.game !== 'connectfour' ||
      !document.querySelector('[id^="square_"]')
    ) {
      removeBadge();
      return;
    }
    if (!table || table.id !== s.tableId) newTable(s);
    observe(s);
    const g = gate(s);
    table.gate = g;
    if (!g.ok && table.on) {
      // A rated table can stop qualifying mid-game (a name taken off the
      // list): switch off, and it takes a new press to come back on.
      table.on = false;
      table.mode = 'suggest';
      suggestion = null;
      request = null;
      stopPonder();
      logEvent({ off: true, why: g.label });
    }
    // Auto drops back to suggest the moment it stops fitting this table: Auto
    // isn't allowed here any more, or, at a rated or Arena table, the
    // opponents aren't the ones it was picked against.
    if (table.mode === 'auto') {
      const why = !C.autoPlayAllowed(g)
        ? 'auto-play is not allowed at this table'
        : g.rated && !C.sameOpponents(table.autoOpponents, g.opponents)
          ? 'the opponent changed'
          : null;
      if (why) {
        table.mode = 'suggest';
        table.autoOpponents = null;
        logEvent({ autoStopped: why });
      }
    }
    if (table.review) {
      // The review has the badge; the game is over.
      stopPonder();
      clearMarks();
      render();
      return;
    }
    if (!g.ok || !table.on) {
      stopPonder();
      clearMarks();
      render();
      return;
    }
    const rule = ruleOf(s);
    if (!rule)
      return fail(
        "Can't read the opening rule. Set it in the extension's options."
      );
    const pos = table.seen;
    if (!pos) return;
    if (pos.error) return fail(`Board misread: ${pos.error}`);
    problem = null;
    table.pos = pos;
    noteGameSize(pos);

    if (s.stateName === 'gameEnd') {
      stopPonder();
      table.status = 'Game over';
      suggestion = null;
      clearMarks();
      finishLog();
      return render();
    }

    if (!g.analysis && s.active && s.stateName === 'confirmMove') {
      table.status = 'Confirm the move on BGA';
      suggestion = null;
      if (
        table.mode === 'auto' &&
        played &&
        !played.confirmed &&
        Date.now() - played.at < 60000
      ) {
        const b = findButton(/confirm/i);
        if (b) {
          played.confirmed = true;
          b.click();
          logEvent({ confirmed: true });
        }
      }
      clearMarks();
      return render();
    }

    // In a replay any position can be looked at; in a game, only on our turn.
    const ourTurn = g.analysis || (s.active && PLAY_STATES.has(s.stateName));
    if (!ourTurn) {
      table.status = g.analysis ? 'Replay' : 'Waiting for your opponent';
      suggestion = null;
      // Think on the opponent's time: only in a game, with the helper on.
      if (g.analysis) stopPonder();
      else startPonder(pos);
      clearMarks();
      return render();
    }
    stopPonder();

    const key = C.positionKey(pos) + (g.analysis ? '|a' : '');
    if (suggestion && suggestion.key === key) {
      table.status = '';
      table.pausing = null;
      mark(suggestion);
      if (
        table.mode === 'auto' &&
        !g.analysis &&
        (!played || played.key !== key)
      ) {
        // The fixed pause: a quick move waits until it has taken at least
        // the pause from the options. Same length every move, shown on the
        // badge, none on a low clock.
        const wait = C.autoPauseMs(
          settings.autoPauseSeconds,
          Date.now() - (suggestion.startedAt || 0),
          myClockSeconds(s)
        );
        if (wait > 0) {
          table.pausing = Number(settings.autoPauseSeconds);
          if (!pauseTimer)
            pauseTimer = setTimeout(() => {
              pauseTimer = null;
              update();
            }, wait);
          return render();
        }
        render();
        play(suggestion);
        return;
      }
      render();
      return;
    }
    // A new position: the last suggestion is spent. Keeping it would make the
    // check that our move registered (in play) read a long think on the next
    // move, on a clock, as a move BGA never took, and stop auto-play.
    suggestion = null;
    if (request !== key) think(s, pos, key, g.analysis);
    table.status = 'Thinking…';
    clearMarks();
    render();
  }

  /**
   * Read the board on every update, on or off: it only reads. The moves
   * are followed one disc at a time (table.track) so a review after the
   * game knows the order they were played in.
   */
  function observe(s) {
    const rule = ruleOf(s);
    if (!rule) {
      table.seen = null;
      return;
    }
    const pos = C.position({
      squares: readSquares(),
      stateName: s.stateName,
      rule,
      sizeLabel: s.size && s.size.label,
      hint: { colors: Object.values(s.players).map((p) => p.color) },
    });
    table.seen = pos;
    if (!pos.error) CR.trackStep(table.track, pos, s.stateName);
  }

  function fail(text) {
    if (!problem || problem.text !== text)
      problem = { text, since: Date.now() };
    // Discs slide in with an animation: give the board a moment to settle.
    if (Date.now() - problem.since < 1500) return;
    table.status = text;
    suggestion = null;
    clearMarks();
    if (table.mode === 'auto') stopAuto(text);
    render();
  }

  function newTable(s) {
    stopPonder();
    table = {
      id: s.tableId,
      on: false,
      mode: 'suggest',
      status: '',
      gate: null,
      pos: null,
      log: null,
      finished: false,
      seen: null,
      track: CR.newTrack(),
      review: null,
    };
    request = null;
    suggestion = null;
    played = null;
    problem = null;
  }

  // ---------- pondering ----------

  /** Ask the engine to think on the opponent's time in this position. */
  function startPonder(pos) {
    if (settings.ponder === false) return stopPonder();
    const game = `${pos.size} ${pos.rule} ${pos.actions.join(' ')}`.trim();
    if (pondering === game) return;
    pondering = game;
    chrome.runtime.sendMessage({ type: 'ponder', game }).catch(() => {});
  }

  function stopPonder() {
    if (!pondering) return;
    pondering = null;
    chrome.runtime.sendMessage({ type: 'ponder-stop' }).catch(() => {});
  }

  async function engine(cmd) {
    // The worker stops pondering itself when a command comes in.
    pondering = null;
    const res = await chrome.runtime.sendMessage({ type: 'engine', cmd });
    if (!res || !res.ok)
      throw new Error((res && res.error) || 'no answer from the engine');
    return res;
  }

  async function think(s, pos, key, analysis) {
    request = key;
    const startedAt = Date.now();
    const words = `${pos.size} ${pos.rule}`;
    const moves = pos.actions.join(' ');
    const clock = analysis ? null : myClock(s);
    const ask = (extra) =>
      clock
        ? `clock ${words} ${clock} ${moves}${extra}`
        : `think ${words} ${Math.round(Number(settings.thinkSeconds || 3) * 1000)} ${moves}${extra}`;
    try {
      if (engineTable !== table.id) {
        await engine('new');
        engineTable = table.id;
      }
      let result = await engine(ask(''));
      let action = result.action;
      let column = /^\d+$/.test(action) ? Number(action) : null;
      if (action === 'keep') {
        // Keeping colours on BGA means just dropping a disc.
        const next = await engine(ask(' keep'));
        column = Number(next.action);
        result = { ...next, decided: 'keep' };
      }
      if (request !== key) return;
      suggestion = { key, action, column, result, pos, startedAt };
      logEvent({
        suggested: action === 'keep' ? `keep, ${column}` : action,
        result,
      });
    } catch (err) {
      if (request === key) {
        table.status = /game is over/.test(err.message)
          ? 'Game over'
          : `Engine error: ${err.message}`;
        if (table.mode === 'auto') stopAuto('engine error');
      }
    } finally {
      if (request === key) request = null;
    }
    update();
  }

  function play(sug) {
    played = {
      key: sug.key,
      at: Date.now(),
      action: sug.action,
      confirmed: false,
    };
    let ok = false;
    if (sug.action === 'swap') {
      const b = findButton(/swap/i);
      if (b) {
        b.click();
        ok = true;
      }
    } else if (sug.column) {
      const sq = C.landingSquare(sug.pos, sug.column - 1);
      const el = sq && document.getElementById(`square_${sq.x}_${sq.y}`);
      if (el) {
        el.click();
        ok = true;
      }
    }
    logEvent({ played: describeAction(sug), auto: table.mode === 'auto' });
    if (!ok) {
      stopAuto(`couldn't find where to click for ${describeAction(sug)}`);
      return;
    }
    const key = sug.key;
    setTimeout(() => {
      if (!snap || !table || !table.pos) return;
      const still =
        suggestion &&
        suggestion.key === key &&
        snap.active &&
        PLAY_STATES.has(snap.stateName);
      if (still && table.mode === 'auto')
        stopAuto("the move didn't register on BGA");
    }, 5000);
  }

  function stopAuto(why) {
    if (!table) return;
    table.mode = 'suggest';
    table.status = `Auto-play stopped: ${why}`;
    logEvent({ autoStopped: why });
    render();
  }

  /**
   * Auto-play needs the option ticked, and a table it fits: Training, or
   * Arena against approved opponents only (C.autoPlayAllowed).
   */
  function autoAllowed() {
    return !!settings.allowAuto && !!table && C.autoPlayAllowed(table.gate);
  }

  function setMode(mode) {
    if (mode === 'auto' && !autoAllowed()) return;
    table.mode = mode;
    if (mode === 'auto') {
      played = null;
      // At an Arena table, Auto is for these opponents only.
      table.autoOpponents = (table.gate && table.gate.opponents) || [];
    }
    logEvent({ mode });
    update();
  }

  // ---------- the board marks ----------

  // Marks change only when they must: the page watches its own DOM, and so
  // does this script.
  function setMarks(wanted) {
    for (const cls of ['c4bga-suggest', 'c4bga-column']) {
      const want = new Set(wanted[cls] || []);
      for (const e of document.querySelectorAll(`.${cls}`)) {
        if (!want.has(e)) e.classList.remove(cls);
      }
      for (const e of want)
        if (!e.classList.contains(cls)) e.classList.add(cls);
    }
  }

  function clearMarks() {
    setMarks({});
  }

  function mark(sug) {
    if (!sug.column) return clearMarks();
    const pos = sug.pos;
    const column = [];
    for (let y = 1; y <= pos.rows; y++) {
      const e = document.getElementById(`square_${sug.column}_${y}`);
      if (e) column.push(e);
    }
    const sq = C.landingSquare(pos, sug.column - 1);
    const land = sq && document.getElementById(`square_${sq.x}_${sq.y}`);
    setMarks({ 'c4bga-column': column, 'c4bga-suggest': land ? [land] : [] });
  }

  function describeAction(sug) {
    if (sug.action === 'swap') return 'Swap colours';
    if (sug.action === 'keep') return `Keep colours: column ${sug.column}`;
    return `Column ${sug.column}`;
  }

  // ---------- the review ----------

  /** Whether the game on the page is over, so it can be reviewed. */
  function reviewAvailable() {
    const p = table && table.seen;
    return !!(snap && p && !p.error && CR.gameOver(p, snap.stateName));
  }

  /** Lines of BGA's game log panel, newest first. */
  function readLogLines() {
    const out = [];
    for (const e of document.querySelectorAll('#logs .log, #logs .roundedbox'))
      out.push(String(e.textContent || ''));
    return out;
  }

  /** The BGA colour of a side's discs ('R' moved first): a safe hex. */
  function sideHex(pos, side) {
    const hex = side === 'R' ? pos.first : pos.second;
    if (/^[0-9a-f]{6}$/i.test(String(hex || ''))) return hex.toLowerCase();
    return side === 'R' ? 'ff0000' : 'ffff00';
  }

  function colorWord(hex) {
    if (hex === 'ff0000') return 'Red';
    if (hex === 'ffff00') return 'Yellow';
    return `#${hex}`;
  }

  /** "Yellow (DadPlays)": a side by its discs' colour and its player. */
  function sideLabel(rv, side) {
    const hex = sideHex(rv.pos, side);
    const player = Object.values(rv.players || {}).find(
      (p) => String(p.color || '').toLowerCase() === hex
    );
    const name = player && String(player.name || '').trim();
    return name ? `${colorWord(hex)} (${name})` : colorWord(hex);
  }

  /** Your side at this table, if you played: 'R', 'Y' or null. */
  function mySide(s, pos) {
    const me = s.playerId && s.players[s.playerId];
    const hex = me && String(me.color || '').toLowerCase();
    if (!hex) return null;
    if (hex === sideHex(pos, 'R')) return 'R';
    if (hex === sideHex(pos, 'Y')) return 'Y';
    return null;
  }

  async function startReview() {
    const s = snap;
    const pos = table.seen;
    // Only a finished game: BGA's end of game, a four or a full board.
    if (!reviewAvailable()) return;
    const t = table;
    const candidates = [];
    if (s.log && Array.isArray(s.log.drops) && s.log.drops.length) {
      candidates.push({
        source: 'the game log',
        drops: s.log.drops,
        swapped: s.log.swapped,
      });
      // In case BGA counts columns from 0 there.
      candidates.push({
        source: 'the game log',
        drops: s.log.drops.map((x) => x + 1),
        swapped: s.log.swapped,
      });
    }
    if (t.track.ok)
      candidates.push({
        source: 'watching the game',
        drops: t.track.drops,
        swapped: t.track.swapped,
      });
    const text = CR.movesFromLogText(readLogLines());
    if (text) candidates.push({ source: 'the game log', ...text });
    const moves = CR.pickMoves(pos, candidates);
    // What the watched game saw of the switch decision beats the log's
    // reading of it, when both have the same moves.
    if (
      t.track.ok &&
      t.track.swapped != null &&
      t.track.drops.join(',') === moves.drops.join(',')
    )
      moves.swapped = t.track.swapped;
    const game = {
      size: pos.size,
      rows: pos.rows,
      cols: pos.cols,
      rule: pos.rule,
      drops: moves.drops,
      swapped: moves.swapped,
    };
    const players = withNames(s.players);
    t.review = {
      status: 'running',
      phase: '',
      done: 0,
      total: 0,
      cancel: false,
      game,
      moves,
      pos,
      players,
    };
    clearMarks();
    render();
    const ms = Math.round(
      Math.min(10, Math.max(0.1, Number(settings.reviewSeconds) || 0.5)) * 1000
    );
    try {
      await engine('new');
      engineTable = null;
      const result = await CR.reviewGame(
        game,
        (drops) => engine(`analyse ${game.size} ${ms} ${drops.join(' ')}`),
        (p) => {
          if (table !== t || !t.review) return;
          Object.assign(t.review, p);
          render();
        },
        () => table !== t || !t.review || t.review.cancel
      );
      if (table !== t || !t.review) return;
      const side = mySide(s, pos) || 'R';
      t.review = {
        status: 'done',
        result,
        game,
        moves,
        pos,
        players,
        as: side,
        mine: mySide(s, pos),
        index: firstStop(result.moves, side),
      };
      logEvent({
        review: {
          source: moves.source,
          exact: moves.exact,
          R: result.summary.R,
          Y: result.summary.Y,
        },
      });
    } catch (err) {
      if (table !== t) return;
      t.review = err.cancelled
        ? null
        : { status: 'error', text: `Review failed: ${err.message}` };
    }
    update();
  }

  /** Moves shown for a side: its own, and those nobody can be sure of. */
  function sideMoves(moves, side) {
    return moves
      .map((m, i) => ({ m, i }))
      .filter(({ m }) => m.color === side || m.color == null);
  }

  /** Where to start: the side's first mistake, else its first move. */
  function firstStop(moves, side) {
    const list = sideMoves(moves, side);
    const bad = list.find(({ m }) => CR.isMistake(m));
    return (bad || list[0] || { i: 0 }).i;
  }

  function reviewStep(dir, mistakesOnly) {
    const rv = table.review;
    const list = sideMoves(rv.result.moves, rv.as);
    const at = list.findIndex(({ i }) => i === rv.index);
    for (let k = at + dir; k >= 0 && k < list.length; k += dir) {
      if (!mistakesOnly || CR.isMistake(list[k].m)) {
        rv.index = list[k].i;
        break;
      }
    }
    render();
  }

  function reviewSide(side) {
    const rv = table.review;
    rv.as = side;
    rv.index = firstStop(rv.result.moves, side);
    render();
  }

  function closeReview() {
    table.review = null;
    update();
  }

  /** The board before a move, with the move played and the better one. */
  function miniBoard(rv, m) {
    const { rows, cols } = rv.game;
    const board = CR.replay(rows, cols, m.drops);
    const cells = board ? board.cells : Array.from({ length: cols }, () => []);
    const hex = { R: sideHex(rv.pos, 'R'), Y: sideHex(rv.pos, 'Y') };
    const mover = m.ply % 2 === 0 ? 'R' : 'Y';
    const marks = new Map();
    const land = (col) =>
      typeof col === 'number' && cells[col - 1] && cells[col - 1].length < rows
        ? `${col - 1},${cells[col - 1].length}`
        : null;
    if (m.kind !== 'decision') {
      const played = land(m.played);
      if (played) marks.set(played, 'played');
      const best = m.best !== m.played ? land(m.best) : null;
      if (best && m.grade) marks.set(best, 'best');
    }
    const size = Math.max(14, Math.min(26, Math.floor(260 / cols)));
    const grid = el('div', {
      class: 'c4bga-mini',
      'data-c4bga': 'mini',
      style: `grid-template-columns: repeat(${cols}, ${size}px)`,
      'aria-label': 'The board before this move',
    });
    for (let h = rows - 1; h >= 0; h--) {
      for (let c = 0; c < cols; c++) {
        const v = cells[c][h];
        const mark = marks.get(`${c},${h}`);
        const cell = el('div', {
          class: `c4bga-cell${mark ? ` c4bga-cell-${mark}` : ''}${
            mark === 'played' && m.grade ? ` c4bga-grade-${m.grade}` : ''
          }`,
          style: `width:${size}px;height:${size}px`,
        });
        const color = v || (mark === 'played' ? mover : null);
        if (color) {
          cell.append(
            el('div', {
              class: 'c4bga-dot',
              style: `background:#${hex[color]}`,
            })
          );
        }
        grid.append(cell);
      }
    }
    return grid;
  }

  function reviewParts() {
    const rv = table.review;
    const parts = [titleRow('REVIEW')];
    if (rv.status === 'running') {
      parts.push(
        el(
          'div',
          { class: 'c4bga-move', 'data-c4bga': 'move' },
          'Reviewing the game…'
        )
      );
      const phase = rv.phase === 'positions' ? 'Positions' : 'Better moves';
      parts.push(
        el(
          'div',
          { class: 'c4bga-detail', 'data-c4bga': 'detail' },
          rv.total ? `${phase}: ${rv.done} of ${rv.total}` : 'Starting…'
        )
      );
      parts.push(
        buttons([
          el(
            'button',
            {
              type: 'button',
              'data-c4bga': 'review-cancel',
              onclick: () => {
                rv.cancel = true;
              },
            },
            'Cancel'
          ),
        ])
      );
      return parts;
    }
    if (rv.status === 'error') {
      parts.push(el('div', { class: 'c4bga-detail' }, rv.text));
      parts.push(buttons([closeButton()]));
      return parts;
    }
    const { result } = rv;
    parts.push(
      buttons(
        ['R', 'Y'].map((side) =>
          el(
            'button',
            {
              type: 'button',
              'data-c4bga': `review-side-${side}`,
              'aria-pressed': String(rv.as === side),
              onclick: () => reviewSide(side),
            },
            `${sideLabel(rv, side)}${rv.mine === side ? ': you' : ''}`
          )
        )
      )
    );
    const sum = result.summary[rv.as];
    parts.push(
      el(
        'div',
        { class: 'c4bga-detail', 'data-c4bga': 'summary' },
        `${CR.summaryText(sum)} · ${sum.best} of ${sum.judged} moves were the engine's`
      )
    );
    if (!rv.moves.exact) {
      parts.push(
        el(
          'div',
          { class: 'c4bga-detail c4bga-warn', 'data-c4bga': 'order' },
          'The order of the moves was worked out from the board, and may not be the order they were played in. Review a game you had open in this tab, or its replay, for the real order.'
        )
      );
    }
    const m = result.moves[rv.index];
    if (m) {
      parts.push(miniBoard(rv, m));
      const words = CR.explain(m);
      const who = m.color ? sideLabel(rv, m.color) : 'First player';
      parts.push(
        el(
          'div',
          { class: 'c4bga-detail' },
          `Move ${m.n} of ${result.moves.length} · ${who}`
        )
      );
      parts.push(
        el(
          'div',
          {
            class: `c4bga-move c4bga-verdict${m.grade ? ` c4bga-grade-${m.grade}` : ''}`,
            'data-c4bga': 'verdict',
          },
          words.headline
        )
      );
      parts.push(
        el('div', { class: 'c4bga-detail', 'data-c4bga': 'why' }, words.detail)
      );
    }
    const list = sideMoves(result.moves, rv.as);
    const at = list.findIndex(({ i }) => i === rv.index);
    const hasNextMistake = list.slice(at + 1).some(({ m }) => CR.isMistake(m));
    parts.push(
      buttons([
        el(
          'button',
          {
            type: 'button',
            'data-c4bga': 'review-prev',
            disabled: at <= 0,
            onclick: () => reviewStep(-1, false),
          },
          'Prev'
        ),
        el(
          'button',
          {
            type: 'button',
            'data-c4bga': 'review-next',
            disabled: at >= list.length - 1,
            onclick: () => reviewStep(1, false),
          },
          'Next'
        ),
        el(
          'button',
          {
            type: 'button',
            'data-c4bga': 'review-next-mistake',
            disabled: !hasNextMistake,
            onclick: () => reviewStep(1, true),
          },
          'Next mistake'
        ),
        closeButton(),
      ])
    );
    return parts;
  }

  function closeButton() {
    return el(
      'button',
      { type: 'button', 'data-c4bga': 'review-close', onclick: closeReview },
      'Close'
    );
  }

  function titleRow(flag) {
    const row = el('div', { class: 'c4bga-title' });
    row.append(
      el('span', {}, 'Connect Four engine helper'),
      el('span', { class: 'c4bga-flag' }, flag)
    );
    return row;
  }

  // ---------- the badge ----------

  function removeBadge() {
    const b = document.getElementById('c4bga-badge');
    if (b) b.remove();
    clearMarks();
  }

  function el(tag, attrs, text) {
    const e = document.createElement(tag);
    for (const [k, v] of Object.entries(attrs || {})) {
      if (k === 'class') e.className = v;
      else if (k.startsWith('on')) e.addEventListener(k.slice(2), v);
      else if (v !== false && v != null) e.setAttribute(k, v === true ? '' : v);
    }
    if (text != null) e.textContent = text;
    return e;
  }

  function render() {
    let badge = document.getElementById('c4bga-badge');
    if (!badge) {
      badge = el('div', {
        id: 'c4bga-badge',
        role: 'status',
        'aria-live': 'polite',
      });
      (document.body || document.documentElement).appendChild(badge);
    }
    const g = table.gate;
    const on = g.ok && table.on;
    const auto = on && table.mode === 'auto';
    badge.className = table.review
      ? 'c4bga-review'
      : on
        ? auto
          ? 'c4bga-auto'
          : ''
        : 'c4bga-off';
    const parts = table.review ? reviewParts() : badgeParts(g, on, auto);
    if (!table.review && reviewAvailable()) {
      parts.push(
        buttons([
          el(
            'button',
            {
              type: 'button',
              'data-c4bga': 'review',
              onclick: () => startReview(),
            },
            'Review this game'
          ),
        ])
      );
    }
    // Rebuild only on a change, so a button isn't swapped out under a click.
    const next = document.createElement('div');
    next.append(...parts);
    const cls = badge.className;
    if (badge.dataset.html === next.innerHTML && badge.dataset.cls === cls)
      return;
    badge.dataset.html = next.innerHTML;
    badge.dataset.cls = cls;
    badge.replaceChildren(...next.childNodes);
  }

  /** The helper's own lines and buttons (not reviewing). */
  function badgeParts(g, on, auto) {
    const parts = [];
    const flag = !g.ok
      ? 'OFF'
      : !on
        ? 'OFF'
        : auto
          ? 'AUTO-PLAY ON'
          : table.mode === 'confirm'
            ? 'CONFIRM'
            : 'SUGGEST';
    parts.push(titleRow(flag));

    if (!g.ok) {
      parts.push(el('div', { class: 'c4bga-detail' }, g.label));
    } else if (!on) {
      parts.push(
        el(
          'div',
          { class: 'c4bga-detail' },
          `${g.label}. Off until you switch it on for this game.`
        )
      );
      parts.push(
        buttons([
          el(
            'button',
            { type: 'button', 'data-c4bga': 'on', onclick: () => switchOn() },
            'Turn on for this game'
          ),
        ])
      );
    } else {
      const sug = current();
      parts.push(
        el(
          'div',
          { class: 'c4bga-move', 'data-c4bga': 'move' },
          sug ? describeAction(sug) : table.status || ''
        )
      );
      parts.push(
        el(
          'div',
          { class: 'c4bga-detail', 'data-c4bga': 'detail' },
          sug
            ? table.pausing && auto
              ? `Fixed pause: every move takes at least ${table.pausing} s · ${C.describe(sug.result)}`
              : C.describe(sug.result)
            : g.analysis
              ? g.label
              : ''
        )
      );
      if (problem && table.status === problem.text) {
        parts.push(
          el(
            'div',
            { class: 'c4bga-detail' },
            'Check the board, or turn the helper off.'
          )
        );
      }
      const row = [];
      if (!g.analysis) {
        row.push(modeButton('suggest', 'Suggest'));
        row.push(modeButton('confirm', 'Confirm'));
        row.push(
          el(
            'button',
            {
              type: 'button',
              'data-c4bga': 'mode-auto',
              'aria-pressed': String(table.mode === 'auto'),
              disabled: !autoAllowed(),
              title: autoAllowed()
                ? 'Play moves by itself at this table'
                : !C.autoPlayAllowed(g)
                  ? 'Auto-play is for Training tables, and Arena tables against your approved list'
                  : "Allow auto-play in the extension's options first",
              onclick: () => setMode('auto'),
            },
            'Auto'
          )
        );
      }
      // "Play it" always takes its place in the row, greyed out when there
      // is nothing to play, so the buttons beside it never move.
      if (!g.analysis) {
        const usable = table.mode === 'confirm' && !!sug;
        row.push(
          el(
            'button',
            {
              type: 'button',
              'data-c4bga': 'play',
              disabled: !usable,
              title: usable
                ? `Play ${describeAction(sug)}`
                : table.mode === 'auto'
                  ? 'Auto-play is making the moves'
                  : table.mode !== 'confirm'
                    ? 'Pick Confirm to play the move with this button'
                    : 'No move to play yet',
              onclick: () => current() && play(current()),
            },
            'Play it'
          )
        );
      }
      if (auto)
        row.push(
          el(
            'button',
            {
              type: 'button',
              class: 'c4bga-stop',
              'data-c4bga': 'stop',
              onclick: () => stopAuto('stopped by you'),
            },
            'Stop'
          )
        );
      row.push(
        el(
          'button',
          { type: 'button', 'data-c4bga': 'off', onclick: () => switchOff() },
          'Turn off'
        )
      );
      parts.push(buttons(row));
    }
    return parts;
  }

  /** The suggestion for the position on the board now, if there is one. */
  function current() {
    return suggestion &&
      table &&
      table.pos &&
      suggestion.key.startsWith(C.positionKey(table.pos))
      ? suggestion
      : null;
  }

  function buttons(list) {
    const d = el('div', { class: 'c4bga-buttons' });
    d.append(...list);
    return d;
  }

  function modeButton(mode, label) {
    return el(
      'button',
      {
        type: 'button',
        'data-c4bga': `mode-${mode}`,
        'aria-pressed': String(table.mode === mode),
        onclick: () => setMode(mode),
      },
      label
    );
  }

  function switchOn() {
    table.on = true;
    table.mode = settings.startMode === 'confirm' ? 'confirm' : 'suggest';
    startLog();
    update();
  }

  function switchOff() {
    stopPonder();
    table.on = false;
    table.mode = 'suggest';
    suggestion = null;
    request = null;
    logEvent({ off: true });
    clearMarks();
    update();
  }

  // ---------- logs ----------

  let saveTimer = null;
  function startLog() {
    if (table.log || !settings.keepLogs) return;
    table.log = {
      tableId: table.id,
      started: new Date().toISOString(),
      url: location.href.split('#')[0],
      analysis: !!(table.gate && table.gate.analysis),
      practice: PRACTICE,
      gameMode: snap && snap.mode ? snap.mode.label : null,
      rated: !!(table.gate && table.gate.rated),
      arena: !!(table.gate && table.gate.arena),
      rule: snap ? ruleOf(snap) : null,
      size: null,
      events: [],
    };
    save();
  }

  function noteGameSize(pos) {
    if (table.log && !table.log.size) table.log.size = pos.size;
  }

  function logEvent(e) {
    if (!table || !table.log) return;
    const pos = table.pos;
    table.log.events.push({
      t: new Date().toISOString(),
      plies: pos ? pos.plies : null,
      actions: pos ? pos.actions.join(' ') : null,
      mode: table.mode,
      ...e,
      result: e.result
        ? {
            action: e.result.action,
            scoreText: e.result.scoreText,
            depth: e.result.depth,
            ms: e.result.ms,
            source: e.result.source,
            budgetMs: e.result.budgetMs,
          }
        : undefined,
    });
    save();
  }

  function finishLog() {
    if (!table.log || table.finished) return;
    table.finished = true;
    table.log.ended = new Date().toISOString();
    table.log.finalActions = table.pos ? table.pos.actions.join(' ') : null;
    save();
  }

  function save() {
    clearTimeout(saveTimer);
    saveTimer = setTimeout(async () => {
      if (!table || !table.log) return;
      const { [LOG_KEY]: logs = [] } = await chrome.storage.local.get(LOG_KEY);
      const rest = logs.filter(
        (l) =>
          !(l.tableId === table.log.tableId && l.started === table.log.started)
      );
      rest.push(table.log);
      await chrome.storage.local.set({ [LOG_KEY]: rest.slice(-MAX_GAMES) });
    }, 500);
  }
})();
