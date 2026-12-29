// Opt-in check, in a real build, of the desktop window holding its chats light
// (docs/decisions/a-file-for-each-chat.md,
// 2026-12-07): the app reads every conversation without the work of its replies
// (src-tauri/core/src/light.rs), the window saves them so, and each file keeps its work; a chat that is
// opened reads its own back. It reports what the page and the app's process hold.
//
//   npm run build
//   CARGO_TARGET_DIR=<scratch> npx tauri build --debug --no-bundle --config scripts/native-light-chats.tauri.json
//   node scripts/light-chats-native-smoke.mjs <that agent-studio.exe>
//
// It writes a workspace of its own, as releases up to 1.5.0 saved theirs, or takes copies of real
// files (never the live ones): LIGHT_QA_WORKSPACE=<workspace.json> LIGHT_QA_CHECKPOINT=<sync-state.json>,
// with NODE_OPTIONS=--max-old-space-size=16000 for large ones. Everything else is its own: a desktop
// that never shows (hidden-desktop.mjs), a home folder that holds the app's data and goes with the
// run, no CLI and no WSL distribution, so it runs no agent, signs in nowhere and is not paired.
// LIGHT_QA_KEEP=1 leaves that home folder, to look at what the app saved.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, readFileSync, realpathSync, statSync, writeFileSync } from 'node:fs';
import { copyFile, mkdir, mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { hiddenDesktop } from './hidden-desktop.mjs';
import { nativePage } from './native-page.mjs';

const identifier = 'com.vinicius.agentstudio.light-qa';
const built = resolve(process.argv[2] ?? '');
assert(built.endsWith('.exe') && existsSync(built), 'Name the executable of the QA build.');
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const mb = (n) => `${Math.round(n / 1048576)} MB`;
const started = Date.now();
const log = (text) => console.log(`[${((Date.now() - started) / 1000).toFixed(1)}s] ${text}`);
async function until(what, check, ms = 180_000) {
  for (const deadline = Date.now() + ms; ; await sleep(250)) {
    const found = await check();
    if (found) return found;
    assert(Date.now() < deadline, `Timed out: ${what}`);
  }
}

// A workspace whose replies recorded work, unless copies of real files are given.
function written() {
  const reply = (n, m) => ({
    id: crypto.randomUUID(),
    role: 'assistant',
    blocks: [
      {
        type: 'reasoning',
        id: `r-${n}-${m}`,
        revision: 1,
        text: 'Thinking. '.repeat(400),
        truncated: false,
      },
      ...Array.from({ length: 40 }, (_, call) => ({
        type: 'activity',
        text: 'Run command',
        tool: {
          id: `call-${n}-${m}-${call}`,
          revision: 2,
          category: 'tool',
          name: 'Run command',
          status: 'complete',
          commandRun: true,
          command: `node build.mjs --part ${call} ${'--flag '.repeat(300)}`,
          facts: [],
          sources: [],
          agents: [],
        },
      })),
      { type: 'markdown', text: `Answer ${m} of chat ${n}.` },
    ],
    fileChanges: {
      revision: 1,
      edits: [
        {
          id: `edit-${n}-${m}`,
          files: [
            {
              path: `C:\\Projects\\qa\\file-${m}.ts`,
              kind: 'modified',
              hunks: [
                {
                  oldStart: 1,
                  oldLines: 200,
                  newStart: 1,
                  newLines: 200,
                  lines: Array.from({ length: 200 }, (_, line) => ` const value${line} = ${m};`),
                },
              ],
            },
          ],
        },
      ],
    },
    status: 'complete',
    createdAt: '2026-12-07T00:00:00.000Z',
  });
  const conversations = Array.from({ length: 60 }, (_, n) => ({
    id: crypto.randomUUID(),
    title: `Light QA ${n}`,
    createdAt: '2026-12-07T00:00:00.000Z',
    updatedAt: `2026-12-07T00:00:${String(n % 60).padStart(2, '0')}.000Z`,
    settings: { provider: 'codex', model: '', reasoning: '', instructions: '' },
    ...(n % 2 ? { archived: true } : {}),
    location: { computerId: crypto.randomUUID(), environmentId: crypto.randomUUID(), path: '' },
    messages: Array.from({ length: 6 }, (_, m) => [
      {
        id: crypto.randomUUID(),
        role: 'user',
        blocks: [{ type: 'markdown', text: `Do part ${m}.` }],
        status: 'complete',
        createdAt: '2026-12-07T00:00:00.000Z',
      },
      reply(n, m),
    ]).flat(),
  }));
  const fleet = { computers: [], environments: [], accounts: [], connections: [] };
  const workspace = {
    version: 3,
    preferences: { lastProvider: 'codex', modelByProvider: {}, reasoningByProvider: {} },
    fleet,
    conversations,
  };
  const checkpoint = {
    url: 'https://relay.invalid',
    instanceId: 'light-qa',
    base: { fleet, conversations },
    revisions: { revision: 1, metaRevision: 1, chats: {} },
  };
  return {
    workspace: Buffer.from(JSON.stringify(workspace)),
    checkpoint: Buffer.from(JSON.stringify(checkpoint)),
  };
}
const source = process.env.LIGHT_QA_WORKSPACE
  ? {
      workspace: readFileSync(process.env.LIGHT_QA_WORKSPACE),
      checkpoint: readFileSync(process.env.LIGHT_QA_CHECKPOINT),
    }
  : written();

// A conversation as text, without what a start of the app changes in it and with its fields in
// one order. Assertion messages never print a conversation.
const sorted = (value) =>
  Array.isArray(value)
    ? value.map(sorted)
    : value && typeof value === 'object'
      ? Object.fromEntries(
          Object.keys(value)
            .sort()
            .map((key) => [key, sorted(value[key])]),
        )
      : value;
// A conversation's text without what a start of the app changes in it (where it is listed, and a
// reply that was running, which reads as interrupted), and the work its replies recorded alone.
// Kept as hashes: the real files run to hundreds of megabytes, and no message prints a chat.
const hash = (value) =>
  createHash('sha256')
    .update(JSON.stringify(sorted(value)))
    .digest('hex');
const heavy = (message) =>
  message.blocks.filter((block) => block.type !== 'markdown').length +
  (message.fileChanges?.edits.length ?? 0);
const messages = (c) => [...c.messages, ...(c.rewind?.removed ?? [])];
const signature = ({ archived, location, ...rest }) => ({
  whole: hash(rest),
  work: hash(
    messages(rest).map((m) => [
      m.id,
      m.blocks.filter((block) => block.type !== 'markdown'),
      m.fileChanges ?? null,
    ]),
  ),
  running: messages(rest).some((m) => m.status === 'running'),
});
/** Each conversation of a workspace file that holds them itself, one at a time. */
function* chatsOf(buffer) {
  const key = Buffer.from('"conversations":[');
  let depth = 0;
  let start = -1;
  let text = false;
  for (let i = buffer.indexOf(key) + key.length; i < buffer.length; i++) {
    const c = buffer[i];
    if (text) {
      if (c === 92) i++;
      else if (c === 34) text = false;
    } else if (c === 34) text = true;
    else if (c === 123) {
      if (depth++ === 0) start = i;
    } else if (c === 125) {
      if (--depth === 0) yield JSON.parse(buffer.toString('utf8', start, i + 1));
    } else if (c === 93 && depth === 0) return;
  }
}
const expected = new Map();
let recorded = 0;
let largest = { id: '', bytes: 0 };
for (const chat of chatsOf(source.workspace)) {
  expected.set(chat.id, signature(chat));
  recorded += messages(chat).reduce((count, m) => count + heavy(m), 0);
  const bytes = JSON.stringify(chat.messages).length;
  if (bytes > largest.bytes) largest = { id: chat.id, bytes };
}
const before = { length: expected.size };
/** What the app saved, a conversation at a time: nothing until every one has a file of its own. */
function* savedChats(data) {
  // A file that still holds its conversations runs to hundreds of megabytes.
  const file = join(data, 'workspace.json');
  if (statSync(file).size > 64 * 1048576) return;
  const list = JSON.parse(readFileSync(file, 'utf8'));
  if (list.version !== 4) return;
  for (const chat of list.chats)
    yield JSON.parse(readFileSync(join(data, 'chats', chat.file), 'utf8'));
}

// The app keeps its data under the home folder, whose real path it checks as it starts.
const root = realpathSync.native(await mkdtemp(join(tmpdir(), 'studio-light-chats-')));
const at = (...path) => join(root, ...path);
const local = at('home/AppData/Local');
const data = join(local, identifier);
for (const folder of ['app', 'home/Documents', 'home/AppData/Roaming'])
  await mkdir(at(folder), { recursive: true });
await mkdir(data, { recursive: true });
await copyFile(built, at('app/agent-studio.exe'));
// Windows looks beside the app first: a wsl.exe that knows no distribution.
await copyFile(process.execPath, at('app/wsl.exe'));
// As a release up to 1.5.0 left its files, and nothing that reaches outside this run.
writeFileSync(join(data, 'workspace.json'), source.workspace);
writeFileSync(join(data, 'sync-state.json'), source.checkpoint);
writeFileSync(join(data, 'tray.json'), JSON.stringify({ closeToTray: false }));
writeFileSync(
  join(data, 'cli-updates.json'),
  JSON.stringify({ claude: false, codex: false, gemini: false }),
);
log(
  `seeded ${before.length} conversations with ${recorded} recorded calls, notes and edits: workspace ${mb(source.workspace.length)}, checkpoint ${mb(source.checkpoint.length)}`,
);

const system = process.env.SystemRoot;
const env = Object.fromEntries(
  Object.entries(process.env).filter(
    ([name]) => !/^(path$|claude|anthropic|codex|openai|agent_studio)/i.test(name),
  ),
);
Object.assign(env, {
  PATH: [join(system, 'System32'), system].join(';'),
  HOME: at('home'),
  USERPROFILE: at('home'),
  LOCALAPPDATA: local,
  APPDATA: at('home/AppData/Roaming'),
  // A debugging port of its own; Windows draws no GPU surface on a desktop that never shows.
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:
    '--remote-debugging-port=0 --disable-gpu --disable-features=CalculateNativeWinOcclusion',
});
const desktop = hiddenDesktop(env);
const app = await desktop.start(at('app/agent-studio.exe'), root);
const attach = () =>
  until('the page', async () => {
    const port = join(data, 'EBWebView/DevToolsActivePort');
    if (existsSync(port))
      return nativePage(readFileSync(port, 'utf8').split('\n')[0], 'http://tauri.localhost/').catch(
        () => {},
      );
  });
/** Private memory of the app's process and of its page's, as Windows counts it. */
function memory() {
  const script = `
    $all = Get-CimInstance Win32_Process
    $app = $all | Where-Object { $_.ProcessId -eq ${app} }
    $page = $all | Where-Object { $_.Name -eq 'msedgewebview2.exe' -and $_.CommandLine -like '*--type=renderer*' -and $_.CommandLine -like '*${identifier}*' }
    $private = { param($id) (Get-Process -Id $id).PrivateMemorySize64 }
    @{ app = (& $private $app.ProcessId); page = ($page | ForEach-Object { & $private $_.ProcessId } | Measure-Object -Maximum).Maximum } | ConvertTo-Json`;
  return JSON.parse(
    execFileSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', script], {
      encoding: 'utf8',
      windowsHide: true,
    }),
  );
}

