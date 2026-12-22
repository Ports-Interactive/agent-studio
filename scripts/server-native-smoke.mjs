// Opt-in check, in a real build, of a server with no window (docs/RUST-MIGRATION.md, ticket 8;
// src-tauri/core/src/server.rs): the desktop app in server mode, or the server alone
// (src-tauri/server), started as its service starts it, pairs with its relay by itself at once,
// registers its computer and its Claude account, answers a chat a phone starts with the real
// Claude, refuses a second server on its data, ends as interrupted the reply its stop cut short once
// it starts again, ends a reply nothing runs, and on Linux ends with code 0 when its service stops it
// (SIGTERM), with no webview at any time.
//
//   TAURI_CONFIG={"identifier":"com.vinicius.agentstudio.server-qa"} CARGO_TARGET_DIR=<scratch> \
//     cargo build --manifest-path src-tauri/Cargo.toml -p agent-studio
//   node scripts/server-native-smoke.mjs <scratch>/debug/agent-studio.exe
//   AGENT_STUDIO_SERVER_IDENTIFIER=com.vinicius.agentstudio.server-qa CARGO_TARGET_DIR=<scratch> \
//     cargo build --manifest-path src-tauri/Cargo.toml -p agent-studio-server
//   node scripts/server-native-smoke.mjs <scratch>/debug/agent-studio-server[.exe]
//
// It runs two real Claude replies (Haiku) with the CLI's own login, which CLAUDE_CONFIG_DIR names
// where it is set, as in a Claude Code session; strip the session's other CLAUDE* variables first.
// SERVER_QA_REPLIES=0 runs none, for a computer whose Claude is not signed in: a reply saved as
// running stands in for the one a stop cuts short. Everything else is its own: a relay started here,
// and a home folder that holds the app's data and goes with the run (SERVER_QA_KEEP=1 leaves it).
// Node 22 needs --experimental-strip-types for the relay.
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { chmodSync, existsSync, openSync, readFileSync, realpathSync } from 'node:fs';
import { rmSync, writeFileSync } from 'node:fs';
import { copyFile, mkdir, mkdtemp } from 'node:fs/promises';
import { homedir, tmpdir } from 'node:os';
import { basename, dirname, join, resolve } from 'node:path';
import { createRelay } from '../relay/server.ts';

const identifier = 'com.vinicius.agentstudio.server-qa';
const windows = process.platform === 'win32';
const replies = process.env.SERVER_QA_REPLIES !== '0';
const built = resolve(process.argv[2] ?? '');
assert(existsSync(built), 'Name the executable of the QA build.');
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

// On Windows the app finds its data under the user's Local AppData, which Windows names from
// USERPROFILE: only so does the run keep off the data of the app installed here. On Linux it is
// under XDG_DATA_HOME.
if (windows) {
  const folders = execFileSync(
    'reg',
    ['query', 'HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\User Shell Folders'],
    { encoding: 'utf8', windowsHide: true },
  );
  assert.match(folders, /Local AppData\s+REG_EXPAND_SZ\s+%USERPROFILE%\\AppData\\Local/i);
}

// The installed Claude CLI and its login.
const claude = windows
  ? execFileSync('where.exe', ['claude'], { encoding: 'utf8', windowsHide: true })
      .split(/\r?\n/)
      .find((line) => line.toLowerCase().endsWith('claude.exe'))
  : execFileSync('sh', ['-c', 'command -v claude'], { encoding: 'utf8' }).trim();
assert(claude, 'The Claude CLI is installed.');
const login = process.env.CLAUDE_CONFIG_DIR || join(homedir(), '.claude');

