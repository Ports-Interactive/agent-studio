// A native host and the WASM Viewer share a fresh 1.x relay. Neither side uses
// a GPUI window, external service, physical device, real account or user profile.
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium, webkit } from 'playwright';
import { fixture } from '../../relay-client/tests/fixture.mjs';
import { desktop, until } from '../../bridge/tests/desktop.mjs';

const cwd = fileURLToPath(new URL('../', import.meta.url));
const out = join(cwd, 'target', 'browser-check');
const target = 'wasm32-unknown-unknown';
const cargo = (...args) =>
  execFileSync('cargo', args, {
    cwd,
    encoding: 'utf8',
    stdio: ['ignore', 'pipe', 'inherit'],
  });
const executable = cargo('test', '--locked', '--no-run', '--test', 'tools', '--message-format=json')
  .trim()
  .split('\n')
  .map((line) => JSON.parse(line))
  .find((item) => item.target?.name === 'tools' && item.executable)?.executable;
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
cargo('build', '--locked', '--target', target, '--example', 'workflow_browser');
execFileSync(
  bindgen,
  [
    '--target',
    'web',
    '--out-dir',
    out,
    '--out-name',
    'controller',
    join(root, target, 'debug', 'examples', 'workflow_browser.wasm'),
  ],
  { cwd, stdio: 'inherit' },
);

const conditions = execFileSync(
  process.execPath,
  ['--experimental-strip-types', 'tests/conditions.mjs'],
  {
    cwd,
    encoding: 'utf8',
  },
);

