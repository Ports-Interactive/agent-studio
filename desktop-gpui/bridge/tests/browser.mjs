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
  return { page, act, wait, phase };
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
    await a.phase('Connected');
    const initial = await a.wait('changes', (e) => e.upsert.some((chat) => chat.id === seed));
    const { meta } = initial;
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
    await a.act({ op: 'publish', rows: [edit], meta, revision: 18 });
    assert.equal((await a.wait('saved')).revision, 18);
    await a.phase('Reconnecting');
    await a.page.close();
    const b = await tab(ctx, server.origin);
    await b.act({ op: 'restore' });
    await b.phase('Reconnecting');
    await server.restart();
    server.offline = false;
    assert.equal((await b.wait('ready')).environment, session.environment);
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
    const runId = await b.act({ op: 'run', rows: [edit, chat], meta, chat: chat.id });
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
    await b.act({ op: 'logout' });
    await b.phase('Disconnected');
    await c.phase('Disconnected');
    const d = await tab(ctx, server.origin);
    await d.act({ op: 'restore' });
    await d.phase('Disconnected');
    assert.equal(server.counts.get('GET /v1/state'), undefined);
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
