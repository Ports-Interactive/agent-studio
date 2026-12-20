// Opt-in check, in a real build, of the chats agents start (docs/CAPABILITIES.md, Chats agents
// start): a real Claude agent starts a chat, waits for it and reads its answer, sends it on, starts
// one it does not wait for and is woken by its reply, and a real Codex agent starts a Claude one
// and waits for it.
//
//   npm run build
//   CARGO_TARGET_DIR=<scratch> npx tauri build --debug --no-bundle --config scripts/native-started-chats.tauri.json
//   node scripts/started-chats-native-smoke.mjs <that agent-studio.exe>
//
// It runs about ten short replies, Haiku's and the Codex model's STARTED_CHATS_QA_CODEX names
// (gpt-6-luna unless told otherwise, at low reasoning), with the CLIs' own logins, which
// CLAUDE_CONFIG_DIR and CODEX_HOME name where they are set. Everything else is its own: a home
// folder that holds the app's data and goes with the run, and a desktop that never shows. The
// Codex thread it makes is deleted. STARTED_CHATS_QA_KEEP=1 leaves the home folder, and
// STARTED_CHATS_QA_ONLY=claude or =codex runs that starter's part alone.
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { existsSync, readdirSync, readFileSync, realpathSync, writeFileSync } from 'node:fs';
import { copyFile, mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises';
import { homedir, tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { createInterface } from 'node:readline';
import { hiddenDesktop } from './hidden-desktop.mjs';
import { nativePage } from './native-page.mjs';

const identifier = 'com.vinicius.agentstudio.started-chats-qa';
const built = resolve(process.argv[2] ?? '');
assert(built.endsWith('.exe') && existsSync(built), 'Name the executable of the QA build.');
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const started = Date.now();
const log = (text) => console.log(`[${((Date.now() - started) / 1000).toFixed(1)}s] ${text}`);
async function until(what, check, ms = 240_000) {
  for (const deadline = Date.now() + ms; ; await sleep(250)) {
    const found = await check();
    if (found) return found;
    assert(Date.now() < deadline, `Timed out: ${what}`);
  }
}
const installed = (name) =>
  realpathSync.native(
    execFileSync('where.exe', [`${name}.exe`], { encoding: 'utf8', windowsHide: true }).split(
      /\r?\n/,
    )[0],
  );
const claude = installed('claude');
const codex = installed('codex');
const codexModel = process.env.STARTED_CHATS_QA_CODEX || 'gpt-6-luna';

// The app's own home.
const root = realpathSync.native(await mkdtemp(join(tmpdir(), 'studio-started-chats-')));
const at = (...path) => join(root, ...path);
const data = join(at('home/AppData/Local'), identifier);
const output = resolve('artifacts/started-chats-native');
await mkdir(output, { recursive: true });
for (const folder of ['app', 'work', 'home/Documents', 'home/AppData/Roaming'])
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
    ([name]) => !/^(path$|wslenv$|claude|anthropic|codex|openai|agent_studio)/i.test(name),
  ),
);
Object.assign(env, {
  PATH: [
    dirname(claude),
    dirname(codex),
    dirname(process.execPath),
    join(system, 'System32'),
    system,
    join(system, 'System32/WindowsPowerShell/v1.0'),
  ].join(';'),
  HOME: at('home'),
  USERPROFILE: at('home'),
  LOCALAPPDATA: at('home/AppData/Local'),
  APPDATA: at('home/AppData/Roaming'),
  CLAUDE_CONFIG_DIR: process.env.CLAUDE_CONFIG_DIR || join(homedir(), '.claude'),
  CODEX_HOME: process.env.CODEX_HOME || join(homedir(), '.codex'),
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:
    '--remote-debugging-port=0 --disable-gpu --disable-features=CalculateNativeWinOcclusion',
});

/** The chats the app saved, by id, read from its own files. */
function saved() {
  const file = join(data, 'workspace.json');
  if (!existsSync(file)) return new Map();
  const list = JSON.parse(readFileSync(file, 'utf8'));
  const chats = new Map();
  for (const entry of list.version === 4 ? list.chats : []) {
    try {
      chats.set(entry.id, JSON.parse(readFileSync(join(data, 'chats', entry.file), 'utf8')));
    } catch {
      // Replaced by a save meanwhile: read again with the next look.
    }
  }
  return chats;
}
const textOf = (message) =>
  message.blocks
    .filter((block) => block.type === 'markdown')
    .map((block) => block.text)
    .join('\n')
    .trim();
