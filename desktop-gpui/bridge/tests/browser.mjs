// One real private v1 relay, native GPUI host and a same-origin WASM Controller.
// This harness uses the public channel API, without GPUI rendering or a live account.
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { existsSync, readFileSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium, webkit } from 'playwright';
import { fixture, testDevice } from '../../relay-client/tests/fixture.mjs';
import { desktop, until } from './desktop.mjs';

const cwd = fileURLToPath(new URL('../', import.meta.url));
const out = join(cwd, 'target', 'browser-check');
const target = 'wasm32-unknown-unknown';
const cargo = (...args) =>
  execFileSync('cargo', args, { cwd, encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'] });
const executable = cargo(
  'test',
  '--locked',
  '--no-run',
  '--test',
  'relay_host',
  '--message-format=json',
)
  .trim()
  .split('\n')
  .map((line) => JSON.parse(line))
  .find((item) => item.target?.name === 'relay_host' && item.executable)?.executable;
assert.ok(executable);
const root = JSON.parse(
  cargo('metadata', '--locked', '--no-deps', '--format-version=1'),
).target_directory;
const installed = join(
  cwd,
  '..',
  'target',
  'web-tools',
  'bin',
  process.platform === 'win32' ? 'wasm-bindgen.exe' : 'wasm-bindgen',
);
const bindgen = process.env.WASM_BINDGEN ?? (existsSync(installed) ? installed : 'wasm-bindgen');
cargo('build', '--locked', '--target', target, '--example', 'bridge_browser');
execFileSync(
  bindgen,
  [
    '--target',
    'web',
    '--out-dir',
    out,
    '--out-name',
    'bridge',
    join(root, target, 'debug', 'examples', 'bridge_browser.wasm'),
  ],
  { cwd, stdio: 'inherit' },
);
const assets = new Map([
  ['/', ['text/html', '<!doctype html><meta charset="utf-8"><title>Workspace fixture</title>']],
  ['/bridge.js', ['text/javascript', readFileSync(join(out, 'bridge.js'))]],
  ['/bridge_bg.wasm', ['application/wasm', readFileSync(join(out, 'bridge_bg.wasm'))]],
]);
function serve(req, res) {
  if (!assets.has(req.url)) return res.writeHead(404).end();
  const [mime, bytes] = assets.get(req.url);
  res
    .writeHead(200, {
      'content-type': mime,
      'cache-control': 'no-store',
      'content-security-policy':
        "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; connect-src 'self'; object-src 'none'",
    })
    .end(bytes);
}

async function tab(ctx, origin) {
  const page = await ctx.newPage();
  const pending = [];
  let failure;
  page.on('pageerror', (e) => {
    failure = e;
  });
  await page.goto(origin);
  await page.evaluate(async () => {
    const module = await import('/bridge.js');
    await module.default();
    window.view = module.viewer();
    window.inbox = [];
    void (async () => {
      try {
        while (true) window.inbox.push(JSON.parse(await window.view.next()));
      } catch (error) {
        window.inbox.push({ kind: 'error', message: String(error) });
      }
    })();
  });
  const act = (body) => page.evaluate((v) => window.view.act(JSON.stringify(v)), body);
  const wait = (kind, match = () => true) =>
    until(async () => {
      if (failure) throw failure;
      pending.push(...(await page.evaluate(() => window.inbox.splice(0))));
      const index = pending.findIndex((e) => e.kind === kind && match(e));
      if (index >= 0) return pending.splice(index, 1)[0];
      const error = pending.find((e) => e.kind === 'error');
      if (error) throw new Error('Viewer bridge: ' + error.message);
      return false;
    }, kind);
  const phase = (value) => wait('phase', (e) => e.value === value);
  const access = (write = false) =>
    page.evaluate((write) => window.view.administration(write), write);
  return { page, act, wait, phase, access, pending };
}

async function check(engine) {
  const server = await fixture({ serve });
  const writer = testDevice(server);
  let browser;
  let host;
  try {
    host = await desktop(server, executable);
    const { seed, connection, environment } = host;
    await until(async () => (await writer.call('v1/state/manifest')).chats[seed], 'first chat');
    browser = await engine.launch();
    const ctx = await browser.newContext({
      viewport: { width: 390, height: 844 },
      isMobile: true,
      hasTouch: true,
    });
    await ctx.route('**/*', (route) =>
      new URL(route.request().url()).origin === server.origin ? route.continue() : route.abort(),
    );
    const a = await tab(ctx, server.origin);
    await a.act({ op: 'restore' });
    await a.phase('Disconnected');
    await a.act({ op: 'pair', key: 'wrong'.repeat(8) });
    assert.ok((await a.phase('Disconnected')).detail);
    await a.act({ op: 'pair', key: server.key });
    const session = await a.wait('ready');
    assert.equal(session.workspace, 'owner');
    const defaults = (await a.wait('preferences')).value;
    assert.equal(await a.access(), 'visible');
    server.fault = 'no-administration';
    assert.equal(await a.access(), 'hidden');
    server.fault = 'administration-unavailable';
    assert.equal(await a.access(), 'unavailable');
    server.fault = 'normal';
    assert.deepEqual(defaults, {
      lastProvider: 'codex',
      modelByProvider: {},
      reasoningByProvider: {},
    });
    const preferences = {
      ...defaults,
      balanceAccounts: true,
      balanceExcludedConnections: [connection],
      modelByProvider: { codex: 'personal choice' },
      future: { active: true },
    };
    await a.phase('Connected');
    const initial = await a.wait('changes', (e) => e.upsert.some((chat) => chat.id === seed));
    const { meta } = initial;
    assert(!JSON.stringify(meta).includes('native device choice'));
    assert.equal(meta.fleet.connections[0].id, connection);
    assert.equal(initial.changesId, 0);
    const original = initial.upsert[0];
    assert.equal(original.messages[0].blocks.length, 1);
    assert.deepEqual(initial.kept[seed], [original.messages[0].id]);
    const heard = await a.wait('presence', (e) =>
      e.items.some((p) => p.environmentId === environment),
    );
    const computer = heard.items.find((p) => p.environmentId === environment);
    assert.equal(computer.online, true);
    assert.equal(computer.connections[0].auth, 'ready');
    assert.equal(
      heard.items.find((p) => p.environmentId === session.environment).connections.length,
      0,
    );
    await a.act({ op: 'hydrate', id: seed });
    const full = (await a.wait('full')).chat;
    assert.equal(full.messages[0].blocks[0].type, 'activity');
    await a.act({ op: 'hydrate', id: randomUUID() });
    assert.ok((await a.wait('failed')).message);
    const upload = randomUUID();
    await a.act({ op: 'upload', id: upload });
    const image = (await a.wait('response', (e) => e.id === upload)).result.Ok;
    assert.equal(image.mediaType, 'image/png');
    await a.act({ op: 'read', id: randomUUID(), hash: image.hash });
    assert.equal((await a.wait('image')).result.Ok, image.bytes);

    server.offline = true;
    const draft = 'chat:' + seed;
    await a.act({ op: 'draft', key: draft, text: 'One', revision: 10 });
    await a.act({ op: 'draft', key: draft, text: 'One\nTwo 🌱', revision: 11 });
    await a.act({ op: 'flush' });
    assert.equal((await a.wait('draftsSaved', (e) => e.revision >= 11)).revision, 11);
    const edit = { ...original, title: 'Offline chat rename' };
    await a.act({ op: 'publish', rows: [edit], meta, preferences, revision: 18 });
    assert.equal((await a.wait('saved')).revision, 18);
    await a.phase('Reconnecting');
    await a.page.close();
    const b = await tab(ctx, server.origin);
    await b.act({ op: 'restore' });
    await b.phase('Reconnecting');
    await server.restart();
    server.offline = false;
    assert.equal((await b.wait('ready')).environment, session.environment);
    assert.deepEqual((await b.wait('preferences')).value, preferences);
    await b.phase('Connected');
    const recovered = await b.wait('changes', (e) => e.upsert.some((c) => c.id === seed));
    assert.equal(recovered.upsert[0].title, edit.title);
    assert.equal(recovered.drafts[0].text, 'One\nTwo 🌱');
    const shared = await host.wait('changes', (e) => e.upsert.includes(seed));
    assert.ok(shared.changesId);
    await until(
      async () => (await host.read(seed)).saved?.title === edit.title,
      'edited title in native store',
    );
    assert.equal((await host.read(seed)).saved.messages[0].blocks[0].type, 'activity');
    const received = (e) => e.drafts.some((d) => d.key === draft && d.text === 'One\nTwo 🌱');
    const delivery = received(shared) ? shared : await host.wait('changes', received);
    assert.ok(received(delivery));
    const record = delivery.drafts.find((d) => d.key === draft);
    assert.equal(record.shared, record.updatedAt);

    const chat = { ...original, id: randomUUID(), messages: [], title: 'Browser turn' };
    const runId = await b.act({ op: 'run', rows: [edit, chat], meta, preferences, chat: chat.id });
    const started = await host.wait('follow', (e) => e.id === runId);
    assert.equal(started.chat, chat.id);
    assert.equal((await host.wait('finished', (e) => e.id === runId)).answer, 'Codex answer');
    const reply = await b.wait('event', (e) => e.id === runId && e.event.kind === 'text');
    assert.equal(reply.event.text, 'Codex answer');
    assert.equal((await b.wait('finished', (e) => e.id === runId)).result.Ok, 'complete');
    assert.equal(server.counts.get('POST /v1/jobs'), 1);
    const completed = await b.wait('changes', (e) =>
      e.upsert.some((c) => c.id === chat.id && c.messages.at(-1).status === 'complete'),
    );
    assert.equal(
      completed.upsert
        .find((c) => c.id === chat.id)
        .messages.at(-1)
        .blocks.at(-1).text,
      'Codex answer',
    );
    const release = randomUUID();
    await b.act({
      op: 'request',
      id: release,
      method: 'release',
      args: { connectionId: connection, conversationId: chat.id, closed: true },
    });
    const released = await b.wait('response', (e) => e.id === release);
    assert.ok('Ok' in released.result);
    const bad = randomUUID();
    await b.act({
      op: 'request',
      id: bad,
      method: 'models',
      args: { provider: 'codex', connectionId: randomUUID() },
    });
    assert.ok((await b.wait('response', (e) => e.id === bad)).result.Err);
    assert.equal(server.counts.get('POST /v1/jobs'), 2);
    const c = await tab(ctx, server.origin);
    await c.act({ op: 'restore' });
    await c.wait('ready');
    assert.deepEqual((await c.wait('preferences')).value, preferences);
    const remote = await writer.call('v1/state/meta');
    assert(!JSON.stringify(remote).includes('personal choice'));
    assert(!JSON.stringify(remote).includes('native device choice'));
    assert(!JSON.stringify(remote).includes('balanceAccounts'));
    let releaseAdministration, receivedAdministration;
    const blocked = new Promise((done) => {
      releaseAdministration = done;
    });
    const adminStarted = new Promise((done) => {
      receivedAdministration = done;
    });
    await c.page.route('**/v1/workspace-admin', async (route) => {
      const response = await route.fetch();
      receivedAdministration();
      await blocked;
      await route.fulfill({ response });
    });
    const delayed = c.access();
    await adminStarted;
    await b.act({ op: 'logout' });
    await b.phase('Disconnected');
    await c.phase('Disconnected');
    releaseAdministration();
    assert.equal(await delayed, 'denied');
    const d = await tab(ctx, server.origin);
    await d.act({ op: 'restore' });
    await d.phase('Disconnected');
    const member = await writer.call('v1/workspace-admin/workspaces', {
      name: 'New test workspace',
      role: 'member',
    });
    await d.act({ op: 'pair', key: member.token });
    assert.equal((await d.wait('ready')).workspace, member.workspace.id);
    assert.equal(await d.access(), 'hidden');
    assert.equal(await d.access(true), 'denied');
    assert.deepEqual((await d.wait('preferences')).value, defaults);
    await d.act({ op: 'logout' });
    await d.phase('Disconnected');
    await d.act({ op: 'pair', key: server.key });
    assert.equal((await d.wait('ready')).workspace, 'owner');
    assert.deepEqual((await d.wait('preferences')).value, defaults);
    // Damage the one local setting while keeping the binding and checkpoint.
    // Neither sign-out nor a storage wipe should be needed for recovery.
    const preference = (target, write, value) =>
      target.page.evaluate(
        async ({ write, value }) => {
          const db = await new Promise((resolve, reject) => {
            const op = indexedDB.open('studio-gpui.relay', 1);
            op.onsuccess = () => resolve(op.result);
            op.onerror = () => reject(op.error);
          });
          const tx = db.transaction('workspace', write ? 'readwrite' : 'readonly');
          const store = tx.objectStore('workspace');
          const key = ':preference:workspace-preferences.v1';
          const op = write ? store.put(value, key) : store.get(key);
          try {
            return await new Promise((resolve, reject) => {
              tx.oncomplete = () => resolve(op.result);
              tx.onabort = () => reject(tx.error);
            });
          } finally {
            db.close();
          }
        },
        { write, value },
      );
    await preference(d, true, 'invalid JSON');
    await d.page.close();
    const e = await tab(ctx, server.origin);
    await e.act({ op: 'restore' });
    assert.equal((await e.wait('ready')).workspace, 'owner');
    assert.deepEqual((await e.wait('preferences')).value, defaults);
    await e.phase('Connected');
    assert.equal(await preference(e, false), undefined);
    await e.wait('changes', (item) => item.upsert.some((row) => row.id === chat.id));
    const other = { ...defaults, connectionByProvider: { claude: 'another tab' } };
    await preference(e, true, JSON.stringify(other));
    const publish = {
      op: 'publish',
      rows: [edit, completed.upsert.find((row) => row.id === chat.id)],
      meta,
      preferences,
    };
    await e.page.evaluate(() => {
      const put = IDBObjectStore.prototype.put;
      IDBObjectStore.prototype.put = function (value, key) {
        if (key === ':preference:workspace-preferences.v1') {
          IDBObjectStore.prototype.put = put;
          throw new DOMException('Synthetic storage failure', 'QuotaExceededError');
        }
        return put.call(this, value, key);
      };
    });
    await e.act({ ...publish, revision: 29 });
    assert.equal((await e.wait('saveFailed')).revision, 29);
    await e.wait('error');
    assert.deepEqual(JSON.parse(await preference(e, false)), other);
    await e.act({ ...publish, revision: 30 });
    assert.equal((await e.wait('saved')).revision, 30);
    assert.deepEqual(JSON.parse(await preference(e, false)), { ...other, ...preferences });
    await e.act({ op: 'flush' });
    await e.phase('Connected');
    const f = await tab(ctx, server.origin);
    await f.act({ op: 'restore' });
    await f.wait('ready');
    assert.deepEqual((await f.wait('preferences')).value, { ...other, ...preferences });
    await f.wait('changes', (item) => item.upsert.some((row) => row.id === chat.id));
    const conflict = 'chat:' + chat.id;
    const merged = 'Other tab\n\nStill editing';
    server.offline = true;
    await e.page.evaluate(() => {
      const put = IDBObjectStore.prototype.put;
      window.resumeWrites = () => {
        IDBObjectStore.prototype.put = put;
      };
      IDBObjectStore.prototype.put = function (value, key) {
        if (String(key).startsWith(':draft:'))
          throw new DOMException('Synthetic storage failure', 'QuotaExceededError');
        return put.call(this, value, key);
      };
    });
    await e.act({ op: 'draft', key: conflict, text: 'Editing', revision: 31 });
    await e.act({ op: 'flush' });
    assert.equal((await e.wait('draftSaveFailed')).revision, 31);
    await e.wait('error');
    await f.act({ op: 'draft', key: conflict, text: 'Other tab', revision: 32 });
    await f.act({ op: 'flush' });
    assert.equal((await f.wait('draftsSaved')).revision, 32);
    await f.page.close();
    // Reconcile with the other writer while storage is still failing. The
    // editor should keep both versions when it types again before recovery.
    await e.act({ op: 'draft', key: conflict, text: 'Typing', revision: 32 });
    await e.act({ op: 'flush' });
    assert.equal((await e.wait('draftSaveFailed')).revision, 32);
    await e.act({ op: 'draft', key: conflict, text: 'Still editing', revision: 33 });
    await e.page.evaluate(() => window.resumeWrites());
    await e.act({ op: 'flush' });
    assert.equal((await e.wait('draftsSaved')).revision, 33);
    const combined = (item) => item.drafts.some((d) => d.key === conflict && d.text === merged);
    await e.wait('changes', combined);
    server.offline = false;
    await e.act({ op: 'flush' });
    await host.wait('changes', combined);
    // The actor has imported the other device's instructions. Simulate an
    // editor save captured before that import reached the visible workspace.
    const before = await writer.call('v1/state/meta');
    before.meta.codexInstructions = 'Remote instructions';
    await writer.call('v1/state/patch', { revision: before.revision, meta: before.meta });
    await e.act({ op: 'flush' });
    const hasRemote = (s) => s.meta?.codexInstructions === 'Remote instructions';
    await e.wait('changes', hasRemote);
    const stale = { ...meta, claudeInstructions: 'Local instructions' };
    await e.act({ ...publish, meta: stale, revision: 34 });
    await e.wait('saved', (s) => s.revision === 34);
    const joined = (s) => hasRemote(s) && s.meta.claudeInstructions === 'Local instructions';
    const corrected = await e.wait('changes', joined);
    await e.act({ op: 'flush' });
    await until(
      async () => joined(await writer.call('v1/state/meta')),
      'merged provider instructions',
    );
    // Deliberately diverge one fleet name on the same ancestor. No settings
    // are replaced until a complete per-binding browser backup has committed.
    const ids = publish.rows.map((v) => v.id);
    const local = structuredClone(corrected.meta);
    local.fleet.accounts[0].name = 'Edited in viewer';
    const review = () =>
      e.page.evaluate((args) => window.view.resolve(JSON.stringify(args)), {
        meta: local,
        preferences,
        ids,
      });
    assert.equal(await review(), 'conflict');
    server.fault = 'hold-sync';
    await e.act({ ...publish, meta: local, revision: 35 });
    await e.wait('saved', (s) => s.revision === 35);
    const snapshot = await writer.call('v1/state/meta');
    snapshot.meta.fleet.accounts[0].name = 'Edited elsewhere';
    await writer.call('v1/state/patch', { revision: snapshot.revision, meta: snapshot.meta });
    server.fault = 'normal';
    await e.act({ op: 'flush' });
    await e.wait('sync', (s) => s.fleet && s.error);
    const backup = async () =>
      e.page.evaluate(async (ids) => {
        const db = await new Promise((resolve, reject) => {
          const op = indexedDB.open('studio-gpui.relay', 1);
          op.onsuccess = () => resolve(op.result);
          op.onerror = () => reject(op.error);
        });
        try {
          const tx = db.transaction('workspace', 'readonly');
          const store = tx.objectStore('workspace');
          const entries = [':backup:index', ...ids.map((id) => ':backup:chat:' + id)].map((key) =>
            store.get(key),
          );
          await new Promise((resolve, reject) => {
            tx.oncomplete = resolve;
            tx.onabort = reject;
          });
          return entries.map((v) =>
            v.result ? JSON.parse(new TextDecoder().decode(v.result)) : null,
          );
        } finally {
          db.close();
        }
      }, ids);
    await e.page.evaluate(() => {
      const put = IDBObjectStore.prototype.put;
      let count = 0;
      IDBObjectStore.prototype.put = function (value, key) {
        if (String(key).startsWith(':backup:chat:') && ++count === 2) {
          IDBObjectStore.prototype.put = put;
          throw new DOMException('Synthetic backup failure', 'QuotaExceededError');
        }
        return put.call(this, value, key);
      };
    });
    assert.equal(await review(), 'storage');
    assert(
      (await backup()).every((v) => v === null),
      'Transaction rollback discarded every partial backup row',
    );
    const recoveredFleet = JSON.parse(await review());
    assert.deepEqual(recoveredFleet, snapshot.meta.fleet);
    const [index, ...savedRows] = await backup();
    assert.deepEqual(index.fleet, local.fleet);
    assert.deepEqual(index.preferences, preferences);
    assert.equal(index.version, 3);
    assert(!('drafts' in index));
    assert.deepEqual(index.conversations, ids);
    assert.deepEqual(
      savedRows.map((c) => c.id),
      ids,
    );
    assert.equal(savedRows[0].title, edit.title);
    await e.page.evaluate(() => {
      const put = IDBObjectStore.prototype.put;
      IDBObjectStore.prototype.put = function (value, key) {
        if (key === ':index') {
          IDBObjectStore.prototype.put = put;
          throw new DOMException('Synthetic acceptance failure', 'QuotaExceededError');
        }
        return put.call(this, value, key);
      };
    });
    const accept = { ...publish, meta: { ...local, fleet: recoveredFleet } };
    await e.act({ ...accept, revision: 36 });
    await e.wait('saveFailed', (s) => s.revision === 36);
    await e.wait('error');
    await e.act({ op: 'flush' });
    await e.wait('sync', (s) => s.fleet && s.error);
    assert.deepEqual((await backup())[0].fleet, local.fleet);
    assert.deepEqual(JSON.parse(await review()), recoveredFleet);
    await e.act({ ...accept, revision: 37 });
    await e.wait('saved', (s) => s.revision === 37);
    await e.act({ op: 'flush' });
    const restored = await tab(ctx, server.origin);
    await restored.act({ op: 'restore' });
    await restored.wait('ready');
    const rebuilt = await restored.wait('changes', (s) => s.upsert.length === ids.length);
    assert.equal(rebuilt.meta.fleet.accounts[0].name, 'Edited elsewhere');
    assert(joined(rebuilt));
    assert.equal(rebuilt.upsert.length, ids.length);
    await restored.page.close();
    // Make one rejected submit and one accepted submit whose acknowledgement
    // is interrupted. A held provider lets us independently lose and reject Stop.
    const attempts = server.observeRuns();
    const run = async (text) => {
      const next = { ...original, id: randomUUID(), messages: [], title: 'Cancellation' };
      return e.act({
        op: 'run',
        rows: [...rebuilt.upsert, next],
        meta: rebuilt.meta,
        preferences,
        chat: next.id,
        text,
      });
    };
    server.fault = 'reject-run';
    const denied = await run('Rejected');
    assert.ok((await e.wait('finished', (item) => item.id === denied)).result.Err);
    await assert.rejects(writer.call('v1/jobs/' + denied), /404/);
    server.fault = 'lose-run';
    const held = await run('[hold] Cancellation');
    await host.wait('follow', (item) => item.id === held);
    server.fault = 'reject-cancel';
    await e.act({ op: 'cancel', id: held });
    await e.wait('cancelFailed', (item) => item.id === held);
    const running = await writer.call('v1/jobs/' + held);
    assert.equal(running.status, 'running');
    assert.equal(running.cancel, false);
    server.fault = 'lose-cancel';
    await e.act({ op: 'cancel', id: held });
    assert.equal((await e.wait('finished', (item) => item.id === held)).result.Ok, 'cancelled');
    assert.equal((await host.wait('finished', (item) => item.id === held)).status, 'cancelled');
    assert(!e.pending.some((item) => item.kind === 'cancelFailed' && item.id === held));
    assert.deepEqual(attempts, [denied, held]);
    assert.equal(server.counts.get('POST /v1/jobs/' + held + '/cancel'), 2);
    const deletes = server.counts.get('DELETE /v1/browser-session') || 0;
    await e.page.evaluate(() => {
      window.view.act(JSON.stringify({ op: 'flush' }));
      queueMicrotask(() => window.view.act(JSON.stringify({ op: 'logout' })));
    });
    await e.phase('SigningOut');
    await e.phase('Disconnected');
    assert.equal(server.counts.get('DELETE /v1/browser-session'), deletes + 1);
    assert.equal(await preference(e, false), undefined);
    assert.equal(server.counts.get('GET /v1/state'), undefined);
    assert(
      (await backup()).every((v) => v === null),
      'Sign-out discarded browser backup',
    );
    console.log(
      engine.name() +
        ': real WASM to 1.x relay and synthetic native Codex, reconnect, hydration, image, saved draft, no stale session',
    );
  } finally {
    try {
      await browser?.close();
    } finally {
      try {
        await host?.close();
      } finally {
        await server.close();
      }
    }
  }
}
for (const engine of [chromium, webkit]) await check(engine);
