// The extension's content script on Board Game Arena (BGA) pages. It reads
// the Connect Four board, asks the engine (running in the extension's
// service worker) for a move, and shows it in a badge on the page.
//
// What it will and won't do:
// - It stays off until you switch it on at a table, by hand, for that game.
// - It only switches on at unrated (Training mode) tables you are playing
//   at, at rated tables where every opponent is on your approved list in
//   the options, or in replays (analysis only). Other rated tables, Arena
//   and unknown tables get an "off" badge and nothing else.
// - At rated tables it suggests or confirms only: Auto stays at Training
//   tables.
// - Suggest mode (the default) only shows the move. Confirm mode adds a
//   "Play it" button. Auto mode plays by itself, and only when you allowed
//   it in the extension's options and picked it at this table; it shows a
//   red AUTO-PLAY ON badge and a Stop button the whole time.
// - The badge is always on the page while it runs: nothing is hidden, and
//   there is no fake human timing.
(function () {
  'use strict';
  if (window.__c4bgaContent) return;
  window.__c4bgaContent = true;

  const C = globalThis.C4BGA;
  const DEFAULTS = {
    allowAuto: false,
    startMode: 'suggest',
    thinkSeconds: 3,
    ruleOverride: '',
    keepLogs: true,
    approvedOpponents: '',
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
    if (mode === 'rated') {
      const check = C.approvedOpponents(
        withNames(s.players),
        s.playerId,
        settings.approvedOpponents
      );
      if (!check.ok) return { ok: false, label: 'Off: rated game' };
      return {
        ok: true,
        analysis: false,
        rated: true,
        label: `${PRACTICE ? 'Practice board: rated' : 'Rated'} game against ${check.opponents.join(', ')}, on your approved list`,
      };
    }
    if (mode === 'arena') return { ok: false, label: 'Off: Arena game' };
    return { ok: false, label: "Off: can't tell whether this table is rated" };
  }

  function ruleOf(s) {
    return settings.ruleOverride || C.parseRule(s.rule && s.rule.label);
  }

  function myClock(s) {
    if (!s.playerId) return null;
    const el = document.getElementById(`timeToThink_${s.playerId}`);
    const secs = el ? C.parseClock(el.textContent) : null;
    return C.clockArg(secs, C.parseIncrement(s.speed && s.speed.label));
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
    const g = gate(s);
    table.gate = g;
    if (!g.ok && table.on) {
      // A rated table can stop qualifying mid-game (a name taken off the
      // list): switch off, and it takes a new press to come back on.
      table.on = false;
      table.mode = 'suggest';
      suggestion = null;
      request = null;
      logEvent({ off: true, why: g.label });
    }
    if (g.rated && table.mode === 'auto') table.mode = 'suggest';
    if (!g.ok || !table.on) {
      clearMarks();
      render();
      return;
    }
    const rule = ruleOf(s);
    if (!rule)
      return fail(
        "Can't read the opening rule. Set it in the extension's options."
      );
    const pos = C.position({
      squares: readSquares(),
      stateName: s.stateName,
      rule,
      sizeLabel: s.size && s.size.label,
      hint: { colors: Object.values(s.players).map((p) => p.color) },
    });
    if (pos.error) return fail(`Board misread: ${pos.error}`);
    problem = null;
    table.pos = pos;
    noteGameSize(pos);

    if (s.stateName === 'gameEnd') {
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
      clearMarks();
      return render();
    }

    const key = C.positionKey(pos) + (g.analysis ? '|a' : '');
    if (suggestion && suggestion.key === key) {
      table.status = '';
      mark(suggestion);
      render();
      if (
        table.mode === 'auto' &&
        !g.analysis &&
        (!played || played.key !== key)
      )
        play(suggestion);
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
    table = {
      id: s.tableId,
      on: false,
      mode: 'suggest',
      status: '',
      gate: null,
      pos: null,
      log: null,
      finished: false,
    };
    request = null;
    suggestion = null;
    played = null;
    problem = null;
  }

  async function engine(cmd) {
    const res = await chrome.runtime.sendMessage({ type: 'engine', cmd });
    if (!res || !res.ok)
      throw new Error((res && res.error) || 'no answer from the engine');
    return res;
  }

  async function think(s, pos, key, analysis) {
    request = key;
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
      suggestion = { key, action, column, result, pos };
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

  /** Auto-play is for Training tables only, never rated ones. */
  function autoAllowed() {
    return !!settings.allowAuto && !(table && table.gate && table.gate.rated);
  }

  function setMode(mode) {
    if (mode === 'auto' && !autoAllowed()) return;
    table.mode = mode;
    if (mode === 'auto') played = null;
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
    badge.className = on ? (auto ? 'c4bga-auto' : '') : 'c4bga-off';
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
    parts.push(el('div', { class: 'c4bga-title' }));
    parts[0].append(
      el('span', {}, 'Connect Four engine helper'),
      el('span', { class: 'c4bga-flag' }, flag)
    );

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
          sug ? C.describe(sug.result) : g.analysis ? g.label : ''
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
                : g.rated
                  ? 'Auto-play is for Training tables only'
                  : "Allow auto-play in the extension's options first",
              onclick: () => setMode('auto'),
            },
            'Auto'
          )
        );
      }
      if (table.mode === 'confirm' && sug && !g.analysis) {
        row.push(
          el(
            'button',
            {
              type: 'button',
              'data-c4bga': 'play',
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
