// Opt-in check, in a real build, of the app recording a reply in its chat itself
// (docs/decisions/one-core.md; src-tauri/core/src/reply_record.rs): a reply the window started
// goes on while the window holds no page at all, is saved as it goes and in full at its end, and the
// window shows it whole once it loads again. As it goes only what is new in it is written: its chat has
// the same file until the reply ends (src-tauri/core/src/chat_additions.rs).
//
//   npm run build
//   CARGO_TARGET_DIR=<scratch> npx tauri build --debug --no-bundle --config scripts/native-reply-record.tauri.json
//   node scripts/reply-record-native-smoke.mjs <that agent-studio.exe>
//
// It runs one real Claude reply (Haiku: a shell command, then a word) with the CLI's own login,
// which CLAUDE_CONFIG_DIR names where it is set, as in a Claude Code session; strip the session's
// other CLAUDE* variables first. Everything else is its own: a home folder that holds the app's
// data and goes with the run, and a desktop that never shows. REPLY_RECORD_QA_KEEP=1 leaves the
// home folder.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, realpathSync, writeFileSync } from 'node:fs';
import { copyFile, mkdir, mkdtemp, rm } from 'node:fs/promises';
import { homedir, tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { hiddenDesktop } from './hidden-desktop.mjs';
import { nativePage } from './native-page.mjs';
import { savedChat } from './saved-files.mjs';

const identifier = 'com.vinicius.agentstudio.reply-record-qa';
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

// The app's own home, as light-chats-native-smoke.mjs makes it.
const root = realpathSync.native(await mkdtemp(join(tmpdir(), 'studio-reply-record-')));
const at = (...path) => join(root, ...path);
const local = at('home/AppData/Local');
const data = join(local, identifier);
for (const folder of ['app', 'home/Documents', 'home/AppData/Roaming'])
  await mkdir(at(folder), { recursive: true });
await mkdir(data, { recursive: true });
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
const chatId = crypto.randomUUID();
/** The chat as the app saved it in its own files: its reply, its own file, and what was added beside that. */
function saved() {
  const list = JSON.parse(readFileSync(join(data, 'workspace.json'), 'utf8'));
  const entry = list.version === 4 && list.chats.find(({ id }) => id === chatId);
  if (!entry) return {};
  const beside = join(data, 'chat-additions', `${entry.file}l`);
  try {
    const added = existsSync(beside) ? readFileSync(beside, 'utf8') : '';
    const reply = savedChat(data, entry).messages.find(({ role }) => role === 'assistant');
    return { reply, file: entry.file, added };
  } catch {
    // Replaced by a save meanwhile: read again with the next look.
    return {};
  }
}

const now = new Date().toISOString();
writeFileSync(
  join(data, 'workspace.json'),
  JSON.stringify({
    version: 3,
    fleet: { computers: [], environments: [], accounts: [], connections: [] },
    preferences: { lastProvider: 'claude', modelByProvider: {}, reasoningByProvider: {} },
    conversations: [
      {
        id: chatId,
        title: 'Reply record QA',
        titleStatus: 'fallback',
        createdAt: now,
        updatedAt: now,
        settings: { provider: 'claude', model: 'haiku', reasoning: '', instructions: '' },
        messages: [],
      },
    ],
  }),
);
const asked =
  'Run the shell command `ping -n 9 127.0.0.1` once, which takes about eight seconds, then answer with exactly the word Done.';
const desktop = hiddenDesktop(env);
const report = { checkedAt: new Date().toISOString() };
let page, failure;
try {
  const app = await desktop.start(at('app/agent-studio.exe'), root);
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
  const loaded = () =>
    page.evaluate(
      () => document.querySelector('[aria-label="New conversation"]')?.disabled === false,
    );
  await until('the workspace', loaded);
  assert.equal(await page.invoke('app_records_replies'), true, 'the app records replies');

  // In History, as a chat saved before this start of the app.
  await page.evaluate(() =>
    [...document.querySelectorAll('[role="tab"]')]
      .find((tab) => tab.innerText.trim().startsWith('History'))
      ?.click(),
  );
  await until('the chat', () =>
    page.evaluate(() =>
      [...document.querySelectorAll('.conversation-item')].some((row) =>
        row.innerText.includes('Reply record QA'),
      ),
    ),
  );
  await page.evaluate(() =>
    [...document.querySelectorAll('.conversation-item')]
      .find((row) => row.innerText.includes('Reply record QA'))
      .click(),
  );
  await until('its composer', () =>
    page.evaluate(() => !!document.querySelector('[aria-label="Message"]')),
  );
  await page.evaluate((text) => {
    const box = document.querySelector('[aria-label="Message"]');
    const setter = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set;
    box.focus();
    setter.call(box, text);
    box.dispatchEvent(new Event('input', { bubbles: true }));
  }, asked);
  // Sent as the reader sends it, once the computer's Claude reads as ready.
  const sendable = () =>
    page.evaluate(() => {
      const send = [...document.querySelectorAll('button')].find(
        (button) => button.getAttribute('aria-label') === 'Send message',
      );
      return !!send && !send.disabled;
    });
  await until('the message ready to send', sendable, 60_000).catch(async (error) => {
    report.composer = await page.evaluate(() => document.querySelector('main')?.innerText);
    throw error;
  });
  await page.button('Send message');
  await until('the reply’s place in the chat', () => saved().reply?.status === 'running', 30_000);
  log('the window sent the message and the reply runs');

  // The window holds no page from here on, before the reply ran its call: nothing of it saves the
  // reply.
  await page.cdp('Page.navigate', { url: 'about:blank' });
  page.close();
  page = undefined;
  const blank = Date.now();
  log('the window holds no page');
  // What the app saves of it from here on, with no page: each copy seen while it still ran, then
  // its end.
  const before = JSON.stringify(saved().reply);
  const seen = new Set();
  const own = new Set();
  let added = '';
  const whole = await until(
    'the reply’s end, with no page',
    () => {
      const now = saved();
      if (!now.reply) return undefined;
      if (now.reply.status !== 'running') return now;
      const text = JSON.stringify(now.reply);
      if (text !== before) seen.add(text);
      own.add(now.file);
      if (now.added) ({ added } = now);
      return undefined;
    },
    240_000,
  );
  const ended = whole.reply;
  report.savedWhileRunningWithoutPage = seen.size;
  report.endedWithoutPageMs = Date.now() - blank;
  assert.equal(ended.status, 'complete', JSON.stringify(ended.error ?? ended.status));
  const text = ended.blocks
    .filter((block) => block.type === 'markdown')
    .map((block) => block.text)
    .join('\n');
  assert.match(text, /Done/, 'the answer is saved');
  const call = ended.blocks.find((block) => block.tool?.command?.includes('ping'));
  assert.equal(call?.tool.status, 'complete', 'the call’s outcome is saved');
  assert(typeof ended.durationMs === 'number', 'how long it ran is saved');
  assert(ended.usage, 'what it used is saved');
  report.savedBlocks = ended.blocks.length;
  report.savesBesideTheChat = added.split('\n').length - 1;
  report.bytesBesideTheChat = added.length;
  assert(report.savesBesideTheChat > 0, 'what the reply came to was added beside its chat');
  assert(own.size === 1, `the chat had ${own.size} files while its reply ran`);
  assert(!own.has(whole.file) && !whole.added, 'the chat is written whole as the reply ended');
  report.answer = text;
  log(`the reply ended with no page, saved whole: ${ended.blocks.length} blocks, "${text}"`);

  // The window again, which shows the reply as the app saved it.
  const empty = await until('the empty page', async () =>
    nativePage(await port(), 'about:blank').catch(() => undefined),
  );
  await empty.cdp('Page.navigate', { url: 'http://tauri.localhost/' });
  empty.close();
  page = await attach();
  await page.waitFor(() => !!window.__TAURI_INTERNALS__?.invoke);
  await until('the workspace once more', loaded);
  await page.evaluate(() => {
    const row = [...document.querySelectorAll('.conversation-item')].find((item) =>
      item.innerText.includes('Reply record QA'),
    );
    row?.click();
  });
  await until('the reply in the window', () =>
    page.evaluate(() => document.querySelector('main')?.innerText.includes('Done')),
  );
  assert.deepEqual(page.errors, []);

  // What another program kept from going with its chat holds the app back once as it quits, and no longer.
  writeFileSync(join(data, 'chat-additions', `${crypto.randomUUID()}.1.jsonl`), '');
  await page.button('Close window');
  const quit = Date.now();
  await until('the app’s end', () => {
    try {
      return !process.kill(app, 0);
    } catch {
      return true;
    }
  });
  page = undefined;
  report.quitMs = Date.now() - quit;
  log(`the app quit after ${report.quitMs} ms`);
  report.passed = true;
  log('PASS');
} catch (error) {
  failure = error;
} finally {
  try {
    await page?.invoke('set_close_to_tray', { enabled: false }).catch(() => {});
    await page?.button('Close window').catch(() => {});
  } catch {
    // The app ends with its desktop.
  }
  await sleep(2000);
  desktop.close();
  await mkdir(resolve('artifacts'), { recursive: true });
  writeFileSync(
    resolve('artifacts', 'reply-record-native-result.json'),
    JSON.stringify({ ...report, failure: failure && String(failure) }, null, 2),
  );
  if (!process.env.REPLY_RECORD_QA_KEEP)
    await rm(root, { recursive: true, force: true }).catch(() => {});
}
if (failure) throw failure;
process.exit(0);