const assets = new Map([
  ['/', ['text/html', '<!doctype html><meta charset="utf-8"><title>Workflow fixture</title>']],
  ['/controller.js', ['text/javascript', readFileSync(join(out, 'controller.js'))]],
  ['/controller_bg.wasm', ['application/wasm', readFileSync(join(out, 'controller_bg.wasm'))]],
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

async function viewer(context, origin) {
  const page = await context.newPage();
  let failure;
  const pending = [];
  page.on('pageerror', (e) => {
    failure = e;
  });
  await page.goto(origin);
  await page.evaluate(async (conditions) => {
    const wasm = await import('/controller.js');
    await wasm.default();
    wasm.verify_templates(conditions);
    window.view = wasm.viewer();
    window.inbox = [];
    void (async () => {
      try {
        for (;;) window.inbox.push(await window.view.next());
      } catch (error) {
        window.inbox.push(JSON.stringify({ kind: 'error', message: String(error) }));
      }
    })();
  }, conditions);
  async function collect() {
    if (failure) throw failure;
    // Playwright rejects deep object graphs at page.evaluate. Preserve
    // the complete Wasm payload across that boundary, then parse it.
    for (const text of await page.evaluate(() => window.inbox.splice(0))) {
      pending.push(JSON.parse(text));
    }
    const fault = pending.find((e) => e.kind === 'error');
    if (fault) throw new Error('Viewer workflow: ' + fault.message);
  }
  const act = (body) => page.evaluate((v) => window.view.act(JSON.stringify(v)), body);
  function wait(kind, matches = () => true) {
    return until(async () => {
      await collect();
      const index = pending.findIndex((e) => e.kind === kind && matches(e));
      if (index >= 0) return pending.splice(index, 1)[0];
      return false;
    }, 'Viewer ' + kind);
  }
  async function request(body) {
    await act(body);
    const reply = await wait('reply', (e) => e.id === body.id);
    assert.ok(reply.result.Ok, reply.result.Err);
    return reply.result.Ok;
  }
  const doc = (id, match) => wait('doc', (e) => e.id === id && match(e.body));
  return { act, wait, request, doc, collect, pending, page };
}
async function exercise(engine) {
  const relay = await fixture({ serve });
  let browser, host;
  try {
    host = await desktop(relay, executable);
    const { environment, connection } = host;
    browser = await engine.launch();
    const context = await browser.newContext({
      viewport: { width: 390, height: 844 },
      isMobile: true,
      hasTouch: true,
    });
    await context.route('**/*', (route) =>
      new URL(route.request().url()).origin === relay.origin ? route.continue() : route.abort(),
    );
    const a = await viewer(context, relay.origin);
    await a.act({ op: 'pair', key: relay.key });
    const session = await a.wait('ready');
    const index = await a.wait('index', (e) => e.mode === 'relay');
    assert.deepEqual(index.summaries, {});
    await a.page.evaluate(() => window.view.deep_results());
    const [definition, run, mission] = [randomUUID(), randomUUID(), randomUUID()];
    const saved = await a.request({ op: 'save', id: definition });
    assert.equal(saved.revision, 1);
    assert.equal(saved.body.graph.nodes.length, 3);
    await a.act({ op: 'watch', ids: [definition, run, mission] });
    await a.request({ op: 'start', id: run, environment, definition });
    const complete = await a.doc(run, (body) => body.status === 'completed');
    assert.equal(complete.body.output, 'Stored browser');
    assert.ok(complete.seq > 0);
    assert.equal(complete.events.length, complete.seq);
    assert.deepEqual(
      complete.events.map((e) => e.seq),
      Array.from({ length: complete.seq }, (_, i) => i + 1),
    );
    // Drive a typed, deeply nested result through a real Set, Wait and End.
    // The phone supplies no artificial response for the desktop controller.
    const nested = randomUUID(),
      deepRun = randomUUID();
    await a.request({ op: 'save', id: nested, nested: true });
    await a.act({ op: 'watch', ids: [definition, run, mission, nested, deepRun] });
    await a.request({ op: 'start', id: deepRun, environment, definition: nested });
    const restoredResult = await a.doc(deepRun, (body) => body.status === 'completed');
    assert.equal(restoredResult.body.output, '42');
    let leaf = restoredResult.body.activations[1].output.json.record;
    for (let i = 0; i < 512; i++) {
      assert(Array.isArray(leaf) && leaf.length === 1);
      leaf = leaf[0];
    }
    assert.equal(leaf, 42);
    await a.act({ op: 'watch', ids: [definition, run, mission] });
    await a.request({ op: 'remove', id: nested, revision: 1 });
    await a.request({ op: 'mission', id: mission, environment, connection });
    const waiting = await a.doc(mission, (body) =>
      body.questions?.some((q) => q.status === 'pending'),
    );
    const question = waiting.body.questions[0].id;
    const alert = await a.wait('alert', (e) => e.id === mission && e.alert.kind === 'question');
    const owned = await a.wait('index', (e) => e.leases[mission]);
    assert.equal(owned.leases[mission].holder, environment);
    await a.request({ op: 'control', action: 'pause', id: mission });
    await a.doc(mission, (body) => body.status === 'paused');
    await a.page.close();

    const b = await viewer(context, relay.origin);
    await b.act({ op: 'restore' });
    assert.equal((await b.wait('ready')).environment, session.environment);
    await b.wait('index', (e) => e.mode === 'relay' && e.summaries[mission]?.status === 'paused');
    await b.act({ op: 'watch', ids: [mission] });
    const restored = await b.doc(mission, (body) => body.status === 'paused');
    assert.equal(restored.body.questions[0].id, question);
    assert.ok(restored.seq >= waiting.seq);
    await b.collect();
    assert.equal(
      b.pending.some((e) => e.kind === 'alert' && e.alert.id === alert.alert.id),
      false,
    );
    await b.request({ op: 'note', id: mission });
    await b.request({ op: 'answer', id: mission, question });
    await b.request({ op: 'control', id: mission, action: 'resume' });
    const final = await b.doc(mission, (body) => body.status === 'completed');
    assert.equal(final.body.output, 'Mission checked');
    assert.equal(final.body.questions[0].status, 'answered');
    assert.equal(final.body.tasks[0].status, 'done');
    assert.equal(final.body.children[0].status, 'completed');
    assert.ok(final.body.notes.some((n) => n.title === 'Viewer'));
    assert.ok(final.seq > restored.seq);
    assert.equal(final.seq, final.events.length);
    await b.wait('chats', (event) => event.items.some((c) => c.answer === 'Worker revised'));
    await b.request({ op: 'remove', id: definition, revision: 1 });
    await b.wait(
      'index',
      (e) => e.summaries[mission]?.status === 'completed' && !e.summaries[definition],
    );
    b.pending.length = 0;
    await b.act({ op: 'logout' });
    await b.wait('clear');
    const signedOut = await b.wait('index', (e) => e.mode === 'unavailable');
    assert.deepEqual(signedOut.summaries, {});
    await b.act({ op: 'save', id: randomUUID() });
    const denied = await b.wait('reply');
    assert.ok(denied.result.Err);
    console.log(
      engine.name(),
      'passed paired workflow saves, static and dynamic execution, graph history, notifications, pause, restore, answer, note, worker chat, removal and logout.',
    );
  } finally {
    await browser?.close();
    await host?.close();
    await relay.close();
  }
}
for (const engine of [chromium, webkit]) await exercise(engine);
