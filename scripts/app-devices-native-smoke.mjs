// Opt-in check, in a real build, of the app answering the other devices itself
// (docs/RUST-MIGRATION.md, ticket 6; src-tauri/core/src/devices.rs): a phone on the relay starts a
// chat on this computer, which the window shows as it goes; then the window holds no page, and the
// phone starts another, stops a third, lists a folder and opens a sign-in all the same; then the
// app starts again with a window that runs nothing, connects to the relay by itself and answers
// once more.
//
//   npm run build
//   CARGO_TARGET_DIR=<scratch> npx tauri build --debug --no-bundle --config scripts/native-app-devices.tauri.json
//   node scripts/app-devices-native-smoke.mjs <that agent-studio.exe>
//
// It runs a few real Claude replies (Haiku, a word each) with the CLI's own login, which
// CLAUDE_CONFIG_DIR names where it is set, as in a Claude Code session; strip the session's other
// CLAUDE* variables first. Everything else is its own: a relay started here, a home folder that
// holds the app's data and goes with the run, and a desktop that never shows. APP_DEVICES_QA_KEEP=1
// leaves the home folder.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { copyFile, mkdir, mkdtemp, rm } from 'node:fs/promises';
import { homedir, tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { createRelay } from '../relay/server.ts';
import { hiddenDesktop } from './hidden-desktop.mjs';
import { nativePage } from './native-page.mjs';

const identifier = 'com.vinicius.agentstudio.app-devices-qa';
const built = resolve(process.argv[2] ?? '');
assert(built.endsWith('.exe') && existsSync(built), 'Name the executable of the QA build.');
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const started = Date.now();
const log = (text) => console.log(`[${((Date.now() - started) / 1000).toFixed(1)}s] ${text}`);
async function until(what, check, ms = 60_000) {
  for (const deadline = Date.now() + ms; ; await sleep(250)) {
    const found = await check();
    if (found) return found;
    assert(Date.now() < deadline, `Timed out: ${what}`);
  }
}

// The installed Claude CLI and its login.
const claude = execFileSync('where.exe', ['claude'], { encoding: 'utf8', windowsHide: true })
  .split(/\r?\n/)
  .find((line) => line.toLowerCase().endsWith('claude.exe'));
assert(claude, 'The Claude CLI is installed.');
const login = process.env.CLAUDE_CONFIG_DIR || join(homedir(), '.claude');

// The relay, and a phone speaking to it as the Viewer does.
const root = realpathSync.native(await mkdtemp(join(tmpdir(), 'studio-app-devices-')));
const at = (...path) => join(root, ...path);
await mkdir(at('relay'), { recursive: true });
const token = crypto.randomUUID() + crypto.randomUUID();
const server = createRelay({ token, directory: at('relay'), webDirectory: resolve('build') });
await new Promise((ready) => server.listen(0, '127.0.0.1', ready));
const url = `http://127.0.0.1:${server.address().port}`;
const phone = crypto.randomUUID();
const relay = async (method, path, body) => {
  const response = await fetch(`${url}/${path}`, {
    method,
    headers: {
      authorization: `Bearer ${token}`,
      'x-environment-id': phone,
      'x-studio-images': '1',
      'content-type': 'application/json',
    },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  return { status: response.status, body: await response.json() };
};
const ask = async (method, path, body) => {
  const answer = await relay(method, path, body);
  assert.equal(answer.status, 200, `${method} ${path}: ${JSON.stringify(answer.body)}`);
  return answer.body;
};
/** Puts chats or settings on the relay as another device does, again when one came first. */
async function publish(change) {
  for (;;) {
    const { revision } = await ask('GET', 'v1/state/revision');
    const answer = await relay('POST', 'v1/state/patch', { revision, ...change });
    if (answer.status === 200) return;
    assert.equal(answer.status, 409, JSON.stringify(answer.body));
  }
}
let computer;
/** How the relay knows the computer now. */
async function presence() {
  const peers = await ask('POST', 'v1/heartbeat', {
    environmentId: phone,
    connections: [],
    running: [],
  });
  return peers.find((peer) => peer.environmentId === computer);
}
const ended = (job) => !['queued', 'running'].includes(job.status);
async function request(method, args, done = ended, id = crypto.randomUUID()) {
  const job = { id, source: phone, target: computer, method, args };
  assert.equal((await relay('POST', 'v1/jobs', job)).status, 200, `${method} was taken`);
  return until(
    method,
    async () => {
      const job = await ask('GET', `v1/jobs/${id}`);
      return done(job) && job;
    },
    180_000,
  );
}
let account;
/** The phone starts a chat: published with the reply that answers it, then asked for. */
async function startsChat(title, text) {
  const now = new Date().toISOString();
  const settings = { ...account, model: 'haiku', reasoning: '', instructions: '' };
  const [chat, run, reply] = [0, 1, 2].map(() => crypto.randomUUID());
  const block = [{ type: 'markdown', text }];
  await publish({
    upsert: [
      {
        id: chat,
        title,
        titleStatus: 'fallback',
        createdAt: now,
        updatedAt: now,
        settings,
        messages: [
          {
            id: crypto.randomUUID(),
            role: 'user',
            blocks: block,
            status: 'complete',
            createdAt: now,
          },
          {
            id: reply,
            role: 'assistant',
            settings,
            modelName: 'Haiku',
            runId: run,
            blocks: [],
            status: 'running',
            createdAt: now,
          },
        ],
      },
    ],
  });
  const asked = {
    runId: run,
    assistantId: reply,
    conversationId: chat,
    agent: settings,
    historyRevision: 0,
    messages: [{ role: 'user', text }],
  };
  return { chat, run, args: { connectionId: settings.connectionId, request: asked } };
}
const said = (job) => job.events.findLast((event) => event.kind === 'text')?.text ?? '';

// The app's own home, as light-chats-native-smoke.mjs makes it.
const local = at('home/AppData/Local');
const data = join(local, identifier);
for (const folder of ['app', 'home/Documents/project', 'home/AppData/Roaming'])
  await mkdir(at(folder), { recursive: true });
await mkdir(data, { recursive: true });
await copyFile(built, at('app/agent-studio.exe'));
await copyFile(process.execPath, at('app/wsl.exe'));
writeFileSync(join(data, 'tray.json'), JSON.stringify({ closeToTray: false }));
writeFileSync(
  join(data, 'cli-updates.json'),
  JSON.stringify({ claude: false, codex: false, gemini: false }),
);
const system = process.env.SystemRoot;
const env = Object.fromEntries(
  Object.entries(process.env).filter(
    ([name]) => !/^(path$|claude|anthropic|codex|openai|agent_studio)/i.test(name),
  ),
);
Object.assign(env, {
  PATH: [join(system, 'System32'), system, dirname(claude)].join(';'),
  HOME: at('home'),
  USERPROFILE: at('home'),
  LOCALAPPDATA: local,
  APPDATA: at('home/AppData/Roaming'),
  CLAUDE_CONFIG_DIR: login,
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:
    '--remote-debugging-port=0 --disable-gpu --disable-features=CalculateNativeWinOcclusion',
});
/** A chat as the app saved it, read from its own files. */
function saved(id) {
  try {
    const list = JSON.parse(readFileSync(join(data, 'workspace.json'), 'utf8'));
    const entry = list.version === 4 && list.chats.find((chat) => chat.id === id);
    return entry && JSON.parse(readFileSync(join(data, 'chats', entry.file), 'utf8'));
  } catch {
    // Replaced by a save meanwhile: read again with the next look.
    return undefined;
  }
}
const answer = (id) => {
  const reply = saved(id)?.messages[1];
  const text = reply?.blocks.find((block) => block.type === 'markdown')?.text;
  return reply?.status === 'complete' ? text : undefined;
};

const report = { checkedAt: new Date().toISOString() };
let desktop = hiddenDesktop(env);
let app, page, failure;
/** Ends the app with everything it started, as losing its window for good would not. */
const end = () => {
  try {
    if (app) execFileSync('taskkill', ['/PID', String(app), '/T', '/F'], { windowsHide: true });
  } catch {
    // It ended by itself.
  }
  app = undefined;
};
try {
  app = await desktop.start(at('app/agent-studio.exe'), root);
  const port = () =>
    until('the debugging port', () => {
      const file = join(data, 'EBWebView/DevToolsActivePort');
      return existsSync(file) && readFileSync(file, 'utf8').split('\n')[0];
    });
  const attach = async () =>
    until('the page', async () =>
      nativePage(await port(), 'http://tauri.localhost/').catch(() => undefined),
    );
  page = await attach();
  await page.waitFor(() => !!window.__TAURI_INTERNALS__?.invoke);
  assert.equal(await page.invoke('plugin:app|identifier'), identifier);
  await page.quitOnClose();
  await page.invoke('set_desktop_notifications', { enabled: false, sound: false });
  await until('the workspace', () =>
    page.evaluate(
      () => document.querySelector('[aria-label="New conversation"]')?.disabled === false,
    ),
  );
  assert.equal(await page.invoke('app_answers_devices'), true, 'the app answers other devices');
  computer = (await page.invoke('get_installation')).id;
  // What the page asks of the app and, through it, of the relay.
  const calls = [];
  page.on('Network.requestWillBeSent', ({ request }) => {
    if (request.method === 'OPTIONS') return;
    const command = /^http:\/\/ipc\.localhost\/([^?]+)/.exec(request.url)?.[1];
    if (!command) return;
    const inline =
      request.postData ??
      (request.postDataEntries ?? [])
        .map((entry) => Buffer.from(entry.bytes ?? '', 'base64').toString('utf8'))
        .join('');
    const path = /"path":"([^"]+)"/.exec(inline)?.[1];
    calls.push([decodeURIComponent(command), path].filter(Boolean).join(' '));
  });
  await page.cdp('Network.enable', { maxPostDataSize: 1 << 20 });

  // Paired as the user pairs, in Connections.
  await page.button('Connections');
  await page.waitFor(() =>
    [...document.querySelectorAll('button')].some((b) => b.innerText.trim() === 'Set up sync'),
  );
  await page.button('Set up sync');
  await page.evaluate(
    (url, token) => {
      const fill = (label, value) => {
        const input = document.querySelector(`input[aria-label="${label}"]`);
        const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
        setter.call(input, value);
        input.dispatchEvent(new Event('input', { bubbles: true }));
      };
      fill('Relay URL', url);
      fill('Relay pairing key', token);
    },
    url,
    token,
  );
  await page.button('Pair & sync');
  await until('the computer online', presence);
  await page.button('Close').catch(() => {});
  const ready = await until('its Claude account, ready', async () => {
    const { fleet } = (await ask('GET', 'v1/state/meta')).meta;
    const claudes = fleet.accounts.filter((a) => a.provider === 'claude').map((a) => a.id);
    const here = (await presence()).connections.filter((c) => c.auth === 'ready');
    return fleet.connections.find(
      (c) => claudes.includes(c.accountId) && here.some((h) => h.connectionId === c.id),
    );
  });
  account = { provider: 'claude', connectionId: ready.id };
  log('paired; the relay knows the computer and its Claude account');

  // A chat the phone starts shows in the window as it goes, which told the relay nothing.
  const first = await startsChat('From the phone', 'Answer with exactly the word Marimba.');
  const one = await request('run', first.args, ended, first.run);
  assert.equal(one.status, 'complete', one.error);
  assert.match(said(one), /Marimba/i);
  await until('the chat in the window', () =>
    page.evaluate(() => {
      const row = [...document.querySelectorAll('.conversation-item')].find((item) =>
        item.innerText.includes('From the phone'),
      );
      row?.click();
      return !!row;
    }),
  );
  await until('its answer in the window', () =>
    page.evaluate(() => /Marimba\s*$/m.test(document.querySelector('main')?.innerText ?? '')),
  );
  await until('it saved', () => /Marimba/i.test(answer(first.chat) ?? ''));
  const own = calls.filter((call) => /v1\/(heartbeat|jobs)|^run_agent/.test(call));
  assert.deepEqual(own, [], 'the window left the other devices to its app');
  assert(calls.includes('relay_devices'), 'the window heard of them from its app');
  assert(calls.includes('follow_run'), 'the window followed the reply');
  assert.deepEqual(page.errors, []);
  log('a chat started on the phone was answered and showed in the window');

  // No page in the window from here on.
  await page.cdp('Page.navigate', { url: 'about:blank' });
  page.close();
  page = undefined;
  const second = await startsChat('With no page', 'Answer with exactly the word Kalimba.');
  const asked = Date.now();
  const two = await request('run', second.args, ended, second.run);
  report.answeredWithoutPageMs = Date.now() - asked;
  assert.equal(two.status, 'complete', two.error);
  assert.match(said(two), /Kalimba/i);
  await until('it saved', () => /Kalimba/i.test(answer(second.chat) ?? ''));
  await until('its end on the relay', async () => {
    const { chats } = await ask('POST', 'v1/state/chats', { ids: [second.chat] });
    return chats[0].messages[1].status === 'complete';
  });
  log(`answered with no page in ${report.answeredWithoutPageMs} ms`);
  const third = await startsChat(
    'Stopped',
    'Run the shell command `ping -n 60 127.0.0.1`, then answer with the word Late.',
  );
  const going = await request(
    'run',
    third.args,
    (job) => ended(job) || job.events.some((event) => event.kind === 'tool'),
    third.run,
  );
  assert.equal(going.status, 'running', going.error);
  const stopping = Date.now();
  await ask('POST', `v1/jobs/${third.run}/cancel`, {});
  const three = await until('the stop', async () => {
    const job = await ask('GET', `v1/jobs/${third.run}`);
    return ended(job) && job;
  });
  report.stoppedAfterMs = Date.now() - stopping;
  assert.equal(three.status, 'cancelled');
  await until('the stop saved', () => saved(third.chat)?.messages[1].status === 'cancelled');
  const listed = await request('folders', {
    environmentId: computer,
    path: at('home/Documents'),
  });
  assert.equal(listed.status, 'complete', listed.error);
  assert(listed.result.entries.some((entry) => entry.name === 'project'));
  log(`stopped a reply in ${report.stoppedAfterMs} ms and listed a folder`);

  // An account the phone adds here, whose sign-in shows its page there and opens none here.
  const { fleet } = (await ask('GET', 'v1/state/meta')).meta;
  const connection = {
    id: crypto.randomUUID(),
    accountId: crypto.randomUUID(),
    environmentId: computer,
    profile: 'isolated',
    sharedContext: 'none',
  };
  fleet.accounts.push({
    id: connection.accountId,
    provider: 'claude',
    name: 'From the phone',
    purpose: 'personal',
  });
  fleet.connections.push(connection);
  const { meta } = await ask('GET', 'v1/state/meta');
  await publish({ meta: { ...meta, fleet } });
  const signIn = crypto.randomUUID();
  const shown = await request(
    'signIn',
    { provider: 'claude', connectionId: connection.id },
    (job) => ended(job) || !!job.events[0]?.url,
    signIn,
  );
  assert.equal(shown.status, 'running', shown.error);
  assert.equal(shown.events[0].phase, 'waiting');
  assert(shown.events[0].url.startsWith('https://'));
  await ask('POST', `v1/jobs/${signIn}/cancel`, {});
  const over = await until('the sign-in’s end', async () => {
    const job = await ask('GET', `v1/jobs/${signIn}`);
    return ended(job) && job;
  });
  assert.equal(over.result.phase, 'cancelled');
  await until('the separate account checked', async () =>
    (await presence()).connections.some(
      (c) => c.connectionId === connection.id && c.installed && c.auth === 'login',
    ),
  );
  // It never read as away, with no page telling of it.
  const { seenAt } = await presence();
  await until('another heartbeat', async () => (await presence()).seenAt > seenAt, 10_000);
  log('a sign-in showed its page on the phone, and Cancel there ended it');

  // The app ends, and starts again with a window whose page runs no script at all.
  const blank = await until('the empty page', async () =>
    nativePage(await port(), 'about:blank').catch(() => undefined),
  );
  blank.close();
  end();
  desktop.close();
  await until('it away', async () => !(await presence())?.online, 40_000);
  rmSync(join(data, 'EBWebView/DevToolsActivePort'), { force: true });
  desktop = hiddenDesktop({
    ...env,
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `${env.WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS} --blink-settings=scriptEnabled=false`,
  });
  const again = Date.now();
  app = await desktop.start(at('app/agent-studio.exe'), root);
  await until('it online by itself', async () => (await presence())?.online, 120_000);
  report.linkedByItselfMs = Date.now() - again;
  await until('its accounts checked by itself', async () =>
    (await presence()).connections.some((c) => c.connectionId === ready.id && c.auth === 'ready'),
  );
  report.checkedByItselfMs = Date.now() - again;
  const fourth = await startsChat('No window', 'Answer with exactly the word Mbira.');
  const four = await request('run', fourth.args, ended, fourth.run);
  assert.equal(four.status, 'complete', four.error);
  assert.match(said(four), /Mbira/i);
  await until('it saved', () => /Mbira/i.test(answer(fourth.chat) ?? ''));
  log(
    `with a window that runs nothing, the app connected after ${report.linkedByItselfMs} ms and answered`,
  );
  report.passed = true;
  log('PASS');
} catch (error) {
  failure = error;
  report.presence = await presence().catch(() => undefined);
} finally {
  page?.close();
  end();
  await sleep(1000);
  desktop.close();
  await sleep(1500);
  server.close();
  // The pairing the app saved for its QA identity, in Windows' credentials.
  try {
    const listed = execFileSync('cmdkey', ['/list'], { encoding: 'utf8', windowsHide: true });
    for (const [, target] of listed.matchAll(
      new RegExp(`target=(${identifier.replace(/\./g, '\\.')}/relay/[0-9a-f-]+)`, 'g'),
    ))
      execFileSync('cmdkey', [`/delete:${target}`], { windowsHide: true });
  } catch {
    // Left in Windows' credentials, under the QA identifier alone.
  }
  await mkdir(resolve('artifacts'), { recursive: true });
  writeFileSync(
    resolve('artifacts', 'app-devices-native-result.json'),
    JSON.stringify({ ...report, failure: failure && String(failure) }, null, 2),
  );
  if (!process.env.APP_DEVICES_QA_KEEP)
    await rm(root, { recursive: true, force: true }).catch(() => {});
}
if (failure) throw failure;
process.exit(0);
