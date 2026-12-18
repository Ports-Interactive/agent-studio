// Build injects a content version, so a partial download never replaces a working build.
const prefix = 'studio-gpui-' + self.registration.scope + '-';
const version = prefix + '__VERSION__';
const resources = __RESOURCES__;
self.addEventListener('install', (event) => {
  event.waitUntil(caches.open(version).then((cache) => cache.addAll(resources)));
});
self.addEventListener('activate', (event) => {
  event.waitUntil(
    (async () => {
      for (const key of await caches.keys()) {
        if (key.startsWith(prefix) && key !== version) await caches.delete(key);
      }
      await self.clients.claim();
    })(),
  );
});
self.addEventListener('fetch', (event) => {
  const url = new URL(event.request.url);
  if (event.request.method !== 'GET' || !url.href.startsWith(self.registration.scope)) return;
  const path = url.pathname.slice(new URL(self.registration.scope).pathname.length) || 'index.html';
  if (!resources.includes(path)) return;
  event.respondWith(
    caches.open(version).then(async (cache) => (await cache.match(path)) ?? fetch(event.request)),
  );
});
