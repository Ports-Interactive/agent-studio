// A real wasm-bindgen build running on isolated Chromium and WebKit origins. No browser
// profile, installed application, provider login, physical device or push service is used.
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { readFileSync, existsSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { execFileSync } from 'node:child_process';
import { join } from 'node:path';
import { chromium, webkit } from 'playwright';
import { fixture, testDevice } from './fixture.mjs';
import { handoffCase, oldSource } from './handoff.mjs';
import { photoCase } from './photos.mjs';
import { pagingRace } from './paging.mjs';
import { signIns } from './sign-ins.mjs';

const cwd = fileURLToPath(new URL('../', import.meta.url));
const out = join(cwd, 'target', 'browser-check');
const run = (command, args) => execFileSync(command, args, { cwd, stdio: 'inherit' });
if (!process.argv.includes('--built')) {
  const installed = join(
    cwd,
    '..',
    'target',
    'web-tools',
    'bin',
    process.platform === 'win32' ? 'wasm-bindgen.exe' : 'wasm-bindgen',
  );
  const bindgen = process.env.WASM_BINDGEN ?? (existsSync(installed) ? installed : 'wasm-bindgen');
  const target = 'wasm32-unknown-unknown';
  run('cargo', ['build', '--locked', '--target', target, '--example', 'relay_browser']);
  const root = JSON.parse(
    execFileSync('cargo', ['metadata', '--locked', '--no-deps', '--format-version=1'], { cwd }),
  ).target_directory;
  run(bindgen, [
    '--target',
    'web',
    '--out-dir',
    out,
    '--out-name',
    'relay',
    join(root, target, 'debug', 'examples', 'relay_browser.wasm'),
  ]);
}
const files = new Map([
  ['/legacy.js', ['text/javascript', oldSource()]],
  ['/', ['text/html', '<!doctype html><meta charset="utf-8"><title>Isolated relay tests</title>']],
  ['/relay.js', ['text/javascript', readFileSync(join(out, 'relay.js'))]],
  ['/relay_bg.wasm', ['application/wasm', readFileSync(join(out, 'relay_bg.wasm'))]],
]);
function serve(req, res) {
  if (!files.has(req.url)) return res.writeHead(404).end();
  const [mime, body] = files.get(req.url);
  res
    .writeHead(200, {
      'content-type': mime,
      'cache-control': 'no-store',
      'content-security-policy':
        "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; connect-src 'self'; object-src 'none'",
    })
    .end(body);
}

const message = () => ({
  id: randomUUID(),
  role: 'assistant',
  status: 'complete',
  createdAt: new Date().toISOString(),
  blocks: [
    { type: 'activity', text: 'read fixture' },
    { type: 'markdown', text: 'Answer 世界' },
  ],
});
const chat = (title) => ({
  id: randomUUID(),
  title,
  createdAt: new Date().toISOString(),
  updatedAt: new Date().toISOString(),
  settings: { provider: 'codex', model: 'example', reasoning: 'medium', instructions: '' },
  messages: [message()],
});
async function open(context, server) {
  const page = await context.newPage();
  await page.goto(server.origin);
  await page.evaluate(async () => {
    const wasm = await import('/relay.js');
    await wasm.default();
    window.openRelay = async (key) => {
      try {
        window.view = await wasm.open(key);
        return 'ready';
      } catch (error) {
        return String(error);
      }
    };
  });
  return page;
}
const login = (page, key = '') => page.evaluate((key) => window.openRelay(key), key);
const call = (page, method, ...args) =>
  page.evaluate(([method, args]) => window.view[method](...args), [method, args]);
const keys = (page) =>
  page.evaluate(
    () =>
      new Promise((resolve, reject) => {
        const open = indexedDB.open('studio-gpui.relay');
        open.onerror = () => reject('open failed');
        open.onsuccess = () => {
          const db = open.result;
          const op = db.transaction('workspace').objectStore('workspace').getAllKeys();
          op.onsuccess = () => {
            db.close();
            resolve(op.result);
          };
          op.onerror = () => reject('read failed');
        };
      }),
  );

// A WebKit document leaving the page can throw before returning a fetch
// Promise. Neither failure mode may trap the WASM task or end the session.
async function interruptedRevision(page) {
  for (const synchronous of [false, true]) {
    let trap;
    const uncaught = new Promise((_, reject) => {
      trap = (error) => reject(error);
      page.on('pageerror', trap);
    });
    try {
      const result = page.evaluate(async (sync) => {
        const original = window.fetch;
        let interrupted = 0;
        window.fetch = function (...args) {
          const url = args[0]?.url ?? args[0];
          if (new URL(url, location.href).pathname === '/v1/state/revision') {
            interrupted++;
            const error = new TypeError('Synthetic aborted navigation');
            if (sync) throw error;
            return Promise.reject(error);
          }
          return original.apply(this, args);
        };
        try {
          const status = await window.view.poll().then(
            () => 'success',
            (error) => String(error),
          );
          return { status, interrupted };
        } finally {
          window.fetch = original;
        }
      }, synchronous);
      assert.deepEqual(await Promise.race([result, uncaught]), {
        status: 'Network',
        interrupted: 1,
      });
      assert.equal(await call(page, 'connected'), true);
      assert.equal(await call(page, 'count'), 2);
      assert.equal(await call(page, 'poll'), 1);
      assert.equal(await call(page, 'count'), 2);
    } finally {
      page.off('pageerror', trap);
    }
  }
}
async function journey(engine) {
  const server = await fixture({ serve });
  let browser;
  try {
    browser = await engine.launch();
    const ctx = await browser.newContext({
      viewport: { width: 390, height: 844 },
      isMobile: true,
      hasTouch: true,
    });
    await ctx.route('**/*', (route) =>
      new URL(route.request().url()).origin === server.origin ? route.continue() : route.abort(),
    );
    const host = testDevice(server);
    const one = chat('One');
    const two = chat('Two');
    const connection = randomUUID();
    const initial = { revision: 0, upsert: [one, two] };
    await host.call('v1/state/patch', initial);
    const a = await open(ctx, server);
    assert.equal(await login(a), 'SignedOut');
    assert.equal(await login(a, 'invalid-key'.repeat(4)), 'IncorrectKey');
    assert.equal(await login(a, server.key), 'ready');
    const device = await call(a, 'device');
    assert.equal(await call(a, 'workspace'), 'owner');
    assert.equal(await call(a, 'light'), true);
    assert.equal(await call(a, 'poll'), 2);
    assert.equal(await call(a, 'count'), 2);
    await interruptedRevision(a);
    assert.equal(await call(a, 'restored', one.id), true);
    assert.equal(await call(a, 'picture'), true);
    assert.equal(await call(a, 'notifications', randomUUID(), one.id), true);
    assert.equal(await a.evaluate(() => document.cookie), '');
    assert.deepEqual(await a.evaluate(() => Object.keys(localStorage).sort()), [
      'studio-gpui.device',
      'studio-gpui.session',
    ]);
    assert.deepEqual(
      await keys(a),
      [':chat:' + one.id, ':chat:' + two.id, ':index', ':session'].sort(),
    );
    const status = {
      environmentId: host.environment,
      running: [],
      connections: [
        {
          connectionId: connection,
          installed: true,
          auth: 'ready',
          detail: 'Fixture',
          version: null,
        },
      ],
    };
    await host.call('v1/heartbeat', status);
    assert.equal(await call(a, 'beats', host.environment, connection), true);
    const run = randomUUID();
    await call(a, 'submit', run, host.environment, connection);
    const [job] = await host.call('v1/jobs');
    assert.equal(job.id, run);
    const events = [{ kind: 'text', text: 'Reply 🌎' }];
    const running = { status: 'running', events };
    await host.call('v1/jobs/' + run, running, 'PUT');
    assert.equal(await call(a, 'reply', run), 'Reply 🌎');
    assert.equal(await call(a, 'cancel', run), true);
    const stopped = await host.call('v1/jobs/' + run, { ...running, status: 'cancelled' }, 'PUT');
    assert.equal(stopped.cancel, true);
    assert.equal(server.counts.get('POST /v1/jobs'), 1);

    const draft = 'chat:' + one.id;
    const long = 'Hello 🌍\n'.repeat(16_384);
    await call(a, 'edit', draft, long);
    await call(a, 'save');
    assert.equal(await call(a, 'get_pref', ':session'), undefined);
    await call(a, 'set_pref', ':session', long);
    assert.ok((await call(a, 'get_pref', ':session')) === long);
    await call(a, 'set_pref', ':session', undefined);
    assert.equal(await call(a, 'get_pref', ':session'), undefined);
    await call(a, 'set_pref', ':index', long);
    await call(a, 'poll');
    const cleared = 'scratch:' + randomUUID();
    await call(a, 'edit', cleared, 'Send from this device');
    await call(a, 'edit', draft, 'Before replacing this text');
    await call(a, 'poll');
    server.snapshotDrafts();
    await call(a, 'edit', cleared, '');
    await call(a, 'edit', draft, long);
    await call(a, 'poll');
    const readDrafts = async () => (await host.call('v1/drafts/read', { since: 0 })).drafts;
    const held = await readDrafts();
    assert(held.find((item) => item.key === cleared)?.cleared);
    assert(held.find((item) => item.key === draft)?.text === long);
    for (const reset of ['backup', 'empty']) {
      const writes = () => server.counts.get('POST /v1/drafts/write');
      const before = writes();
      await server.resetDrafts(reset);
      if (reset === 'empty') {
        server.fault = 'lose-draft';
        await assert.rejects(call(a, 'poll'), /503/);
      }
      await call(a, 'poll');
      assert.deepEqual(await readDrafts(), held);
      assert.equal(await call(a, 'draft', cleared), undefined);
      assert.ok((await call(a, 'draft', draft)) === long);
      const reads = server.counts.get('POST /v1/drafts/read');
      for (let i = 0; i < 3; i++) await call(a, 'poll');
      assert.equal(writes(), before + 1);
      assert.equal(server.counts.get('POST /v1/drafts/read'), reads);
    }
    await server.restart();
    server.offline = true;
    const b = await open(ctx, server);
    assert.equal(await login(b), 'Http(503)');
    assert.equal(await call(a, 'connected'), true);
    server.offline = false;
    assert.equal(await login(b), 'ready');
    assert.equal(await call(b, 'device'), device);
    assert.ok((await call(b, 'get_pref', ':index')) === long);
    assert.equal(await call(b, 'count'), 2);
    assert.ok((await call(b, 'draft', draft)) === long);
    const before = server.counts.get('POST /v1/state/chats');
    await call(b, 'poll');
    assert.equal(server.counts.get('POST /v1/state/chats'), before);
    assert.equal(server.counts.get('POST /v1/jobs'), 1);

    // A competing tab edits an unrelated conversation and draft while disconnected.
    server.offline = true;
    const first = chat('A offline');
    const second = chat('B offline');
    await call(a, 'put', JSON.stringify(first));
    await call(a, 'edit', 'scratch:' + first.id, 'draft A');
    await call(a, 'save');
    await call(b, 'put', JSON.stringify(second));
    await call(b, 'edit', 'scratch:' + second.id, 'draft B');
    await call(b, 'save');
    assert.equal(await call(b, 'count'), 4);
    server.offline = false;
    const c = await open(ctx, server);
    assert.equal(await login(c), 'ready');
    assert.equal(await call(c, 'pending'), true);
    assert.equal(await call(c, 'draft', 'scratch:' + first.id), 'draft A');
    assert.equal(await call(c, 'draft', 'scratch:' + second.id), 'draft B');
    assert.equal(await call(c, 'count'), 4);
    await call(c, 'poll');
    assert.equal(await call(c, 'pending'), false);
    const remote = await host.call('v1/state/manifest');
    assert.equal(Object.keys(remote.chats).length, 4);
    assert.equal(server.counts.get('GET /v1/state'), undefined);
    assert.equal(server.counts.get('POST /v1/jobs'), 1);

    // A new workspace must not see the previous one's chats or revive an old tab.
    await host.call('v1/heartbeat', status);
    const oldLogin = randomUUID();
    await call(a, 'start_login', oldLogin, host.environment, connection);
    const privateUser = await host.call('v1/workspace-admin/workspaces', {
      name: 'Isolated member',
      role: 'member',
    });
    assert.equal(await login(c, privateUser.token), 'ready');
    assert.equal(await call(c, 'workspace'), privateUser.workspace.id);
    assert.equal(await call(c, 'count'), 0);
    assert.equal(await call(c, 'draft', draft), undefined);
    assert.equal(await call(c, 'get_pref', ':index'), undefined);
    await a.waitForFunction(() => window.view.notified());
    assert.equal(await call(a, 'connected'), false);
    await assert.rejects(call(a, 'save'), /SignedOut/);
    await assert.rejects(call(a, 'get_pref', ':index'), /SignedOut/);
    await assert.rejects(call(b, 'set_pref', ':index', 'stale'), /SignedOut/);
    // Retiring an old tab may not cancel jobs or revoke the newer session.
    await call(a, 'disconnect');
    assert.equal(server.counts.has('POST /v1/jobs/' + oldLogin + '/cancel'), false);
    assert.equal((await host.call('v1/jobs/' + oldLogin)).cancel, false);
    assert.equal(await call(c, 'connected'), true);
    await host.call('v1/jobs/' + oldLogin + '/cancel', {});
    assert.deepEqual(await keys(c), [':session']);
    await call(c, 'edit', 'scratch:' + first.id, 'member only');
    await call(c, 'set_pref', 'test', 'member only');
    await call(c, 'poll');
    await host.call('v1/workspace-admin/workspaces/' + privateUser.workspace.id + '/rotate', {});
    await assert.rejects(call(c, 'poll'), /SignedOut/);
    assert.deepEqual(await keys(c), []);
    assert.equal(await login(c), 'SignedOut');

    assert.equal(await login(c, server.key), 'ready');
    await call(c, 'poll');
    assert.equal(await call(c, 'count'), 4);
    assert.equal(await call(c, 'draft', 'scratch:' + first.id), 'draft A');
    await call(c, 'set_pref', 'test', 'owner only');
    // An authenticated response with the wrong server id retires the same
    // browser binding as an explicit session revocation.
    server.fault = 'changed-instance';
    await assert.rejects(call(c, 'poll'), /Replaced/);
    assert.deepEqual(await keys(c), []);
    assert.equal(await login(c), 'SignedOut');
    assert.equal(await login(c, server.key), 'ready');
    await call(c, 'poll');
    assert.equal(await call(c, 'count'), 4);
    await call(c, 'set_pref', 'test', 'owner only');
    await server.replacement(true);
    await assert.rejects(call(c, 'poll'), /SignedOut|Replaced/);
    assert.deepEqual(await keys(c), []);
    assert.equal(await login(c, server.key), 'ready');
    assert.equal(await call(c, 'device'), device);
    // Even a newly created, empty server needs one revision probe.
    assert.equal(await call(c, 'poll'), 1);
    assert.equal(await call(c, 'count'), 0);
    assert.deepEqual((await testDevice(server).call('v1/state/manifest')).chats, {});
    assert.equal(await call(c, 'draft', 'scratch:' + first.id), undefined);
    assert.equal(await call(c, 'get_pref', 'test'), undefined);
    await server.replacement(false);
    await assert.rejects(call(c, 'poll'), /SignedOut|Replaced/);
    assert.deepEqual(await keys(c), []);
    assert.equal(await login(c, server.key), 'ready');
    await call(c, 'poll');
    assert.equal(await call(c, 'count'), 4);
    await signIns({ server, page: c, sibling: a, login, call, keys, host, status, connection });
    assert.equal(await login(c), 'SignedOut');
    assert.deepEqual(await keys(c), []);
    await ctx.close();
    const transfer = await fixture({ serve });
    try {
      const fresh = await browser.newContext({
        viewport: { width: 390, height: 844 },
        isMobile: true,
        hasTouch: true,
      });
      await fresh.route('**/*', (route) =>
        new URL(route.request().url()).origin === transfer.origin
          ? route.continue()
          : route.abort(),
      );
      const previous = chat('Before review');
      await testDevice(transfer).call('v1/state/patch', { revision: 0, upsert: [previous] });
      const page = await open(fresh, transfer);
      assert.equal(await login(page, transfer.key), 'ready');
      await call(page, 'poll');
      await call(page, 'save');
      await handoffCase({ page, server: transfer, id: previous.id, call, login, open });
      await photoCase({ page, server: transfer, call, login, chat });
      await pagingRace({ page, server: transfer, call, login, chat, open });
      await fresh.close();
    } finally {
      await transfer.close();
    }
    console.log(
      engine.name(),
      'passed pairing, private sessions, jobs, offline caches, 1.x changes, inline images, concurrent pages, edits, removals and sign-out',
    );
  } finally {
    await browser?.close();
    await server.close();
  }
}
for (const engine of [chromium, webkit]) await journey(engine);