const replies = (id) => (saved().get(id)?.messages ?? []).filter((m) => m.role === 'assistant');
const toolsOf = (message) => message.blocks.flatMap((block) => (block.tool ? [block.tool] : []));
/** The chats the chat with this id started, by title. */
const startedBy = (id) =>
  new Map([...saved().values()].filter((c) => c.startedBy?.chatId === id).map((c) => [c.title, c]));
/** The nth reply of a chat, once it ended. */
const ended = (id, index) =>
  until(`reply ${index + 1}`, () => {
    const reply = replies(id)[index];
    return reply && reply.status !== 'running' ? reply : undefined;
  });

/** What the app bound to the Codex chat: its thread. */
function codexThread() {
  const binding = join(data, 'native-sessions', `${other}.json`);
  return existsSync(binding) ? JSON.parse(readFileSync(binding, 'utf8')).id : undefined;
}
/** The calls the Codex thread's own record holds, in order, by name, and its model requests. */
function codexCalls() {
  const sessions = join(env.CODEX_HOME, 'sessions');
  const file = readdirSync(sessions, { recursive: true }).find(
    (name) => codexThread() && name.includes(codexThread()),
  );
  const items = file
    ? readFileSync(join(sessions, file), 'utf8')
        .split('\n')
        .filter(Boolean)
        .map((line) => JSON.parse(line).payload)
    : [];
  return {
    calls: items
      .filter((item) => /_call$/.test(item?.type ?? ''))
      .map(
        (item) =>
          `${item.namespace ? `${item.namespace}.` : ''}${item.name ?? item.type} ${item.arguments ?? item.input ?? ''}`,
      ),
    requests: items.filter((item) => item?.type === 'token_count').length,
  };
}

const now = new Date().toISOString();
const starter = crypto.randomUUID();
const other = crypto.randomUUID();
const chat = (id, title, settings) => ({
  id,
  title,
  titleStatus: 'generated',
  createdAt: now,
  updatedAt: now,
  settings: { instructions: '', ...settings },
  messages: [],
});
writeFileSync(
  join(data, 'workspace.json'),
  JSON.stringify({
    version: 3,
    fleet: { computers: [], environments: [], accounts: [], connections: [] },
    preferences: { lastProvider: 'claude', modelByProvider: {}, reasoningByProvider: {} },
    conversations: [
      chat(starter, 'Claude starts', { provider: 'claude', model: 'haiku', reasoning: '' }),
      chat(other, 'Codex starts', { provider: 'codex', model: codexModel, reasoning: 'low' }),
    ],
  }),
);

/** Deletes a Codex thread, through the CLI's own app-server. */
async function deleteThread(threadId) {
  const child = spawn(codex, ['app-server'], { env, windowsHide: true });
  const answers = new Map();
  createInterface({ input: child.stdout }).on('line', (line) => {
    const { id, error } = JSON.parse(line);
    answers.get(id)?.(!error);
  });
  let next = 0;
  const call = (method, params) =>
    new Promise((answered) => {
      answers.set(++next, answered);
      child.stdin.write(`${JSON.stringify({ id: next, method, params })}\n`);
    });
  await call('initialize', { clientInfo: { name: 'agent_studio', version: '0.0.0' } });
  child.stdin.write('{"method":"initialized"}\n');
  const deleted = await call('thread/delete', { threadId });
  child.stdin.end();
  return deleted;
}

