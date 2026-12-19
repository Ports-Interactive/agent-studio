import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { gzipSync } from 'node:zlib';
import { integrity } from '../build.mjs';

const prefix = '/suite/gpui/';
const chat = '534b344c-3dfe-4083-b06d-e04f7486e9b5';
const flow = '8d5ab6aa-6833-4d12-a4fc-38490def63c9';
const script = [
  'import init,{Driver} from "./alerts.js";',
  'await init();window.driver=new Driver(true);window.events=[];',
  'driver.listen(raw=>events.push(JSON.parse(raw)));',
].join('\n');

export async function shell(context, wasm, release) {
  const files = new Map([
    ...wasm,
    [
      'index.html',
      [
        'text/html',
        '<!doctype html><meta charset="utf-8"><script type=module src="./app.js"></script>',
      ],
    ],
    // Even an opt-in build must be inert on loopback.
    ['app.js', ['text/javascript', release.page + script]],
    ['icon-192.png', ['image/png', Buffer.from('sample')]],
  ]);
  const manifest = Object.fromEntries(
    [...files].map(([file, [, bytes]]) => [file, integrity(file, bytes)]),
  );
  const program =
    readFileSync('../web/sw.js', 'utf8').replace('__FONT_FILES__', '[]') + release.worker;
  const worker = (version, entries) =>
    program.replace('__VERSION__', version).replace('__RESOURCES__', JSON.stringify(entries));
  const builds = new Map([
    ['sw.js', worker('current', manifest)],
    [
      'mismatch.js',
      worker('bad', { ...manifest, 'private.js': integrity('private.js', 'public') }),
    ],
    [
      'private-cache.js',
      worker('private', { 'restricted.js': integrity('restricted.js', 'private') }),
    ],
    [
      'private-only.js',
      worker('private-only', { 'single-private.js': integrity('single-private.js', 'private') }),
    ],
    [
      'no-store.js',
      worker('no-store', { 'uncacheable.js': integrity('uncacheable.js', 'private') }),
    ],
    ['jump.js', worker('jump', { 'redirect.js': integrity('redirect.js', 'private') })],
  ]);
  const bad = [],
    errors = [],
    fetched = [];
  let control,
    relaySeen = false;
  const server = createServer((req, res) => {
    const url = new URL(req.url, 'http://localhost');
    const cookies = (req.headers.cookie || '').split(/;\s*/);
    const session = cookies.includes('qa-relay=fixture');
    const unrelated = cookies.includes('qa-sentinel=present');
    if (url.pathname === '/v1/state' && session) relaySeen = true;
    if (url.pathname === prefix + 'control') {
      control = unrelated;
      return res.writeHead(200, { 'Cache-Control': 'no-store' }).end();
    }
    const path = url.pathname.startsWith(prefix)
      ? url.pathname.slice(prefix.length) || 'index.html'
      : url.pathname;
    if (!url.pathname.startsWith(prefix) && !url.pathname.startsWith('/v1/'))
      return res.writeHead(404).end();
    if (builds.has(path))
      return res
        .writeHead(200, {
          'Content-Type': 'text/javascript',
          'Cache-Control': 'no-store',
        })
        .end(builds.get(path));
    if (path === 'redirect.js') return res.writeHead(302, { Location: '/v1/private' }).end();
    if (path === 'single-private.js' || path === 'uncacheable.js')
      return res
        .writeHead(200, {
          'Content-Type': 'text/javascript',
          'Cache-Control': path === 'single-private.js' ? 'private' : 'no-store',
        })
        .end('private');
    if (path === 'private.js')
      return res
        .writeHead(200, { 'Content-Type': 'text/javascript', 'Cache-Control': 'public' })
        .end('private');
    if (
      !files.has(path) ||
      req.method !== 'GET' ||
      req.headers['x-workspace-id'] ||
      req.headers.range ||
      (url.search && path !== 'index.html')
    ) {
      return res
        .writeHead(200, { 'Content-Type': 'text/javascript', 'Cache-Control': 'private, no-store' })
        .end('private');
    }
    fetched.push([path, session, unrelated]);
    const [mime, bytes] = files.get(path);
    const gzip = /\.(wasm|js)$/.test(path);
    res.writeHead(200, {
      'Content-Type': mime,
      'Cache-Control': 'no-cache',
      Vary: 'Accept-Encoding',
      ...(gzip ? { 'Content-Encoding': 'gzip' } : {}),
    });
    res.end(gzip ? gzipSync(bytes) : bytes);
  });
  await new Promise((ok, fail) => server.once('error', fail).listen(0, '127.0.0.1', ok));
  try {
    const origin = 'http://127.0.0.1:' + server.address().port;
    await context.route(
      (url) => url.origin !== origin,
      (route) => {
        bad.push('Unexpected nonlocal request');
        return route.abort();
      },
    );
    const page = await context.newPage();
    page.setDefaultTimeout(15_000);
    page.on('pageerror', (error) => errors.push(error.message));
    const root = origin + prefix;
    const marker = 'studio-gpui-' + root + '-';
    const keep = [
      'agent-studio-shell-original',
      'studio-gpui-' + origin + '/-before',
      marker + 'child/-other',
      'studio-fonts-' + origin + '/elsewhere/',
    ];
    await page.goto(root + '?qa=1#conversation=' + chat);
    await page.waitForFunction(() => window.events?.some((e) => e.open));
    assert.equal(await page.evaluate(() => driver.supported()), false);
    assert.equal(
      await page.evaluate(() => events.find((e) => e.open).open),
      '#conversation=' + chat,
    );
    await page.evaluate(() => driver.clear());
    assert.equal(page.url(), root + '?qa=1');
    await page.evaluate(
      async ({ keep, marker }) => {
        for (const name of [...keep, marker + 'old'])
          await (await caches.open(name)).put('./app.js', new Response('unrelated'));
        document.cookie = 'qa-sentinel=present; path=/; SameSite=Lax';
        // Windows WebKit's fetch can attach an unrelated root-scope cookie
        // even with credentials omitted. Check the browser's independent
        // credential-omitting baseline and the relay's actual /v1 scope.
        await fetch('./control', { credentials: 'omit' });
      },
      { keep, marker },
    );
    await context.addCookies([
      {
        name: 'qa-relay',
        value: 'fixture',
        domain: '127.0.0.1',
        path: '/v1',
        httpOnly: true,
        sameSite: 'Strict',
      },
    ]);
    fetched.length = 0;
    await page.evaluate(() => navigator.serviceWorker.register('./sw.js'));
    await page.waitForFunction(() => navigator.serviceWorker.controller?.state === 'activated');
    assert.ok(fetched.length >= files.size);
    assert.deepEqual(
      fetched.filter(([, session]) => session).map(([path]) => path),
      [],
      'service worker shell fetch sent a relay cookie',
    );
    assert.equal(typeof control, 'boolean');
    if (control) {
      assert.equal(process.platform, 'win32');
      assert.equal(context.browser().browserType().name(), 'webkit');
      console.log(
        'Windows WebKit attached a root cookie even to the independent omit control. Relay cookies remained scoped to /v1.',
      );
    }
    assert.deepEqual(
      fetched.filter(([, , cookie]) => cookie && !control).map(([path]) => path),
      [],
      'service worker sent extra cookies',
    );
    const cache = () =>
      page.evaluate(
        async ({ keep, marker }) => {
          const names = await caches.keys();
          if (names.includes(marker + 'old')) throw Error('Old shell survived.');
          for (const name of keep) {
            if (!names.includes(name)) throw Error('Sibling cache was removed.');
            const other = await caches.match('./app.js', { cacheName: name });
            if (!other || (await other.text()) !== 'unrelated')
              throw Error('Sibling cache was replaced.');
          }
          const list = [];
          for (const name of names.filter((n) => n.startsWith(marker) && !keep.includes(n))) {
            const entries = await (await caches.open(name)).keys();
            for (const entry of entries) list.push(entry.url);
          }
          return list.sort();
        },
        { keep, marker },
      );
    const expected = [...files.keys()].map((name) => root + name).sort();
    assert.deepEqual(await cache(), expected);
    const replies = await page.evaluate(() =>
      Promise.all(
        [
          fetch('/v1/state'),
          fetch('./private.js'),
          fetch('./app.js?key=test'),
          fetch('./app.js', { method: 'POST', body: 'body' }),
          fetch('./app.js', { headers: { 'X-Workspace-Id': 'synthetic' } }),
          fetch('./app.js', { headers: { Range: 'bytes=0-3' } }),
        ].map(async (value) => (await value).text()),
      ),
    );
    assert.deepEqual(replies, Array(6).fill('private'));
    assert.equal(relaySeen, true, 'The relay fixture did not receive the scoped cookie.');
    for (const path of [
      'mismatch.js',
      'jump.js',
      'private-cache.js',
      'private-only.js',
      'no-store.js',
    ]) {
      const state = await page.evaluate(async (file) => {
        const reg = await navigator.serviceWorker.ready;
        const changed = new Promise((resolve) => {
          reg.addEventListener(
            'updatefound',
            () => {
              const sw = reg.installing;
              if (!sw) return resolve('redundant');
              const check = () => {
                if (sw.state !== 'installing') resolve(sw.state);
              };
              sw.addEventListener('statechange', check);
              check();
            },
            { once: true },
          );
        });
        await navigator.serviceWorker.register('./' + file);
        return Promise.race([
          changed,
          new Promise((resolve) => setTimeout(() => resolve('timeout'), 10_000)),
        ]);
      }, path);
      assert.equal(state, 'redundant', path);
      assert.deepEqual(await cache(), expected);
    }
    // Remove the local server entirely. On Windows WebKit the network
    // emulation switch can reject navigation before the worker sees it.
    server.closeAllConnections();
    await new Promise((resolve) => server.close(resolve));
    await assert.rejects(fetch(root));
    await page.reload();
    await page.waitForFunction(() => !!window.driver);
    await page.evaluate((id) => {
      location.hash = '#workflow=' + id;
    }, flow);
    await page.waitForFunction(() => events.some((e) => e.open));
    assert.equal(await page.evaluate(() => events.find((e) => e.open).open), '#workflow=' + flow);
    await page.evaluate(() => {
      driver.stop();
      window.dispatchEvent(new Event('blur'));
      window.dispatchEvent(new Event('hashchange'));
    });
    assert.equal(await page.evaluate(() => events.filter((e) => e.open).length), 1);
    assert.deepEqual(await cache(), expected);
    assert.deepEqual(errors, []);
    assert.deepEqual(bad, []);
  } finally {
    if (server.listening) {
      server.closeAllConnections();
      await new Promise((resolve) => server.close(resolve));
    }
  }
}
