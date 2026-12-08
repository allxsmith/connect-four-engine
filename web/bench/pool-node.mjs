// A pool worker for Node (worker_threads), the counterpart of the browsers'
// engine pool worker: see runPoolWorker in web/js/wasi-threads.js.
import { parentPort } from 'node:worker_threads';
import { runPoolWorker } from '../js/wasi-threads.js';

parentPort.once('message', (msg) =>
  runPoolWorker(msg, () => parentPort.postMessage('ready'))
);