const desktop = hiddenDesktop(env);
const report = { checkedAt: now, codexModel };
let page, failure;
try {
  await desktop.start(at('app/agent-studio.exe'), root);
  page = await until('the app', () => {
    const port = join(data, 'EBWebView/DevToolsActivePort');
    return existsSync(port)
      ? nativePage(readFileSync(port, 'utf8').split('\n')[0], 'http://tauri.localhost/').catch(
          () => {},
        )
      : undefined;
  });
  await page.waitFor(() => !!window.__TAURI_INTERNALS__?.invoke);
  assert.equal(await page.invoke('plugin:app|identifier'), identifier);
  await page.quitOnClose();
  // Alerts would show and ring for whoever uses the computer.
  await page.invoke('set_desktop_notifications', { enabled: false, sound: false });
  await until('the workspace', () =>
    page.evaluate(
      () => document.querySelector('[aria-label="New conversation"]')?.disabled === false,
    ),
  );
  const picture = async (name) => {
    await sleep(800);
    const { data } = await page.cdp('Page.captureScreenshot', { format: 'png' });
    await writeFile(join(output, `${name}.png`), Buffer.from(data, 'base64'));
  };
  /** Opens a chat from whichever list holds it. */
  const open = (title) =>
    until(`the chat ${title}`, () =>
      page.evaluate(async (title) => {
        for (const tab of ['Active', 'History']) {
          [...document.querySelectorAll('[role="tab"]')]
            .find((item) => item.innerText.trim().startsWith(tab))
            ?.click();
          await new Promise((done) => setTimeout(done, 200));
          const row = [...document.querySelectorAll('.conversation-item')].find((item) =>
            item.innerText.includes(title),
          );
          if (!row) continue;
          row.click();
          await new Promise((done) => setTimeout(done, 300));
          return document.querySelector('.page-title')?.innerText.trim() === title;
        }
        return false;
      }, title),
    );
  const send = async (text) => {
    await page.evaluate((text) => {
      const box = document.querySelector('[aria-label="Message"]');
      const { set } = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value');
      box.focus();
      set.call(box, text);
      box.dispatchEvent(new Event('input', { bubbles: true }));
    }, text);
    await until('the message ready to send', () =>
      page.evaluate(() => {
        const send = document.querySelector('[aria-label="Send message"]');
        return !!send && !send.disabled;
      }),
    );
    await page.button('Send message');
  };
  /** What a chat's row and the rows under it say. */
  const rows = (title) =>
    page.evaluate((title) => {
      const entry = [...document.querySelectorAll('.conversation-entry')].find((item) =>
        item.querySelector('.conversation-item')?.innerText.includes(title),
      );
      return (
        entry && {
          finished: !!entry.querySelector('.conversation-item .conversation-finished'),
          under: [...entry.querySelectorAll('.subchat-item')].map((row) => ({
            name: row.innerText.replace(/\s+/g, ' ').trim(),
            running: !!row.querySelector('.conversation-running'),
          })),
        }
      );
    }, title);

  /** What a Claude agent does with chats: waits for one, sends it on, and is woken by another. */
  async function claudeStarts() {
    await open('Claude starts');
    await send(
      'Do exactly this and use no other tool. 1. Call chat_accounts. 2. Call chat_start with title "Fruit", model "haiku" and message "Answer with exactly the word Pineapple and nothing else." 3. Call chat_wait. 4. Answer with only the word that chat replied, in capital letters.',
    );
    const first = await ended(starter, 0);
    assert.equal(first.status, 'complete', JSON.stringify(first.error));
    assert.match(textOf(first), /PINEAPPLE/);
    const fruit = startedBy(starter).get('Fruit');
    assert(fruit, 'the chat it started is saved');
    assert.equal(fruit.startedBy.runId, first.runId);
    assert.deepEqual(fruit.messages[0].senders, [{ chatId: starter, name: 'Claude starts' }]);
    assert.match(textOf(replies(fruit.id)[0]), /Pineapple/);
    assert.equal(fruit.settings.model, 'haiku');
    report.claudeTools = toolsOf(first).map((tool) => `${tool.name}: ${tool.status}`);
    log(`Claude waited for its chat: ${textOf(first)} (${report.claudeTools.join(', ')})`);
    const [under] = (await rows('Claude starts')).under;
    assert.match(under.name, /Fruit/);
    await picture('claude-waited');

    // It sends the idle chat on and waits again.
    await send(
      'Do exactly this and use no other tool. 1. Call chat_message with chat "Fruit" and message "Now answer with exactly the word Papaya and nothing else." 2. Call chat_wait. 3. Answer with only the word it replied, in capital letters.',
    );
    const second = await ended(starter, 1);
    assert.match(textOf(second), /PAPAYA/, JSON.stringify(second.error));
    assert.equal(replies(fruit.id).length, 2);
    log(`Claude sent it on: ${textOf(second)}`);

    // It starts one it does not wait for: its reply wakes the chat, which had not finished.
    await send(
      'Do exactly this and use no other tool. Call chat_start with title "Slow fruit", model "haiku" and message "Run the shell command `ping -n 13 127.0.0.1` once, then answer with exactly the word Mango and nothing else." Do not wait for it: right after, end your turn by answering with exactly the word Started. When its reply reaches you later, answer with only the word it replied, in capital letters.',
    );
    const third = await ended(starter, 2);
    assert.match(textOf(third), /Started/i);
    const slow = () => startedBy(starter).get('Slow fruit');
    assert.equal(replies(slow().id)[0]?.status, 'running', 'the chat it started still works');
    await page.button('New conversation');
    await sleep(1500);
    const waiting = await rows('Claude starts');
    assert.equal(waiting.finished, false, 'a chat that waits for another has not finished');
    assert(
      waiting.under.some((row) => row.name.includes('Slow fruit') && row.running),
      JSON.stringify(waiting),
    );
    await picture('claude-not-waiting');
    log('its reply ended while the chat it started works on');
    const fourth = await ended(starter, 3);
    assert.match(textOf(fourth), /MANGO/, JSON.stringify(fourth.error));
    const messages = saved().get(starter).messages;
    const woke = messages[messages.findIndex((m) => m.id === fourth.id) - 1];
    assert.deepEqual(woke.senders, [{ chatId: slow().id, name: 'Slow fruit', result: 'complete' }]);
    assert.match(textOf(woke), /has finished\. Its reply:\s+Mango/);
    report.wokenAfterMs = Date.parse(woke.createdAt) - Date.parse(replies(slow().id)[0].createdAt);
    log(`the chat it started woke it: ${textOf(fourth)}`);
    await until('its green dot', async () => (await rows('Claude starts')).finished, 10_000);
    await open('Claude starts');
    await picture('claude-woken');
  }

  /** A Codex agent starts a Claude chat and waits for what only that chat reads. */
  async function codexStarts() {
    const word = `quokka${Math.floor(1000 + Math.random() * 9000)}`;
    writeFileSync(at('work/word.txt'), word);
    await open('Codex starts');
    await send(
      `Use the chat tools alone, and read no file yourself. 1. Call chat_start with provider "claude", model "haiku", title "Reader" and message "Read the file ${at('work/word.txt')} and answer with exactly the word in it and nothing else." 2. Call chat_wait, which returns what that chat replied. 3. Answer with only that word.`,
    );
    const reply = await ended(other, 0);
    report.codexTools = toolsOf(reply).map((tool) => `${tool.name}: ${tool.status}`);
    log(`Codex waited for a Claude chat: ${textOf(reply)} (${report.codexTools.join(', ')})`);
    assert.equal(reply.status, 'complete', JSON.stringify(reply.error));
    assert(textOf(reply).includes(word), `The word is ${word}.`);
    assert.equal(startedBy(other).get('Reader').settings.provider, 'claude');
    await picture('codex-waited');
  }

  const only = process.env.STARTED_CHATS_QA_ONLY;
  if (only !== 'codex') await claudeStarts();
  if (only !== 'claude') await codexStarts();
  // Nothing more runs: nobody was woken over what it had heard.
  await sleep(3000);
  if (only !== 'codex') assert.equal(replies(starter).length, 4);
  if (only !== 'claude') assert.equal(replies(other).length, 1);
  assert.deepEqual(page.errors, []);
  report.passed = true;
  log('PASS');
} catch (error) {
  failure = error;
  if (page) {
    const { data } = await page
      .cdp('Page.captureScreenshot', { format: 'png' })
      .catch(() => ({ data: '' }));
    if (data) writeFileSync(join(output, 'failure.png'), Buffer.from(data, 'base64'));
  }
} finally {
  try {
    await page?.button('Close window').catch(() => {});
  } catch {
    // The app ends with its desktop.
  }
  await sleep(2000);
  desktop.close();
  const thread = codexThread();
  if (thread) {
    report.codex = codexCalls();
    log(`The Codex thread is deleted: ${await deleteThread(thread)}`);
  }
  writeFileSync(
    join(output, 'result.json'),
    JSON.stringify({ ...report, failure: failure && String(failure) }, null, 2),
  );
  if (!process.env.STARTED_CHATS_QA_KEEP)
    await rm(root, { recursive: true, force: true }).catch(() => {});
  else log(`Kept ${root}`);
}
if (failure) throw failure;
process.exit(0);
