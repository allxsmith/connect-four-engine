/* global C4_VERSION, C4_PRECACHE */
// The site's service worker. It keeps the play page, the engine (WebAssembly,
// opening book included) and the site's scripts and styles in a cache, so the
// installed app opens and plays with no network.
//
// The build writes this file to build/sw.js with two constants in front
// (docs/src/plugins/pwa.js): C4_PRECACHE, the files to keep, relative to the
// site's base URL, and C4_VERSION, a hash of their contents. A deploy that
// changes any of them makes a new sw.js, which the browser installs in the
// background: it fills a new cache, takes over at once and drops the old one.
//
// How each request is answered:
// - Pages: the network first, so a deploy shows up at once, and the cache when
//   there is no network or it takes longer than NETWORK_WAIT_MS. A page that
//   was never cached falls back to the play page.
// - /assets/: the cache first. Those names carry a content hash, so a cached
//   copy is never stale.
// - Anything else on this site (manifest, icons, images, llms.txt): the
//   network first, then the cache.
// Requests to other sites are left alone.

const CACHE = `c4-${C4_VERSION}`;
const NETWORK_WAIT_MS = 3000;
const scope = new URL(self.registration.scope);
const at = (p) => new URL(p, scope).href;
const PLAY = at('play');
const ASSETS = new URL('assets/', scope).pathname;

// A response that followed a redirect cannot answer a page load, so keep its
// body and headers without the redirect.
async function storable(res) {
  if (!res.redirected) return res;
  return new Response(await res.blob(), {
    status: res.status,
    statusText: res.statusText,
    headers: res.headers,
  });
}

async function keep(cache, key, res) {
  if (res.status === 200 && res.type === 'basic') {
    await cache.put(key, await storable(res.clone()));
  }
}

self.addEventListener('install', (event) => {
  event.waitUntil(
    (async () => {
      const cache = await caches.open(CACHE);
      await Promise.all(
        C4_PRECACHE.map(async (p) => {
          const url = at(p);
          const res = await fetch(url, { cache: 'reload' });
          if (!res.ok) throw new Error(`could not keep ${url}: ${res.status}`);
          await cache.put(url, await storable(res));
        })
      );
      await self.skipWaiting();
    })()
  );
});

self.addEventListener('activate', (event) => {
  event.waitUntil(
    (async () => {
      for (const name of await caches.keys()) {
        if (name.startsWith('c4-') && name !== CACHE) {
          await caches.delete(name);
        }
      }
      await self.clients.claim();
    })()
  );
});

function cached(request) {
  return caches.match(request, { ignoreSearch: true });
}

async function page(request, waitUntil) {
  const key = new URL(request.url);
  key.search = '';
  key.hash = '';
  const network = fetch(request).then(async (res) => {
    await keep(await caches.open(CACHE), key.href, res);
    return res;
  });
  // Keep a late answer from the network for next time.
  waitUntil(network.catch(() => {}));
  const late = new Promise((resolve) =>
    setTimeout(resolve, NETWORK_WAIT_MS, null)
  );
  try {
    const res = await Promise.race([network, late]);
    if (res) return res;
  } catch {
    // No network: answer from the cache below.
  }
  const hit = (await cached(request)) || (await caches.match(PLAY));
  if (hit) return hit;
  try {
    return await network;
  } catch {
    return new Response('Offline, and this page was never opened online.', {
      status: 503,
      headers: { 'Content-Type': 'text/plain; charset=utf-8' },
    });
  }
}

async function cacheFirst(request) {
  const hit = await cached(request);
  if (hit) return hit;
  const res = await fetch(request);
  await keep(await caches.open(CACHE), request, res);
  return res;
}

async function networkFirst(request) {
  try {
    const res = await fetch(request);
    await keep(await caches.open(CACHE), request, res);
    return res;
  } catch (e) {
    const hit = await cached(request);
    if (hit) return hit;
    throw e;
  }
}

self.addEventListener('fetch', (event) => {
  const { request } = event;
  if (request.method !== 'GET') return;
  const url = new URL(request.url);
  if (url.origin !== self.location.origin) return;
  if (request.mode === 'navigate') {
    event.respondWith(page(request, (p) => event.waitUntil(p)));
  } else if (url.pathname.startsWith(ASSETS)) {
    event.respondWith(cacheFirst(request));
  } else {
    event.respondWith(networkFirst(request));
  }
});
