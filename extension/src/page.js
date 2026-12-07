// Runs in the page's own JavaScript world (manifest "world": "MAIN"), where
// BGA's game object lives. It only reads: it copies a few facts about the
// table into a JSON snapshot and hands it to the extension's content script
// (content.js) as a DOM event. It never changes the page or calls BGA.
(function () {
  'use strict';
  if (window.__c4bgaPage) return;
  window.__c4bgaPage = true;

  function optionList() {
    const d = window.bgaGameData;
    const raw =
      (d && d.tableOptions) ||
      (window.gameui &&
        window.gameui.gamedatas &&
        window.gameui.gamedatas.tableOptions);
    if (!raw) return [];
    return (Array.isArray(raw) ? raw : Object.values(raw)).filter(
      (o) => o && typeof o === 'object'
    );
  }

  function option(list, id, nameRe) {
    const o =
      list.find((x) => String(x.id) === String(id)) ||
      list.find((x) => nameRe.test(String(x.name || '')));
    if (!o) return null;
    return {
      value: o.value == null ? null : String(o.value),
      label: String(o.valueLabel ?? o.label ?? o.value ?? ''),
    };
  }

  function snapshot() {
    const g = window.gameui;
    if (!g || !g.gamedatas) return null;
    const gd = g.gamedatas;
    const d = window.bgaGameData || {};
    const opts = optionList();
    const players = {};
    for (const [id, p] of Object.entries(gd.players || {})) {
      players[id] = {
        color: String(p.color || '').toLowerCase(),
        name: String(p.name || ''),
      };
    }
    let active = false;
    try {
      active =
        typeof g.isCurrentPlayerActive === 'function'
          ? !!g.isCurrentPlayerActive()
          : false;
    } catch (e) {
      active = false;
    }
    const state = gd.gamestate || {};
    const url = new URL(location.href);
    return {
      game: String(g.game_name || d.gamename || ''),
      tableId: String(
        d.tableId || g.table_id || url.searchParams.get('table') || ''
      ),
      playerId: g.player_id == null ? null : String(g.player_id),
      stateName: String(state.name || ''),
      activePlayer:
        state.active_player == null ? null : String(state.active_player),
      active,
      spectator: !!(g.isSpectator || d.isSpectator || d.isVisitor),
      archive: !!(window.g_archive_mode || d.isArchiveMode),
      realtime: d.isRealTime == null ? null : !!d.isRealTime,
      size: option(opts, 100, /board size/i),
      rule: option(opts, 101, /opening/i),
      speed: option(opts, 200, /speed/i),
      mode: option(opts, 201, /game mode/i),
      players,
    };
  }

  let last = '';
  function send(force) {
    let snap;
    try {
      snap = snapshot();
    } catch (e) {
      snap = null;
    }
    const text = JSON.stringify(snap);
    if (!force && text === last) return;
    last = text;
    document.dispatchEvent(new CustomEvent('c4bga:snapshot', { detail: text }));
  }

  document.addEventListener('c4bga:request', () => send(true));
  setInterval(() => send(false), 400);
  send(true);
})();
