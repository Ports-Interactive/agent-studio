// Windows only, explicit installed provider consent. A release phone page,
// a disposable loopback relay and a test device that can trigger two fixed
// turns. This is not the paired desktop, and it cannot dispatch arbitrary
// user input. For full paired desktop coverage use workspace-native.mjs.
import { once } from 'node:events';
import { spawn, execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync, mkdtempSync, realpathSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline';
import { setTimeout as pause } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { chromium, webkit } from 'playwright';
import { installedEnvironment } from './installed-environment.mjs';
import { approve, selection } from './installed-approval.mjs';
import { launch, phone } from './phone.mjs';
import { pwaFixture, testDevice } from '../relay-client/tests/fixture.mjs';

const options = selection(process.argv.slice(2));
if (process.platform !== 'win32') throw Error('Requires Windows.');
const { provider } = options;
const model = options.haiku ? 'haiku' : '';
const engine = options.webkit ? webkit : chromium;
const cwd = fileURLToPath(new URL('../', import.meta.url));
const base = resolve(cwd, '../artifacts/gpui');
mkdirSync(base, { recursive: true });
const out = realpathSync(mkdtempSync(join(base, 'phone-' + provider + '-')));
const target = JSON.parse(
  execFileSync(
    'cargo',
    ['metadata', '--locked', '--offline', '--no-deps', '--format-version', '1'],
    { cwd },
  ),
).target_directory;
const exe = join(out, 'phone-login.exe');
copyFileSync(join(target, 'release', 'examples', 'phone-login.exe'), exe);
const child = spawn(
  exe,
  [provider, '--use-installed-login', ...(options.haiku ? ['--haiku'] : [])],
  {
    env: installedEnvironment(out),
    cwd: out,
    windowsHide: true,
    stdio: ['pipe', 'pipe', 'ignore'],
  },
);
const closed = once(child, 'close').then(
  ([code]) => code,
  () => -1,
);
child.stdin.on('error', () => {});
const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
const report = { provider, model, browser: engine.name(), turns: [], resumed: false };
let stage = 'startup',
  browser,
  relay,
  stopped,
  worker,
  execution,
  error;
const progress = (name) => {
  stage = name;
  console.log(provider, engine.name(), name);
};
function check(ok, name) {
  if (!ok) throw Error(name);
}
async function receive() {
  const { value, done } = await lines.next();
  check(!done, 'pipe');
  const v = JSON.parse(value);
  if (v.failed) {
    if (/^[a-z_ ]+$/.test(v.failed)) progress('host ' + v.failed);
    throw Error('host');
  }
  return v;
}
const title = 'Phone verification';
const accepted = [];
let active;
async function dispatch(data, job, update) {
  let signal;
  try {
    signal = approve(job, data, accepted);
  } catch (reason) {
    progress('rejected ' + reason.message);
    throw reason;
  }
  check(!active, 'parallel');
  active = job.id;
  accepted.push(job.id);
  progress('approved ' + signal);
  child.stdin.write(signal + '\n');
  let last,
    updates = 0;
  for (;;) {
    const response = await receive();
    if (response.complete) {
      check(response.complete === accepted.length && last === data.word, 'complete');
      const ack = await update(job.id, { status: 'complete', events: [], result: 'complete' });
      check(!ack.cancel, 'cancelled');
      active = undefined;
      report.turns.push({ updates, matched: true });
      progress('finished ' + signal);
      return;
    }
    check(
      typeof response.text === 'string' && response.text && data.word.startsWith(response.text),
      'unexpected text',
    );
    last = response.text;
    updates++;
    const ack = await update(job.id, { status: 'running', events: [{ kind: 'text', text: last }] });
    check(!ack.cancel, 'cancelled');
  }
}
async function serve(device, data) {
  const { environment: environmentId, call } = device;
  const connectionId = data.fleet.connections[0].id;
  const update = (id, message) => call('v1/jobs/' + id, message, 'PUT');
  let next = 0;
  while (!stopped && !error) {
    if (Date.now() >= next) {
      await call('v1/heartbeat', {
        environmentId,
        running: active ? [active] : [],
        connections: [
          { connectionId, auth: 'ready', installed: true, version: '', detail: 'Terminal' },
        ],
      });
      next = Date.now() + 2500;
    }
    for (const job of await call('v1/jobs')) {
      check(job.target === environmentId, 'host');
      if (job.method === 'run') {
        check(!active, 'busy');
        execution = dispatch(data, job, update).catch((reason) => {
          error = reason;
        });
        next = 0;
      } else {
        // Never forward background metadata queries or personal usage.
        check(['usage', 'models', 'title'].includes(job.method), 'method');
        const result =
          job.method === 'models'
            ? {
                codex: [],
                claude: options.haiku
                  ? [{ id: 'haiku', name: 'Haiku', reasoningLevels: [], defaultReasoning: '' }]
                  : [],
                gemini: [],
              }
            : job.method === 'title'
              ? { title, provider, model: '' }
              : {
                  provider,
                  checkedAt: Math.floor(Date.now() / 1000),
                  windows: [],
                  context: null,
                  detail: 'Not measured',
                };
        await update(job.id, { status: 'complete', events: [], result });
      }
    }
    await pause(165);
  }
}

async function until(predicate) {
  let start = Date.now();
  for (;;) {
    if (error) throw error;
    if (await predicate()) return;
    // Fail stalled page/relay checks only. Never time out a CLI response.
    if (active) start = Date.now();
    if (Date.now() - start > 60000) throw Error('page');
    await pause(100);
  }
}
async function journey(data) {
  const { fleet, chat, prompts, word } = data;
  const connectionId = fleet.connections[0].id;
  check(
    fleet.accounts.length === 1 &&
      fleet.connections.length === 1 &&
      fleet.accounts[0].provider === provider &&
      /^IRIS[0-9A-F]{10}$/.test(word),
    'fleet',
  );
  relay = await pwaFixture({ answer: 32_000_000 });
  const device = testDevice(relay, fleet.environments[0].id);
  const createdAt = new Date().toISOString();
  const sample = {
    id: chat,
    title,
    titleStatus: 'generated',
    createdAt,
    updatedAt: createdAt,
    settings: {
      provider,
      connectionId,
      instructions: '',
      reasoning: '',
      model,
      planMode: provider === 'gemini',
    },
    messages: [],
  };
  await device.call(
    'v1/state',
    { revision: 0, workspace: { fleet, conversations: [sample] } },
    'PUT',
  );
  worker = serve(device, data).catch((reason) => {
    error = reason;
  });
  browser = await launch(engine);
  const page = await browser.newPage(phone);
  page.setDefaultTimeout(60000);
  const pending = new Set();
  page.on('pageerror', () => {
    error = Error('page');
  });
  page.on('request', (r) => {
    if (r.url().startsWith(relay.origin + '/v1/')) pending.add(r);
  });
  for (const evt of ['requestfailed', 'requestfinished']) page.on(evt, (r) => pending.delete(r));
  const role = (name, type = 'button') =>
    page.getByRole(type, { name, exact: typeof name === 'string' }).first();
  const tap = async (target) => {
    await target.waitFor();
    const box = await target.boundingBox();
    check(box && box.width > 0 && box.height > 0, 'control');
    await page.touchscreen.tap(box.x + box.width / 2, box.y + box.height / 2);
  };
  const type = async (name, text) => {
    await role(name, 'textbox').focus();
    await page.waitForFunction(
      (label) =>
        document.activeElement?.getAttribute('aria-label') === label &&
        ['INPUT', 'TEXTAREA'].includes(document.activeElement.tagName),
      name,
    );
    await page.keyboard.insertText(text);
  };
  const open = async () => {
    await tap(role('Open conversations'));
    await tap(role(/^Phone verification(,|$)/));
    await role('Write a message').or(role('Message', 'textbox')).first().waitFor();
  };
  const verify = async (n) => {
    const { chats } = await device.call('v1/state/chats', { ids: [chat], full: [chat] });
    if (chats.length !== 1 || chats[0].messages.length < 2 * n) return false;
    const history = chats[0].messages;
    check(chats[0].id === chat && history.length === 2 * n, 'history');
    for (let i = 0; i < n; i++) {
      const [prompt, reply] = history.slice(i * 2);
      if (reply.status === 'running') return false;
      check(
        prompt.role === 'user' &&
          prompt.blocks[0].text === prompts[i] &&
          reply.role === 'assistant' &&
          reply.status === 'complete' &&
          reply.runId === accepted[i] &&
          reply.settings?.provider === provider &&
          (reply.settings.model ?? '') === model &&
          reply.blocks
            .filter((b) => b.type === 'markdown')
            .map((b) => b.text)
            .join('') === word,
        'saved',
      );
    }
    return true;
  };
  progress('pairing');
  await page.goto(relay.origin);
  await type('Workspace key', relay.key);
  check(!(await page.evaluate(() => window.studioFrame)), 'test hooks');
  await until(() => role('Sign in').isEnabled());
  await tap(role('Sign in'));
  await role('Open conversations').waitFor();
  await page.waitForFunction(() => navigator.serviceWorker.controller?.state === 'activated');
  progress('selecting chat');
  await open();
  const painted = async (n) => {
    await page.waitForFunction(
      ({ word, n }) => {
        const log = document.querySelector('[role=log]');
        if (!log) return false;
        const box = log.getBoundingClientRect();
        return (
          Array.from(log.querySelectorAll('*')).filter((e) => {
            if (e.textContent.trim() !== word || e.childElementCount) return false;
            const r = e.getBoundingClientRect();
            return r.width > 0 && r.bottom > box.top && r.top < box.bottom;
          }).length >= n
        );
      },
      { word, n },
    );
  };
  for (let i = 0; i < 2; i++) {
    progress('compose ' + (i + 1));
    if (await role('Write a message').count()) await tap(role('Write a message'));
    await type('Message', prompts[i]);
    const button = role('Send message');
    await until(async () => (await button.count()) && (await button.isEnabled()));
    await pause(280);
    await tap(button);
    progress('wait for job ' + (i + 1));
    await until(() => report.turns.length === i + 1);
    progress('persist ' + (i + 1));
    await until(() => verify(i + 1));
    progress('visible ' + (i + 1));
    await painted(i + 1);
    await page.screenshot({ path: join(out, 'turn-' + (i + 1) + '.png'), scale: 'css' });
    if (!i) {
      progress('restore');
      await until(async () => !pending.size && (await pause(85), !pending.size));
      await page.reload();
      await role('Open conversations').waitFor();
      await role('Message', 'textbox').or(role('Write a message')).first().waitFor();
      await open();
      await painted(1);
    }
  }
  check(accepted.length === 2 && !active && (await closed) === 0 && !error, 'exit');
  report.resumed = true;
}
console.log(out);
try {
  const data = await receive();
  report.models = data.models;
  progress('authenticated CLI');
  await journey({ ...data, provider, model });
  progress('passed');
} catch {
  console.error('Did not complete at ' + stage);
  process.exitCode = 1;
} finally {
  stopped = true;
  child.stdin.end();
  await Promise.allSettled([worker, execution, closed, browser?.close()]);
  await relay?.close();
  writeFileSync(join(out, 'result.json'), JSON.stringify({ ...report, stage }, null, 2) + '\n', {
    flag: 'wx',
  });
}