const report = { checkedAt: new Date().toISOString(), conversations: before.length, recorded };
let page, failure;
try {
  page = await attach();
  await page.waitFor(() => !!window.__TAURI_INTERNALS__?.invoke);
  assert.equal(await page.invoke('plugin:app|identifier'), identifier);
  await page.quitOnClose();
  await page.invoke('set_desktop_notifications', { enabled: false, sound: false });
  const banner = () =>
    page.evaluate(() => document.querySelector('.error-banner')?.textContent ?? null);
  await until('the workspace', async () => {
    assert.equal(await banner(), null);
    return page.evaluate(
      () => document.querySelector('[aria-label="New conversation"]')?.disabled === false,
    );
  });
  // How long the page took from its start until it showed the workspace.
  const loadedAfter = () => page.evaluate(() => Math.round(performance.now()));
  report.loadMs = await loadedAfter();
  log(`workspace loaded, ${report.loadMs} ms into the page`);
  const heap = async () => {
    await page.cdp('HeapProfiler.enable');
    await page.cdp('HeapProfiler.collectGarbage');
    return (await page.cdp('Runtime.getHeapUsage')).usedSize;
  };
  const measure = async (label) => {
    const held = { heap: await heap(), ...memory() };
    log(
      `${label}: page heap ${mb(held.heap)}, page process ${mb(held.page)}, app process ${mb(held.app)}`,
    );
    return held;
  };
  // The start's save: every chat in History, each sent light and saved with its work.
  /** Compares what the app saved with what it was given. Returns how many chats it holds. */
  const check = (label) => {
    let chats = 0;
    let interrupted = 0;
    for (const conversation of savedChats(data)) {
      chats++;
      const was = expected.get(conversation.id);
      const now = signature(conversation);
      assert(was, `${label}: ${conversation.id} is new`);
      // No reply's recorded work may change, whatever else a start does.
      if (now.work !== was.work) assert.fail(`${label}: the work of ${conversation.id} differs`);
      if (now.whole !== was.whole) {
        if (!was.running) assert.fail(`${label}: ${conversation.id} differs`);
        interrupted++;
      }
    }
    if (chats) assert.equal(chats, expected.size, `${label}: conversations`);
    return { chats, interrupted };
  };
  // The start's save gives every chat a file: each was sent light and saved with its work.
  const first = await until('the start to be saved', async () => {
    assert.equal(await banner(), null);
    try {
      const found = check('after the start');
      return found.chats ? found : undefined;
    } catch (error) {
      // A save gave a conversation another file since the list was read.
      if (!['ENOENT', 'EPERM', 'EBUSY'].includes(error.code)) throw error;
    }
  });
  report.interrupted = first.interrupted;
  log(
    `start saved: every reply’s work as it was (${first.interrupted} chats held a reply that was running)`,
  );
  await sleep(5000);
  report.start = await measure('after the start');

  // Opening a chat reads its work back from its file.
  await page.evaluate(() =>
    [...document.querySelectorAll('[role="tab"]')]
      .find((tab) => /^History/.test(tab.textContent))
      ?.click(),
  );
  await until('the History list', () =>
    page.evaluate((id) => !!document.querySelector(`[data-conversation="${id}"]`), largest.id),
  );
  await page.click(`[data-conversation="${largest.id}"]`);
  await until('its Work history', () =>
    page.evaluate(() =>
      [...document.querySelectorAll('summary')].some((s) => s.textContent.includes('Work history')),
    ),
  );
  log(`opened the largest chat (${mb(largest.bytes)})`);
  await sleep(3000);
  report.opened = await measure('with the largest chat open');
  // Changing it saves it whole again, and changes no other file.
  check('after opening a chat');

  // The window asks the app for what a change of a chat changed, and the app alone writes it
  // (src-tauri/core/src/chats.rs): rewinding the open chat to its last message of the user's sets
  // that message and its reply aside with their work, and Undo rewind brings both back as they
  // were.
  const savedChat = (id) => {
    try {
      for (const conversation of savedChats(data)) if (conversation.id === id) return conversation;
    } catch (error) {
      // A save gave the conversation another file since the list was read.
      if (!['ENOENT', 'EPERM', 'EBUSY'].includes(error.code)) throw error;
    }
  };
  // What a rewind and its undo leave as it was.
  const kept = ({ archived, location, historyRevision, updatedAt, rewind, ...rest }) => hash(rest);
  const original = savedChat(largest.id);
  const press = (label) =>
    page.evaluate((label) => {
      const buttons = [...document.querySelectorAll('button')].filter(
        (button) => button.textContent.trim() === label && !button.disabled,
      );
      buttons.at(-1)?.click();
      return buttons.length;
    }, label);
  assert((await press('Rewind here')) > 0, 'the open chat offers Rewind here');
  const rewound = await until('the rewind to be saved', () => {
    const now = savedChat(largest.id);
    return now?.rewind?.removed.length === 2 ? now : undefined;
  });
  assert.equal(rewound.messages.length, original.messages.length - 2);
  assert.deepEqual(
    rewound.rewind.removed.map((m) => m.id),
    original.messages.slice(-2).map((m) => m.id),
  );
  assert.equal(signature(rewound).work, signature(original).work, 'the work a rewind set aside');
  log('rewound the open chat: its last message and reply set aside with their work');
  await until('Undo rewind', async () => (await press('Undo rewind')) > 0);
  const undone = await until('the undo to be saved', () => {
    const now = savedChat(largest.id);
    return now && !now.rewind && now.messages.length === original.messages.length
      ? now
      : undefined;
  });
  assert.equal(kept(undone), kept(original), 'the chat after Undo rewind');
  assert.equal(signature(undone).work, signature(original).work, 'the work after Undo rewind');
  expected.set(largest.id, signature(undone));
  log('undid the rewind: the chat is saved as it was');
  check('after a rewind and its undo');

  // A reload reads everything again.
  await page.cdp('Page.reload');
  page.close();
  await sleep(1500);
  page = await attach();
  await until('the workspace again', () =>
    page.evaluate(
      () => document.querySelector('[aria-label="New conversation"]')?.disabled === false,
    ),
  );
  report.reloadMs = await loadedAfter();
  log(`workspace loaded again, ${report.reloadMs} ms into the page`);
  await sleep(8000);
  assert.equal(await banner(), null);
  check('after a reload');
  report.reloaded = await measure('after a reload');
  console.log(JSON.stringify(report, null, 2));
  log('PASSED');
} catch (error) {
  failure = error;
} finally {
  await page?.button('Close window').catch(() => {});
  page?.close();
  await sleep(3000);
  desktop.close();
  if (!process.env.LIGHT_QA_KEEP) await rm(root, { recursive: true, force: true }).catch(() => {});
  else log(`kept ${root}`);
}
if (failure) {
  console.error(failure);
  process.exit(1);
}
// The debugging socket can outlive its close request and keep Node running.
process.exit(0);
