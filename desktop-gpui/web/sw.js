// Build injects a content version, so a partial download never replaces a working build.
const prefix = 'studio-gpui-' + self.registration.scope + '-';
const version = prefix + '__VERSION__';
const resources = __RESOURCES__;
const fonts = __FONT_FILES__;
const binary = 'studio_bg.wasm';
const wasmQuery = '?v=__STUDIO_WASM_ID__';
const binaryPath = binary + wasmQuery;
const bootstrap = 'studio-bootstrap-' + self.registration.scope;

function isPublic(response, url) {
  return response?.status === 200 && !response.redirected && response.url === url.href &&
    !/\b(?:private|no-store)\b/i.test(response.headers.get('Cache-Control') ?? '');
}

async function reuseModule(url, integrity) {
  // The HTTP cache can decline to retain a large module, even with
  // force-cache. Accept only the exact build and only the static scope.
  // Another page could have written to Cache Storage in the meantime.
  try {
    const staged = await caches.match(url, { cacheName: bootstrap });
    if (!isPublic(staged, url)) return;
    const data = await staged.clone().arrayBuffer();
    const hash = new Uint8Array(await crypto.subtle.digest('SHA-256', data));
    if ('sha256-' + btoa(String.fromCharCode(...hash)) === integrity) return staged;
  } catch {
    // Private browsing or a cache eviction may leave no staging entry.
  } finally {
    await caches.delete(bootstrap).catch(() => {});
  }
}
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
        const module = name === binary;
        const url = new URL(module ? binaryPath : name, self.registration.scope);
        const cached = module && await reuseModule(url, integrity);
        const response = cached || await fetch(url, {
          cache: 'reload',
          credentials: 'omit',
          redirect: 'error',
          mode: 'same-origin',
          integrity,
        });
        if (!isPublic(response, url)) throw Error('Shell asset unavailable.');
        // The versioned shell stores only the canonical manifest path.
        // The response retains its exact content-addressed origin URL.
        await cache.put(new URL(name, self.registration.scope), response);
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
// A closing page cannot count on an IndexedDB callback or even an
// explicit commit finishing. Keep this last, local-only write alive in
// the worker. A workspace key or cookie is never part of this message.
const departing = new Set();

function writeDeparture(expected, data) {
  return new Promise((resolve, reject) => {
    const open = indexedDB.open('studio-gpui.relay', 1);
    // A worker must never create, upgrade or reactivate a session.
    open.onupgradeneeded = () => open.transaction.abort();
    open.onerror = () => reject(open.error);
    open.onsuccess = () => {
      const database = open.result;
      try {
        const tx = database.transaction('workspace', 'readwrite');
        tx.oncomplete = resolve;
        tx.onabort = () => reject(tx.error);
        const store = tx.objectStore('workspace');
        const request = store.get(':session');
        request.onsuccess = () => {
          const current = request.result && JSON.parse(request.result);
          const binding = current?.binding;
          if (
            !binding ||
            binding.url !== expected.binding.url ||
            binding.workspaceId !== expected.binding.workspaceId ||
            binding.instanceId !== expected.binding.instanceId ||
            current.generation !== expected.generation
          )
            return;
          store.add(data, ':leaving:' + crypto.randomUUID());
        };
      } catch (error) {
        reject(error);
      } finally {
        database.close();
      }
    };
  });
}

self.addEventListener('message', (event) => {
  const { source, origin, data } = event;
  if (
    !Array.isArray(data) ||
    data[0] !== 'studio-gpui.drafts' ||
    typeof data[1] !== 'string' ||
    !(data[2] instanceof Uint8Array) ||
    origin !== self.location.origin ||
    source?.type !== 'window' ||
    source.frameType !== 'top-level' ||
    !source.url.startsWith(self.registration.scope) ||
    !['', 'index.html'].includes(
      new URL(source.url).pathname.slice(new URL(self.registration.scope).pathname.length),
    )
  )
    return;
  let expected;
  try {
    expected = JSON.parse(data[1]);
    if (!expected?.generation || !expected.binding) return;
  } catch {
    return;
  }
  const write = writeDeparture(expected, data[2]).finally(() => departing.delete(write));
  departing.add(write);
  event.waitUntil(write);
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
    !(path === binary && url.search === wasmQuery) &&
    (path !== 'index.html' ||
      request.mode !== 'navigate' ||
      [...url.searchParams.keys()].some((k) => k !== 'qa' && k !== 'demo'))
  )
    return;
  // Navigation can begin before pagehide. The next document's entry
  // module runs only after the worker has finished any pending write.
  const shell = caches.open(version).then(async (cache) => (await cache.match(path)) ?? fetch(request));
  event.respondWith(
    path === 'app.js' && departing.size
      ? Promise.allSettled(departing).then(() => shell)
      : shell,
  );
});
