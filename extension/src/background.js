// The extension's service worker: runs the engine (WebAssembly) for the
// content scripts, one command at a time, so a search never blocks the BGA
// page. Messages in: {type: 'engine', cmd}. Answer: the engine's JSON.
import { loadEngine } from './engine.js';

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

chrome.runtime.onMessage.addListener((msg, _sender, sendResponse) => {
  if (!msg || msg.type !== 'engine' || typeof msg.cmd !== 'string')
    return false;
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
