/* eslint-env worker */
// A worker that runs the engine's helper threads (see runPoolWorker in
// wasi-threads.js). The engine's own worker starts two per extra core; this
// one loads the module into the shared memory, says it is ready, and then
// does nothing but run search threads.
import { runPoolWorker } from './wasi-threads.js';

self.onmessage = (event) => {
  if (event.data?.type !== 'c4-pool') return;
  runPoolWorker(event.data, () => self.postMessage('ready')).catch((err) =>
    self.postMessage({ error: String(err?.message || err) })
  );
};
