// Run after web/build.mjs. Advance one signed-in Viewer and a second controlled
// tab between two complete builds. Change only static bytes in this loopback
// server. No installed PWA, production service worker or external relay.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createHash, randomUUID } from 'node:crypto';
import { setTimeout as pause } from 'node:timers/promises';
import { chromium, webkit } from 'playwright';
import { integrity } from '../alerts/build.mjs';
import { fixture, testDevice } from '../relay-client/tests/fixture.mjs';
import { listen } from '../web/serve.mjs';
import { launch, phone } from './phone.mjs';

const base = '/suite/gpui/';
const built = (name) => readFileSync(new URL('../target/web/' + name, import.meta.url), 'utf8');
const oldHtml = built('index.html');
const html = oldHtml.replace('<html lang="en">', '<html lang="en" data-upgrade="second">');
assert.notEqual(html, oldHtml);
const source = built('sw.js');
const original = source.match(/const version = prefix \+ '([0-9a-f]{64})';/)[1];
const version = createHash('sha256').update(source).update(html).digest('hex');
const worker = source
  .replace(original, version)
  .replace(integrity('index.html', oldHtml), integrity('index.html', html));
assert(worker.includes(integrity('index.html', html)));

async function until(observe, description) {
  for (const end = Date.now() + 50000; Date.now() < end;) {
    if (await observe()) return;
    await pause(125);
  }
  throw Error(description);
}

