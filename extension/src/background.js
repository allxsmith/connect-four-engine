// The extension's service worker: runs the engine (WebAssembly) for the
// content scripts, one command at a time, so a search never blocks the BGA
// page. Messages in: {type: 'engine', cmd}. Answer: the engine's JSON.
//
// Pondering: {type: 'ponder', game: 'SIZE RULE ACTIONS...'} starts thinking
// on the opponent's time in short slices (see ponder.js) until the next
// engine command, {type: 'ponder-stop'}, or a five-minute cap. The content
// script sends it only while the helper is on and the opponent is to move.
import { loadEngine } from './engine.js';
import { createPonderer } from './ponder.js';

let ready;
function engine() {
  if (!ready) {
    ready = fetch(chrome.runtime.getURL('engine/c4web.wasm'))
      .then((res) => {
        if (!res.ok)
          throw new Error(
            `engine missing (${res.status}): build the extension first`
          );
        return res.arrayBuffer();
      })
      .then((bytes) => loadEngine(bytes));
    ready.catch(() => {
      ready = undefined;
    });
  }
  return ready;
}

// Commands run in order: each waits for the one before.
let queue = Promise.resolve();

const ponderer = createPonderer(() => engine(), {
  // Any extension API call keeps the service worker alive while it ponders.
  keepAlive: () => chrome.runtime.getPlatformInfo().catch(() => {}),
});

chrome.runtime.onMessage.addListener((msg, _sender, sendResponse) => {
  if (!msg) return false;
  if (msg.type === 'ponder') {
    sendResponse({ ok: true, pondering: ponderer.start(msg.game) });
    return false;
  }
  if (msg.type === 'ponder-stop') {
    ponderer.stop();
    sendResponse({ ok: true, pondering: false });
    return false;
  }
  if (msg.type !== 'engine' || typeof msg.cmd !== 'string') return false;
  // The engine's own turn (or any other command): pondering stops, and the
  // command runs as soon as the current slice ends.
  ponderer.stop();
  queue = queue
    .then(() => engine())
    .then((e) => sendResponse(e.run(msg.cmd)))
    .catch((err) =>
      sendResponse({ ok: false, error: String((err && err.message) || err) })
    );
  return true; // answer later
});

chrome.runtime.onInstalled.addListener(({ reason }) => {
  if (reason === 'install') chrome.runtime.openOptionsPage();
});

// The toolbar button opens the options page.
chrome.action.onClicked.addListener(() => chrome.runtime.openOptionsPage());
