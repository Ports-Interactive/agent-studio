// Opt-in check, in a real build, of the app running a scheduled workflow from start to end with no
// window (docs/RUST-MIGRATION.md, ticket 7; src-tauri/core/src/workflows/): the app starts with a
// page that runs no script at all, finds in this computer's own store a workflow whose schedule is
// due, starts its run, whose agent, a real Claude, answers in a chat of the run's own, and ends the
// run with what it said. Then it starts again with its window, which lists the run through the app,
// and the slot that ran starts nothing more.
//
//   npm run build
//   CARGO_TARGET_DIR=<scratch> npx tauri build --debug --no-bundle --config scripts/native-app-workflows.tauri.json
//   node scripts/app-workflows-native-smoke.mjs <that agent-studio.exe>
//
// It runs one real Claude reply (Haiku, a word) with the CLI's own login, which CLAUDE_CONFIG_DIR
// names where it is set, as in a Claude Code session; strip the session's other CLAUDE* variables
// first. Everything else is its own: a home folder that holds the app's data and goes with the run,
// and a desktop that never shows. APP_WORKFLOWS_QA_KEEP=1 leaves the home folder.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import {
  existsSync,
  readdirSync,
  readFileSync,
  realpathSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { copyFile, mkdir, mkdtemp, rm } from 'node:fs/promises';