async function exercise(engine) {
  let updated = false;
  let staticOffline = false;
  const webServer = await listen(0, '127.0.0.1', undefined, base);
  const [web] = webServer.listeners('request');
  webServer.removeListener('request', web);
  const relay = await fixture({
    webServer,
    serve(req, res) {
      const path = req.url.split('?', 1)[0];
      if (path === '/observer.html' || path === base + 'holding.html')
        return res
          .writeHead(200, { 'Content-Type': 'text/html' })
          .end('<!doctype html><title>Observer</title>');
      if (staticOffline) return res.writeHead(503).end();
      if (updated && (path === base || path === base + 'index.html' || path === base + 'sw.js')) {
        const script = path.endsWith('sw.js');
        return res
          .writeHead(200, {
            'Content-Type': script ? 'text/javascript' : 'text/html',
            'Cache-Control': 'no-cache',
          })
          .end(script ? worker : html);
      }
      return web(req, res);
    },
  });
  const browser = await launch(engine);
  try {
    const { call } = testDevice(relay);
    const id = randomUUID();
    const stamp = new Date().toISOString();
    await call('v1/state/patch', {
      revision: 0,
      upsert: [
        {
          id,
          title: 'Private fixture chat',
          createdAt: stamp,
          updatedAt: stamp,
          settings: { provider: 'codex', model: 'fixture', reasoning: 'medium', instructions: '' },
          messages: [
            {
              id: randomUUID(),
              role: 'assistant',
              status: 'complete',
              createdAt: stamp,
              blocks: [{ type: 'markdown', text: 'Retain this conversation through the update.' }],
            },
          ],
        },
      ],
    });
    const scope = relay.origin + base;
    const prefix = 'studio-gpui-' + scope + '-';
    const keep = [
      'agent-studio-shell-current',
      prefix + 'child/-kept',
      'studio-gpui-' + relay.origin + '/-kept',
    ];
    const context = await browser.newContext(phone);
    const errors = [];
    await context.route(
      (url) => url.origin !== relay.origin,
      (route) => {
        errors.push('Unexpected external request');
        return route.abort();
      },
    );
    context.on('page', (p) => p.on('pageerror', (e) => errors.push(e.name)));
    await context.addInitScript(() =>
      Object.defineProperty(navigator, 'standalone', { value: true }),
    );
    const observer = await context.newPage();
    await observer.goto(relay.origin + '/observer.html');
    await observer.evaluate(async (names) => {
      for (const name of names)
        await (await caches.open(name)).put('/retained', new Response('kept'));
    }, keep);
    const app = scope + '?qa=1';
    let page = await context.newPage();
    const state = () => page.evaluate(() => window.studioFrame);
    const frame = async (predicate, description) => {
      let current;
      await until(async () => {
        current = await state();
        if (errors.length) throw Error(errors.join(', '));
        return current && predicate(current);
      }, description);
      return current;
    };
    const press = async (key) => {
      const f = await frame((s) => s.controls?.[key], 'Locate ' + key);
      const [x, y, w, h] = f.controls[key];
      assert(w > 0 && h > 0);
      await page.touchscreen.tap(x + w / 2, y + h / 2);
    };
    const open = async () => {
      const f = await frame(
        (s) => s.ready && s.chats === 1 && s.relay === 'Connected',
        'Verify workspace',
      );
      if (f.messages !== 1) {
        await press('open-nav');
        await press('open-' + id);
      }
      await frame((s) => !s.drawer && s.messages === 1 && s.controls.submit, 'Open chat');
    };
    const shellCaches = async () => {
      const keys = await observer.evaluate(
        async ({ keep, scope, prefix }) => {
          const names = await caches.keys();
          for (const name of keep) {
            if (!names.includes(name)) throw Error('Sibling cache removed');
            const retained = await caches.match('/retained', { cacheName: name });
            if ((await retained?.text()) !== 'kept') throw Error('Sibling cache replaced');
          }
          const list = names.filter((n) => !keep.includes(n) && n.startsWith(prefix));
          for (const name of list) {
            const cache = await caches.open(name);
            for (const req of await cache.keys()) {
              const url = new URL(req.url);
              if (!url.href.startsWith(scope) || url.search || url.hash)
                throw Error('Unexpected shell cache entry');
            }
          }
          return list.map((name) => name.slice(prefix.length)).sort();
        },
        { keep, scope, prefix },
      );
      return keys;
    };
    await page.goto(app);
    const login = await frame(
      (s) => !s.ready && s.relay === 'Disconnected' && s.controls?.pair,
      'Sign-in',
    );
    assert(!login.controls.install && !login.controls.submit && !login.controls['open-nav']);
    await page.waitForFunction(() => navigator.serviceWorker.controller?.state === 'activated');
    const manifest = await page.evaluate(async () => {
      const icon = document.querySelector('link[rel=apple-touch-icon]');
      const url = document.querySelector('link[rel=manifest]').href;
      const data = await (await fetch(url)).json();
      return {
        url,
        apple: icon.href,
        display: data.display,
        scopes: [data.scope, data.id, data.start_url].map((s) => new URL(s, url).href),
      };
    });
    assert.deepEqual(manifest, {
      url: scope + 'manifest.webmanifest',
      apple: scope + 'apple-touch-icon.png',
      display: 'standalone',
      scopes: [scope, scope, scope],
    });
    if (engine === chromium) {
      const client = await context.newCDPSession(page);
      const { installabilityErrors } = await client.send('Page.getInstallabilityErrors');
      assert.deepEqual(installabilityErrors, []);
      await client.detach();
    }
    assert.deepEqual(await shellCaches(), [original]);
    const [x, y, w] = login.controls.pair;
    await page.touchscreen.tap(x + w / 2, y - 29);
    await page.keyboard.insertText(relay.key);
    await pause(170);
    await press('pair');
    await open();
    if ((await state()).controls.expand) {
      await press('expand');
      await frame((s) => !s.controls.expand, 'Expand composer');
    }
    const draft = 'Unsent draft through a Viewer update';
    const [, top] = (await state()).controls.submit;
    await page.touchscreen.tap(105, top - 29);
    await page.keyboard.insertText(draft);
    await frame((s) => s.draft === draft.length && !s.saving, 'Save draft');
    const onRelay = async () =>
      (await call('v1/drafts/read', { since: 0 })).drafts.some(
        (d) => d.key === 'chat:' + id && d.text === draft,
      );
    await until(onRelay, 'Sync draft');
    const paired = relay.counts.get('POST /v1/browser-session');
    assert.equal(paired, 1);
    const installation = await page.evaluate(() => localStorage.getItem('studio-gpui.device'));
    assert(installation);

    const sibling = await context.newPage();
    await sibling.goto(scope + 'holding.html');
    await sibling.waitForFunction(() => navigator.serviceWorker.controller?.state === 'activated');
    await page.bringToFront();
    updated = true;
    await page.evaluate(async () => {
      const registration = await navigator.serviceWorker.ready;
      await registration.update();
    });
    const waiting = (p) =>
      p.evaluate(async () => {
        const reg = await navigator.serviceWorker.ready;
        return reg.active?.state === 'activated' && reg.waiting?.state === 'installed';
      });
    await until(() => waiting(page), 'Complete update with the old application in use');
    assert.deepEqual(await shellCaches(), [original, version].sort());
    const retained = (p) =>
      p.evaluate(
        async () => !(await (await fetch('./index.html')).text()).includes('data-upgrade="second"'),
      );
    assert(await retained(page));
    assert.equal((await state()).draft, draft.length);
    await page.close();
    await sibling.bringToFront();
    assert(await waiting(sibling));
    assert(await retained(sibling));
    await sibling.close();
    await observer.bringToFront();
    await until(
      () =>
        observer.evaluate(async (scope) => {
          const reg = await navigator.serviceWorker.getRegistration(scope);
          return reg?.active?.state === 'activated' && !reg.waiting && !reg.installing;
        }, scope),
      'Activate when the last controlled window closes',
    );
    assert.deepEqual(await shellCaches(), [version]);

    // Force a fresh launch from the new static cache. The relay is down, so
    // the previously authenticated workspace must remain inaccessible until
    // the actual 1.x browser session is checked again.
    staticOffline = true;
    relay.offline = true;
    await relay.restart();
    page = await context.newPage();
    await page.goto(app);
    assert.equal(await page.evaluate(() => document.documentElement.dataset.upgrade), 'second');
    const privateGate = await frame(
      (s) => !s.ready && s.relay === 'Reconnecting',
      'Block cached workspace during outage',
    );
    assert.equal(privateGate.chats, 0);
    assert.equal(privateGate.messages, 0);
    assert.equal(privateGate.draft, 0);
    assert(!privateGate.controls['open-nav'] && !privateGate.controls.submit);
    // Session verification can recover before the lightweight revision
    // probe. Restoring private data still has to wait for both checks.
    const probes = relay.counts.get('GET /v1/state/revision') ?? 0;
    relay.fault = 'unavailable-session';
    relay.offline = false;
    await until(
      () => relay.counts.get('GET /v1/state/revision') >= probes + 2,
      'Automatically recover the session and retry the unavailable revision endpoint',
    );
    await frame(
      (s) =>
        !s.ready &&
        s.relay === 'Reconnecting' &&
        !s.chats &&
        !s.messages &&
        !s.draft &&
        !s.controls['open-nav'] &&
        !s.controls.submit,
      'Keep the earlier workspace private through a partial recovery',
    );
    relay.fault = '';
    await open();
    assert(
      await page.evaluate((id) => localStorage.getItem('studio-gpui.device') === id, installation),
    );
    await frame((s) => s.draft === draft.length, 'Restore the draft after workspace verification');
    assert(await onRelay());
    relay.offline = true;
    await frame(
      (s) => s.ready && s.relay === 'Reconnecting' && s.controls['reconnect-viewer'],
      'Show unavailable server while preserving the open chat',
    );
    await page.evaluate(() => {
      Object.defineProperty(navigator, 'onLine', { configurable: true, value: false });
      window.dispatchEvent(new Event('offline'));
    });
    await frame(
      (s) =>
        s.ready &&
        s.sync.install.offline &&
        !s.controls['reconnect-viewer'] &&
        s.messages === 1 &&
        s.draft === draft.length,
      'Keep the edit while the phone has no network',
    );
    await page.evaluate(() => {
      delete navigator.onLine;
      window.dispatchEvent(new Event('online'));
    });
    await frame(
      (s) => !s.sync.install.offline && s.controls['reconnect-viewer'],
      'Restore the action after the network returns',
    );
    await press('reconnect-viewer');
    await frame((s) => s.page === 'Connections', 'Reconnect action visits Connections');
    relay.offline = false;
    await frame((s) => s.relay === 'Connected', 'Resume online');
    await press('exit-connections');
    await frame(
      (s) => s.page === 'Chats' && s.draft === draft.length && s.messages === 1,
      'Keep the active conversation through reconnect',
    );
    assert.equal(relay.counts.get('POST /v1/browser-session'), paired);
    assert(!relay.counts.get('POST /v1/jobs'));
    await press('open-nav');
    await press('connections');
    await press('relay-configure');
    await press('sign-out');
    const loginOnly = () =>
      frame(
        (s) =>
          !s.ready &&
          s.relay === 'Disconnected' &&
          s.controls.pair &&
          !s.controls.submit &&
          !s.controls['open-nav'] &&
          !s.controls.install &&
          !s.panel &&
          !s.draft &&
          !s.chats &&
          !s.messages,
        'Stay outside the private workspace after signing out',
      );
    await loginOnly();
    await page.reload();
    await loginOnly();
    assert.equal(relay.counts.get('DELETE /v1/browser-session'), 1);
    assert.equal(relay.counts.get('POST /v1/browser-session'), 1);
    assert.deepEqual(await shellCaches(), [version]);
    assert.deepEqual(errors, []);
    console.log(
      engine.name(),
      'passed waiting worker, last-tab activation, offline startup, verified session and draft restoration',
    );
  } finally {
    await browser.close();
    await relay.close();
  }
}

for (const engine of [chromium, webkit]) {
  if (process.env.STUDIO_TEST_WEB && process.env.STUDIO_TEST_WEB !== engine.name()) continue;
  await exercise(engine);
}
