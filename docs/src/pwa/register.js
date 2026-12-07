// Runs once in the browser when the site starts (a client module of
// src/plugins/pwa.js). Starts listening for the browser's install prompt and,
// in a production build, registers the service worker (build/sw.js) that
// keeps the play page and the engine for offline use.
import { watchInstall } from './install';

function register() {
  // sw.js and its scope sit beside the manifest, at the site's base URL.
  const manifest = document.querySelector('link[rel="manifest"]');
  if (!manifest) return;
  const sw = new URL('sw.js', manifest.href);
  navigator.serviceWorker
    .register(sw.href, { scope: new URL('.', manifest.href).pathname })
    .catch((e) => console.warn(`Offline play is off: ${e.message}`));
}

if (typeof window !== 'undefined') {
  watchInstall();
  if (
    process.env.NODE_ENV === 'production' &&
    'serviceWorker' in navigator &&
    window.isSecureContext
  ) {
    if (document.readyState === 'complete') register();
    else window.addEventListener('load', register, { once: true });
  }
}
