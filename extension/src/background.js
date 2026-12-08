// The extension's service worker: runs the engine (WebAssembly) for the
// content scripts, one command at a time, so a search never blocks the BGA
// page. Messages in: {type: 'engine', cmd}. Answer: the engine's JSON.
//
// The engine searches on every core in an offscreen document's web workers
// (offscreen.js), since a service worker can't start workers. Where Chrome
// can't open one, the service worker runs the single-threaded build itself,
// as it always did.
import { loadEngine } from './engine.js';

const OFFSCREEN_URL = 'src/offscreen.html';

let offscreen;
/** True once the offscreen document is open; false where it can't be. */
function offscreenReady() {
  if (!offscreen) {
    offscreen = (async () => {
      if (!chrome.offscreen?.createDocument) return false;
      try {
        const open = await chrome.runtime.getContexts?.({
          contextTypes: ['OFFSCREEN_DOCUMENT'],
          documentUrls: [chrome.runtime.getURL(OFFSCREEN_URL)],
        });
        if (!open?.length) {
          await chrome.offscreen.createDocument({
            url: OFFSCREEN_URL,
            reasons: ['WORKERS'],
            justification:
              'Runs the Connect Four engine on every core in web workers.',
          });
        }
        return true;
      } catch (err) {
        // Another call opened it first: that's fine.
        if (/single offscreen/i.test(String(err?.message))) return true;
        console.warn('engine: no offscreen document:', err?.message || err);
        return false;
      }
    })();
  }
  return offscreen;
}

/** Run one command in the offscreen document; undefined if it can't. */
async function runOffscreen(cmd) {
  if (!(await offscreenReady())) return undefined;
  try {
    return await chrome.runtime.sendMessage({ type: 'engine-offscreen', cmd });
  } catch (err) {
    // Closed under us (Chrome can close it): open it again next time.
    offscreen = undefined;
    console.warn('engine: offscreen document failed:', err?.message || err);
    return undefined;
  }
}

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
    .then(async () => {
      const answer = await runOffscreen(msg.cmd);
      sendResponse(answer ?? (await engine()).run(msg.cmd));
    })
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
