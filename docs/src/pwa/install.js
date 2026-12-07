// What the Install button can do in this browser, shared by every
// <InstallApp> on the site.
//
// Chrome, Edge and Samsung Internet (Android and desktop) fire
// `beforeinstallprompt` once a site can be installed; keeping that event lets
// the button open the browser's own install dialog. The event can fire before
// the page that shows the button has drawn, so the site's client module
// (register.js) starts listening as soon as the site loads.
//
// Safari on iPhone and iPad has no install prompt: a site is added with
// Share, then Add to Home Screen, so the button shows those steps instead.
// Other browsers get the steps for their menus.

let deferred = null;
let installed = false;
let watching = false;
const listeners = new Set();

const emit = () => listeners.forEach((fn) => fn());

export function watchInstall() {
  if (watching || typeof window === 'undefined') return;
  watching = true;
  window.addEventListener('beforeinstallprompt', (e) => {
    // Keep the event for the Install button rather than the browser's own
    // banner.
    e.preventDefault();
    deferred = e;
    emit();
  });
  window.addEventListener('appinstalled', () => {
    deferred = null;
    installed = true;
    emit();
  });
  window
    .matchMedia?.('(display-mode: standalone)')
    .addEventListener?.('change', emit);
}

export function subscribe(fn) {
  listeners.add(fn);
  return () => listeners.delete(fn);
}

/** The page is open as the installed app, not in a browser tab. */
export function isStandalone() {
  return (
    window.matchMedia?.('(display-mode: standalone)').matches === true ||
    window.navigator.standalone === true
  );
}

/** iPhone, iPod or iPad (iPadOS reports itself as a Mac with touch). */
export function isIos() {
  const { userAgent, platform, maxTouchPoints } = window.navigator;
  return (
    /iPad|iPhone|iPod/.test(userAgent) ||
    (platform === 'MacIntel' && maxTouchPoints > 1)
  );
}

/**
 * 'app': open as the installed app. 'installed': installed from this tab.
 * 'prompt': the browser offered its install dialog. 'ios': Add to Home Screen
 * steps. 'manual': steps for the browser's menu.
 */
export function installState() {
  if (isStandalone()) return 'app';
  if (installed) return 'installed';
  if (deferred) return 'prompt';
  if (isIos()) return 'ios';
  return 'manual';
}

/**
 * Opens the browser's install dialog. Resolves with 'accepted', 'dismissed'
 * or 'unavailable' (no prompt to show). A prompt can be shown only once; the
 * browser may offer a new one later.
 */
export async function promptInstall() {
  const e = deferred;
  if (!e) return 'unavailable';
  deferred = null;
  await e.prompt();
  const { outcome } = await e.userChoice;
  if (outcome === 'accepted') installed = true;
  emit();
  return outcome;
}