import { homedir, tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { hiddenDesktop } from './hidden-desktop.mjs';
import { nativePage } from './native-page.mjs';

const identifier = 'com.vinicius.agentstudio.app-workflows-qa';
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

// The app's own home, as app-sends-native-smoke.mjs makes it.
const root = realpathSync.native(await mkdtemp(join(tmpdir(), 'studio-app-workflows-')));
const at = (...path) => join(root, ...path);
const local = at('home/AppData/Local');
const data = join(local, identifier);
const flows = join(data, 'workflows');
for (const folder of ['app', 'home/Documents', 'home/AppData/Roaming'])
  await mkdir(at(folder), { recursive: true });
await mkdir(flows, { recursive: true });
await copyFile(built, at('app/agent-studio.exe'));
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

// This computer, with its Claude on the CLI's own login, as a window registered them before.
const installation = {
  id: crypto.randomUUID(),
  computerId: crypto.randomUUID(),
  name: 'Workflows QA',
  platform: 'windows',
};
writeFileSync(join(data, 'installation.json'), JSON.stringify(installation));
const [account, connection, workflow] = [0, 1, 2].map(() => crypto.randomUUID());
const now = Date.now();
const iso = (ms) => new Date(ms).toISOString();
writeFileSync(
  join(data, 'workspace.json'),
  JSON.stringify({
    version: 3,
    fleet: {
      computers: [{ id: installation.computerId, name: installation.name }],
      environments: [
        {
          id: installation.id,
          computerId: installation.computerId,
          name: 'Windows',
          platform: 'windows',
        },
      ],
      accounts: [{ id: account, name: 'QA', provider: 'claude', purpose: 'personal' }],
      connections: [
        { id: connection, environmentId: installation.id, accountId: account, profile: 'existing' },
      ],
    },
    preferences: { lastProvider: 'claude', modelByProvider: {}, reasoningByProvider: {} },
    conversations: [],
  }),
);
// A workflow its window saved in this computer's own store, due every day at a minute gone by: its
// schedule was set before that, so the slot runs once, here, as the app starts.
const daily = iso(now - 2 * 60_000).slice(11, 16);
const word = 'Glockenspiel';
const body = {
  name: 'Workflows QA',
  description: '',
  graph: {
    nodes: [
      {
        id: 'start',
        key: 'start',
        type: 'start',
        title: 'Every day',
        config: {
          trigger: 'schedule',
          schedules: [
            {
              id: 'daily',
              every: 'days',
              interval: 1,
              at: daily,
              timezone: 'UTC',
              since: iso(now - 10 * 60_000),
            },
          ],
        },
      },
      {
        id: 'say',
        key: 'say',
        type: 'agent',
        title: 'Say',
        config: {
          provider: 'claude',
          connectionId: connection,
          model: 'haiku',
          reasoning: '',
          prompt: `Answer with exactly the word ${word}.`,
        },
      },
      { id: 'end', key: 'end', type: 'end', title: 'End', config: { output: '{{say.output}}' } },
    ],
    edges: [
      { id: 'a', source: 'start', target: 'say' },
      { id: 'b', source: 'say', target: 'end' },
    ],
  },
  runsOn: installation.id,
  elsewhere: true,
  createdAt: iso(now - 60 * 60_000),
  updatedAt: iso(now - 60 * 60_000),
  createdBy: { kind: 'user' },
  updatedBy: { kind: 'user' },
};
writeFileSync(
  join(flows, 'index.json'),
  JSON.stringify({ version: 1, revision: 1, removed: {}, leases: {} }),
);
writeFileSync(
  join(flows, `doc-${workflow}.json`),
  JSON.stringify({
    id: workflow,
    kind: 'definition',
    revision: 1,
    updatedAt: body.updatedAt,
    body,
    changedAt: 1,
    seq: 0,
  }),
);

/** The runs the store holds, read from its own files. */
function runs() {
  const found = [];
  for (const name of readdirSync(flows).filter((name) => /^doc-.*\.json$/.test(name)))
    try {
      const doc = JSON.parse(readFileSync(join(flows, name), 'utf8'));
      if (doc.kind === 'run') found.push(doc);
    } catch {
      // Replaced by a write meanwhile: read again with the next look.
    }
  return found;
}
/** A chat as the app saved it. */
function saved(id) {
  try {
    const list = JSON.parse(readFileSync(join(data, 'workspace.json'), 'utf8'));
    const entry = list.version === 4 && list.chats.find((chat) => chat.id === id);
    return entry && JSON.parse(readFileSync(join(data, 'chats', entry.file), 'utf8'));
  } catch {
    return undefined;
  }
}
const text = (message) =>
  message.blocks
    .filter((block) => block.type === 'markdown')
    .map((block) => block.text)
    .join('\n');

const report = { checkedAt: new Date().toISOString(), slot: daily };
// A page that runs no script: nothing of the window takes part.
let desktop = hiddenDesktop({
  ...env,
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `${env.WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS} --blink-settings=scriptEnabled=false`,
});
let app, page, failure;
/** Ends the app with everything it started. */
const end = () => {
  try {
    if (app)
      execFileSync('taskkill', ['/PID', String(app), '/T', '/F'], {
        windowsHide: true,
        stdio: 'ignore',
      });
  } catch {
    // It ended by itself.
  }
  app = undefined;
};
try {
  app = await desktop.start(at('app/agent-studio.exe'), root);
  const begun = await until('the scheduled run', () => runs()[0], 120_000);
  report.runStartedMs = Date.now() - started;
  assert.equal(begun.body.createdBy.kind, 'schedule');
  assert.equal(begun.body.definition.id, workflow);
  log('the schedule started its run, with no window');
  const ended = await until(
    'the run’s end',
    () => {
      const run = runs().find((run) => run.id === begun.id);
      assert(run?.body.status !== 'failed', JSON.stringify(run?.body));
      return run?.body.status === 'completed' && run;
    },
    240_000,
  );
  report.runEndedMs = Date.now() - started;
  report.output = ended.body.output;
  assert.match(ended.body.output, new RegExp(word, 'i'));
  const [agent] = ended.body.agents;
  const chat = saved(agent.conversationId);
  assert(chat, 'its agent’s chat is saved');
  assert.deepEqual(
    chat.messages.map((message) => `${message.role}: ${message.status}`),
    ['user: complete', 'assistant: complete'],
  );
  assert.equal(text(chat.messages[0]), `Answer with exactly the word ${word}.`);
  assert.equal(chat.messages[0].sentBy, 'workflow');
  assert.match(text(chat.messages[1]), new RegExp(word, 'i'));
  log(`the run ended with "${report.output}", with no window`);

  // The app again, with its window, which lists the run through the app.
  end();
  desktop.close();
  rmSync(join(data, 'EBWebView/DevToolsActivePort'), { force: true });
  desktop = hiddenDesktop(env);
  app = await desktop.start(at('app/agent-studio.exe'), root);
  const port = await until('the debugging port', () => {
    const file = join(data, 'EBWebView/DevToolsActivePort');
    return existsSync(file) && readFileSync(file, 'utf8').split('\n')[0];
  });
  page = await until('the page', async () =>
    nativePage(port, 'http://tauri.localhost/').catch(() => undefined),
  );
  await page.waitFor(() => !!window.__TAURI_INTERNALS__?.invoke);
  assert.equal(await page.invoke('plugin:app|identifier'), identifier);
  await page.quitOnClose();
  await page.invoke('set_desktop_notifications', { enabled: false, sound: false });
  assert.equal(await page.invoke('app_runs_workflows'), true, 'the app runs workflows');
  const listed = await until('the store, through the app', async () => {
    const answer = await page
      .invoke('workflow_store', { request: { op: 'list', since: 0 } })
      .catch(() => undefined);
    return answer?.docs?.some((doc) => doc.id === begun.id) && answer;
  });
  assert.equal(listed.store, 'local');
  assert.equal(listed.docs.find((doc) => doc.id === begun.id).status, 'completed');
  const state = await page.invoke('workflows_state');
  assert.equal(state.mode, 'local');
  // The slot that ran starts nothing more.
  await sleep(8_000);
  assert.deepEqual(
    runs().map((run) => run.id),
    [begun.id],
  );
  assert.deepEqual(page.errors, []);
  report.passed = true;
  log('PASS');
} catch (error) {
  failure = error;
  report.runs = runs();
} finally {
  try {
    await page?.invoke('set_close_to_tray', { enabled: false }).catch(() => {});
    await page?.button('Close window').catch(() => {});
  } catch {
    // The app ends with its desktop.
  }
  await sleep(2000);
  end();
  desktop.close();
  await mkdir(resolve('artifacts'), { recursive: true });
  writeFileSync(
    resolve('artifacts', 'app-workflows-native-result.json'),
    JSON.stringify({ ...report, failure: failure && String(failure) }, null, 2),
  );
  if (!process.env.APP_WORKFLOWS_QA_KEEP)
    await rm(root, { recursive: true, force: true }).catch(() => {});
}
if (failure) throw failure;
process.exit(0);
