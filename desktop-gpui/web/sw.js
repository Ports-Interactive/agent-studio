// Build injects a content version, so a partial download never replaces a working build.
const prefix = 'studio-gpui-' + self.registration.scope + '-';
const version = prefix + '__VERSION__';
const resources = __RESOURCES__;
const fonts = __FONT_FILES__;
self.addEventListener('install', (event) => {
  // Cache only the exact static bytes named by this build. Never follow a
  // redirect to a login or cache a private response from a paired session.
  // Retire a failed candidate only after every write has settled.
  event.waitUntil(
    (async () => {
      if (new URL(self.registration.scope).pathname.startsWith('/v1/'))
        throw Error('Viewer scope overlaps the relay.');
      const fresh = !(await caches.has(version));
      const cache = await caches.open(version);
      const writes = Object.entries(resources).map(async ([name, integrity]) => {
        const url = new URL(name, self.registration.scope);
        const response = await fetch(url, {
          cache: 'reload',
          credentials: 'omit',
          redirect: 'error',
          mode: 'same-origin',
          integrity,
        });
        if (
          response.status !== 200 ||
          response.redirected ||
          response.url !== url.href ||
          /\bprivate\b/i.test(response.headers.get('Cache-Control') ?? '')
        )
          throw Error('Shell asset unavailable.');
        await cache.put(url, response);
      });
      if ((await Promise.allSettled(writes)).some((entry) => entry.status === 'rejected')) {
        if (fresh) await caches.delete(version);
        throw Error('Viewer update incomplete.');
      }
    })(),
  );
});
self.addEventListener('activate', (event) => {
  event.waitUntil(
    (async () => {
      for (const key of await caches.keys()) {
        // A nested installation can start with this same prefix.
        if (key.startsWith(prefix) && key !== version && !key.slice(prefix.length).includes('/'))
          await caches.delete(key);
      }
      const fontCache = await caches.open('studio-fonts-' + self.registration.scope);
      const keep = new Set(fonts.map((name) => new URL(name, self.registration.scope).href));
      for (const entry of await fontCache.keys()) {
        if (!keep.has(entry.url)) await fontCache.delete(entry);
      }
      await self.clients.claim();
    })(),
  );
});
self.addEventListener('fetch', (event) => {
  const { request } = event;
  const url = new URL(request.url);
  if (
    request.method !== 'GET' ||
    !url.href.startsWith(self.registration.scope) ||
    url.pathname.startsWith('/v1/') ||
    ['Authorization', 'X-Workspace-Id', 'X-Environment-Id', 'Range'].some((h) =>
      request.headers.has(h),
    )
  )
    return;
  const path = url.pathname.slice(new URL(self.registration.scope).pathname.length) || 'index.html';
  if (!Object.hasOwn(resources, path)) return;
  // Root-only preview switches are local. Other query requests always
  // go to the network and cannot read or update the static shell cache.
  if (
    url.search &&
    (path !== 'index.html' ||
      request.mode !== 'navigate' ||
      [...url.searchParams.keys()].some((k) => k !== 'qa' && k !== 'demo'))
  )
    return;
  event.respondWith(
    caches.open(version).then(async (cache) => (await cache.match(path)) ?? fetch(request)),
  );
});
