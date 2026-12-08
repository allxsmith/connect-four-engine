/**
 * The page's handle on the engine worker. `request(cmd)` sends a text command
 * and resolves with the engine's JSON answer. `restart()` throws away a
 * worker that is busy searching (the only way to stop a search early) and
 * starts a fresh one.
 */
export default class EngineClient {
  constructor() {
    this.nextId = 1;
    this.pending = new Map();
    this.start();
  }

  start() {
    this.worker = new Worker(new URL('./engine.worker.js', import.meta.url));
    this.worker.onmessage = ({ data }) => {
      const p = this.pending.get(data.id);
      if (!p) return;
      this.pending.delete(data.id);
      if (data.error) p.reject(new Error(data.error));
      else if (!data.result.ok) p.reject(new Error(data.result.error));
      else p.resolve(data.result);
    };
    this.worker.onerror = (e) => {
      e.preventDefault?.();
      this.failAll(new Error(e.message || 'the engine stopped'));
    };
  }

  request(cmd) {
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      this.worker.postMessage({ id, cmd });
    });
  }

  /** Think on the player's time in this game (`null` stops). */
  ponder(game) {
    this.worker.postMessage({ ponder: game });
  }

  failAll(err) {
    for (const p of this.pending.values()) p.reject(err);
    this.pending.clear();
  }

  restart() {
    this.worker.terminate();
    this.failAll(new Error('restarted'));
    this.start();
  }

  dispose() {
    this.worker.terminate();
    this.failAll(new Error('closed'));
  }
}
