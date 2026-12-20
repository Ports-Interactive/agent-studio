// Opt-in check, in a real build, of the app sending a chat's messages itself
// (docs/RUST-MIGRATION.md, ticket 5; src-tauri/core/src/sends.rs): the window asks it to send one,
// queues another behind the reply and then holds no page at all, and the app sends the queued one
// once that reply ends. The window shows both once it loads again.
//
//   npm run build
//   CARGO_TARGET_DIR=<scratch> npx tauri build --debug --no-bundle --config scripts/native-app-sends.tauri.json
//   node scripts/app-sends-native-smoke.mjs <that agent-studio.exe>
//
// It runs two real Claude replies (Haiku: a shell command, then a word each) with the CLI's own
// login, which CLAUDE_CONFIG_DIR names where it is set, as in a Claude Code session; strip the
// session's other CLAUDE* variables first. Everything else is its own: a home folder that holds the
// app's data and goes with the run, and a desktop that never shows. APP_SENDS_QA_KEEP=1 leaves the
// home folder.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, realpathSync, writeFileSync } from 'node:fs';
import { copyFile, mkdir, mkdtemp, rm } from 'node:fs/promises';
import { homedir, tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { hiddenDesktop } from './hidden-desktop.mjs';
import { nativePage } from './native-page.mjs';

const identifier = 'com.vinicius.agentstudio.app-sends-qa';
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
const root = realpathSync.native(await mkdtemp(join(tmpdir(), 'studio-app-sends-')));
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
/** The chat and the queue as the app saved them, read from its own files. */
function saved() {
  try {
    const list = JSON.parse(readFileSync(join(data, 'workspace.json'), 'utf8'));
    const entry = list.version === 4 && list.chats.find((chat) => chat.id === chatId);
    if (!entry) return { messages: [], queue: [] };
    const chat = JSON.parse(readFileSync(join(data, 'chats', entry.file), 'utf8'));
    return { messages: chat.messages, queue: list.rest?.queuedMessages ?? [] };
  } catch {
    // Replaced by a save meanwhile: read again with the next look.
    return undefined;
  }
}
const text = (message) =>
  message.blocks
    .filter((block) => block.type === 'markdown')
    .map((block) => block.text)
    .join('\n');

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
        title: 'App sends QA',
        titleStatus: 'fallback',
        createdAt: now,
        updatedAt: now,
        settings: { provider: 'claude', model: 'haiku', reasoning: '', instructions: '' },
        messages: [],
      },
    ],
  }),
);
const first =
  'Run the shell command `ping -n 9 127.0.0.1` once, which takes about eight seconds, then answer with exactly the word Marimba.';
const second = 'Which word did I ask you to answer with? Answer with that word alone, in capitals.';
const desktop = hiddenDesktop(env);
const report = { checkedAt: new Date().toISOString() };
let page, failure;
try {
  await desktop.start(at('app/agent-studio.exe'), root);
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
  assert.equal(await page.invoke('app_sends_messages'), true, 'the app sends');

  // In History, as a chat saved before this start of the app.
  await page.evaluate(() =>
    [...document.querySelectorAll('[role="tab"]')]
      .find((tab) => tab.innerText.trim().startsWith('History'))
      ?.click(),
  );
  const row = () =>
    page.evaluate(() => {
      const found = [...document.querySelectorAll('.conversation-item')].find((item) =>
        item.innerText.includes('App sends QA'),
      );
      found?.click();
      return !!found;
    });
  await until('the chat', row);
  await until('its composer', () =>
    page.evaluate(() => !!document.querySelector('[aria-label="Message"]')),
  );
  const write = (message) =>
    page.evaluate((message) => {
      const box = document.querySelector('[aria-label="Message"]');
      const setter = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set;
      box.focus();
      setter.call(box, message);
      box.dispatchEvent(new Event('input', { bubbles: true }));
    }, message);
  const pressable = (name) =>
    page.evaluate((name) => {
      const found = [...document.querySelectorAll('button')].find(
        (button) => button.getAttribute('aria-label') === name,
      );
      return !!found && !found.disabled;
    }, name);
  await write(first);
  // Sent as the reader sends it, once the computer's Claude reads as ready.
  await until('the message ready to send', () => pressable('Send message')).catch(async (error) => {
    report.composer = await page.evaluate(() => document.querySelector('main')?.innerText);
    throw error;
  });
  await page.button('Send message');
  await until('the reply in the chat', () => saved()?.messages[1]?.status === 'running', 30_000);
  assert.equal(text(saved().messages[0]), first);
  log('the window asked, and the reply runs in the saved chat');

  // The next one waits behind it.
  await write(second);
  await page.evaluate(() =>
    document
      .querySelector('[aria-label="Message"]')
      .dispatchEvent(
        new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }),
      ),
  );
  const waiting = await until('the queued message, saved', () => saved()?.queue[0], 15_000);
  assert.equal(waiting.text, second);
  assert.equal(saved().messages[1].status, 'running', 'the first reply still runs');

  // The window holds no page from here on, so nothing in it sends the message.
  await page.cdp('Page.navigate', { url: 'about:blank' });
  page.close();
  page = undefined;
  const blank = Date.now();
  log('the window holds no page, with one message waiting');
  const ended = await until(
    'both replies, with no page',
    () => {
      const { messages = [], queue = [] } = saved() ?? {};
      assert(!messages.some((message) => message.status === 'error'), JSON.stringify(messages));
      if (messages.length > 2) report.sentWithoutPageMs ??= Date.now() - blank;
      const last = messages.at(-1);
      return messages.length === 4 && last.status !== 'running' && { messages, queue };
    },
    240_000,
  );
  report.endedWithoutPageMs = Date.now() - blank;
  assert.deepEqual(
    ended.messages.map((message) => `${message.role}: ${message.status}`),
    ['user: complete', 'assistant: complete', 'user: complete', 'assistant: complete'],
  );
  assert.match(text(ended.messages[1]), /Marimba/i);
  assert.equal(text(ended.messages[2]), second);
  assert.match(text(ended.messages[3]), /MARIMBA/);
  assert(typeof ended.messages[3].durationMs === 'number', 'how long it ran is saved');
  assert(ended.messages[3].usage, 'what it used is saved');
  assert.deepEqual(ended.queue, [], 'the message left the queue');
  report.answers = [text(ended.messages[1]), text(ended.messages[3])];
  log(`the app sent it with no page, answered "${report.answers[1]}"`);

  // The window again, which shows both replies as the app saved them.
  const empty = await until('the empty page', async () =>
    nativePage(await port(), 'about:blank').catch(() => undefined),
  );
  await empty.cdp('Page.navigate', { url: 'http://tauri.localhost/' });
  empty.close();
  page = await attach();
  await page.waitFor(() => !!window.__TAURI_INTERNALS__?.invoke);
  await until('the workspace once more', loaded);
  await until('the chat once more', row);
  await until('the replies in the window', () =>
    page.evaluate(() => document.querySelector('main')?.innerText.includes('MARIMBA')),
  );
  const shown = await page.evaluate(() => document.querySelector('main')?.innerText);
  assert(!/interrupted/i.test(shown), shown);
  assert.deepEqual(page.errors, []);
  report.passed = true;
  log('PASS');
} catch (error) {
  failure = error;
  report.saved = saved();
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
    resolve('artifacts', 'app-sends-native-result.json'),
    JSON.stringify({ ...report, failure: failure && String(failure) }, null, 2),
  );
  if (!process.env.APP_SENDS_QA_KEEP)
    await rm(root, { recursive: true, force: true }).catch(() => {});
}
if (failure) throw failure;
process.exit(0);