// The relay, and a phone speaking to it as the Viewer does.
const root = realpathSync.native(await mkdtemp(join(tmpdir(), 'studio-server-qa-')));
const at = (...path) => join(root, ...path);
await mkdir(at('relay'), { recursive: true });
const token = crypto.randomUUID() + crypto.randomUUID();
const server = createRelay({ token, directory: at('relay') });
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
/** Puts chats on the relay as another device does, again when one came first. */
async function publish(change) {
  for (;;) {
    const { revision } = await ask('GET', 'v1/state/revision');
    const answer = await relay('POST', 'v1/state/patch', { revision, ...change });
    if (answer.status === 200) return;
    assert.equal(answer.status, 409, JSON.stringify(answer.body));
  }
}
let computer;
/** How the relay knows the server now. */
async function presence() {
  const peers = await ask('POST', 'v1/heartbeat', {
    environmentId: phone,
    connections: [],
    running: [],
  });
  return peers.find((peer) => peer.environmentId === computer && peer.online);
}
const ended = (job) => !['queued', 'running'].includes(job.status);
async function request(method, args, done = ended, id = crypto.randomUUID()) {
  const job = { id, source: phone, target: computer, method, args };
  const posted = await relay('POST', 'v1/jobs', job);
  assert.equal(posted.status, 200, `${method} was taken: ${JSON.stringify(posted.body)}`);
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
/** A chat the phone publishes with its message and the reply that answers it. */
async function phoneChat(title, text, run = crypto.randomUUID()) {
  const now = new Date().toISOString();
  const settings = { ...account, model: 'haiku', reasoning: '', instructions: '' };
  const [chat, reply] = [crypto.randomUUID(), crypto.randomUUID()];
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
            blocks: [{ type: 'markdown', text }],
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
/** A chat as the relay holds it. */
const onRelay = async (id) =>
  (await ask('POST', 'v1/state/chats', { ids: [id] })).chats.find((chat) => chat?.id === id);

// The app's own home, its data under its QA identifier.
const data = windows
  ? at('home/AppData/Local', identifier)
  : at('home/.local/share', identifier);
for (const folder of ['app', 'home/AppData/Roaming']) await mkdir(at(folder), { recursive: true });
await mkdir(data, { recursive: true });
const program = at('app', basename(built));
await copyFile(built, program);
if (!windows) chmodSync(program, 0o755);
// No CLI updates while it runs: the app would run their updaters a minute after it starts.
writeFileSync(
  join(data, 'cli-updates.json'),
  JSON.stringify({ claude: false, codex: false, gemini: false }),
);
writeFileSync(at('relay.key'), token);
const env = Object.fromEntries(
  Object.entries(process.env).filter(
    ([name]) =>
      !/^(path$|claude|anthropic|codex|openai|agent_studio|display$|wayland_display$|xdg_)/i.test(
        name,
      ),
  ),
);
Object.assign(
  env,
  windows
    ? {
        PATH: [join(process.env.SystemRoot, 'System32'), process.env.SystemRoot, dirname(claude)].join(';'),
        USERPROFILE: at('home'),
        LOCALAPPDATA: at('home/AppData/Local'),
        APPDATA: at('home/AppData/Roaming'),
      }
    : { PATH: [dirname(claude), '/usr/bin', '/bin'].join(':'), XDG_DATA_HOME: at('home/.local/share') },
  {
    HOME: at('home'),
    CLAUDE_CONFIG_DIR: login,
    // As the VPS's service names them (scripts/vps/update.ts `hostUnit`).
    AGENT_STUDIO_SERVER: '1',
    AGENT_STUDIO_RELAY_URL: url,
    AGENT_STUDIO_RELAY_KEY_FILE: at('relay.key'),
    AGENT_STUDIO_COMPUTER_NAME: 'QA server',
  },
);
/** A chat as the server saved it, read from its own files. */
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
/** The processes `pid` started, by name. */
function children(pid) {
  const listed = windows
    ? execFileSync(
        'powershell',
        [
          '-NoProfile',
          '-Command',
          `Get-CimInstance Win32_Process -Filter "ParentProcessId=${pid}" | ForEach-Object Name`,
        ],
        { encoding: 'utf8', windowsHide: true },
      )
    : execFileSync('sh', ['-c', `ps -o comm= --ppid ${pid} || true`], { encoding: 'utf8' });
  return listed.split(/\r?\n/).filter(Boolean);
}
/** No webview, nor anything of one, ran for the server. */
function windowless(pid) {
  assert(!existsSync(join(data, 'EBWebView')), 'no webview profile was made');
  const webviews = children(pid).filter((name) => /webview|webkit/i.test(name));
  assert.deepEqual(webviews, [], 'no webview runs');
}

const report = { checkedAt: new Date().toISOString(), program: basename(built), replies };
let app, failure;
const logs = openSync(at('server.log'), 'a');
const start = () => {
  const child = spawn(program, [], {
    cwd: at('home'),
    env,
    windowsHide: true,
    // Its own group on Linux, ended whole as its service ends its unit.
    detached: !windows,
    stdio: ['ignore', logs, logs],
  });
  child.exited = new Promise((done) => child.on('exit', (code) => done(code)));
  return child;
};
/** Ends the server with everything it started, as its service's last resort does. */
const kill = async (child) => {
  try {
    if (windows)
      execFileSync('taskkill', ['/PID', String(child.pid), '/T', '/F'], { windowsHide: true });
    else process.kill(-child.pid, 'SIGKILL');
  } catch {
    // It ended by itself.
  }
  await child.exited;
};
try {
  // The release answers the updater's question.
  const checked = execFileSync(program, ['--server-check'], { env, encoding: 'utf8' });
  assert.equal(checked.trim(), 'agent-studio-server 1');

  // Started as its service starts it, it pairs by itself, at once.
  app = start();
  const installation = await until(
    'its installation, in its own data folder',
    () => existsSync(join(data, 'installation.json')),
    20_000,
  ).then(() => JSON.parse(readFileSync(join(data, 'installation.json'), 'utf8')));
  computer = installation.id;
  const peer = await until('the server online', presence, 30_000);
  report.onlineAfterMs = Date.now() - started;
  assert.deepEqual(peer.features, ['signIn', 'server']);
  log(`online after ${report.onlineAfterMs} ms, as a server`);

  // It registered its computer and the Claude CLI's login, and says whether it is signed in.
  const registered = await until(
    'its Claude account',
    async () => {
      const { fleet } = (await ask('GET', 'v1/state/meta')).meta;
      const named = fleet.computers.find((c) => c.id === installation.computerId);
      const environment = fleet.environments.find((e) => e.id === computer);
      if (named?.name !== 'QA server' || !environment) return undefined;
      const claudes = fleet.accounts.filter((a) => a.provider === 'claude').map((a) => a.id);
      const told = (await presence())?.connections ?? [];
      return fleet.connections.find(
        (c) =>
          c.environmentId === computer &&
          claudes.includes(c.accountId) &&
          told.some((h) => h.connectionId === c.id && (h.auth === 'ready' || !replies)),
      );
    },
    90_000,
  );
  account = { provider: 'claude', connectionId: registered.id };
  log('registered its computer and its Claude account');

  if (replies) {
    // A chat the phone starts is answered and saved, here and on the relay.
    const first = await phoneChat('From the phone', 'Answer with exactly the word Glockenspiel.');
    const asked = Date.now();
    const one = await request('run', first.args, ended, first.run);
    report.answeredMs = Date.now() - asked;
    assert.equal(one.status, 'complete', one.error);
    assert.match(said(one), /Glockenspiel/i);
    await until('it saved', () => saved(first.chat)?.messages[1]?.status === 'complete');
    await until(
      'its end on the relay',
      async () => (await onRelay(first.chat))?.messages[1].status === 'complete',
    );
    windowless(app.pid);
    log(`answered a phone's chat in ${report.answeredMs} ms`);
  }

  // Views of a model it cannot draw are refused at once, not after waiting for a window.
  const viewed = Date.now();
  const views = await request('toolOutputModelViews', {
    runId: crypto.randomUUID(),
    toolId: 'none',
    index: 0,
    connectionId: account.connectionId,
  });
  report.viewsAnsweredMs = Date.now() - viewed;
  report.viewsError = views.error;
  assert.equal(views.status, 'error');
  assert(report.viewsAnsweredMs < 8_000, `views answered in ${report.viewsAnsweredMs} ms`);

  // A second server on the same data ends at once.
  const second = start();
  assert.equal(await second.exited, 1, 'a second server refuses the data');
  assert.match(readFileSync(at('server.log'), 'utf8'), /Another Agent Studio server runs/);
  log('a second server on its data refused to start');

  // A reply cut short by the server's stop ends as interrupted once it starts again.
  const cut = await phoneChat(
    'Cut short',
    'Count from 1 to 300, one number per line, and nothing else.',
  );
  if (replies) {
    await relay('POST', 'v1/jobs', {
      id: cut.run,
      source: phone,
      target: computer,
      method: 'run',
      args: cut.args,
    });
    await until(
      'the long reply writing',
      () => (saved(cut.chat)?.messages[1]?.blocks?.[0]?.text?.length ?? 0) > 20,
      120_000,
    );
  } else {
    // Saved as running here, as the reply a stop cuts short is, before its grace runs out.
    await until('the running reply saved', () => saved(cut.chat)?.messages[1]?.status === 'running');
  }
  await kill(app);
  assert.equal(saved(cut.chat)?.messages[1]?.status, 'running', 'the stop left it running');
  app = start();
  await until(
    'the cut reply ended at the start',
    () => saved(cut.chat)?.messages[1]?.status === 'cancelled',
    30_000,
  );
  assert.match(saved(cut.chat).messages[1].error, /interrupted when the app closed/);
  await until('the server online again', presence, 30_000);
  await until(
    'the interrupted end on the relay',
    async () => (await onRelay(cut.chat))?.messages[1].status === 'cancelled',
  );
  log('the reply its stop cut short ended as interrupted when it started again');

  // A reply nothing runs, and no request names, ends by itself.
  const left = await phoneChat('Left running', 'Nothing asks for this reply.');
  await until(
    'the reply nothing runs ended',
    async () => /no longer running/.test((await onRelay(left.chat))?.messages[1].error ?? ''),
    90_000,
  );
  log('a reply nothing ran ended as no longer running');
  windowless(app.pid);

  // Stopped by its service, it ends as a window's close does.
  if (!windows) {
    process.kill(app.pid, 'SIGTERM');
    const code = await Promise.race([app.exited, sleep(30_000).then(() => 'still running')]);
    assert.equal(code, 0, 'it ends with code 0 when its service stops it');
    app = undefined;
    log('stopped by SIGTERM, it ended with code 0');
  }
  report.log = readFileSync(at('server.log'), 'utf8').trim().split(/\r?\n/);
  report.passed = true;
} catch (error) {
  failure = error;
  report.passed = false;
  report.error = String(error?.stack ?? error);
  report.log = existsSync(at('server.log'))
    ? readFileSync(at('server.log'), 'utf8').trim().split(/\r?\n/).slice(-20)
    : [];
} finally {
  if (app) await kill(app);
  server.close();
  console.log(JSON.stringify(report, null, 2));
  if (process.env.SERVER_QA_KEEP !== '1') rmSync(root, { recursive: true, force: true });
  else console.log(`kept ${root}`);
}
if (failure) process.exit(1);
console.log('PASS');
