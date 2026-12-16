// Opt-in check of Codex's Persistent mode in a real window with the installed Codex
// (docs/NATIVE-SESSIONS.md, docs/VERIFICATION.md): a reply tells the user something and rests, a
// message with a picture wakes it, and so does the answer to a question it left running, Stop ends
// it as it rests, and the next reply is an ordinary one.
// Run it with the executable of the isolated QA build of scripts/native-persistent-mode.tauri.json:
//   node scripts/persistent-mode-native-smoke.mjs <target>/debug/agent-studio.exe
// It uses the Codex login of CODEX_HOME, else of ~/.codex, whose account needs a model that offers
// the mode, and that account's capacity for a few short turns. Everything else is its own: a
// desktop that never shows (hidden-desktop.mjs), a home folder that holds the app's data, no Claude
// Code and no WSL distribution. The Codex thread it makes is deleted.
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { existsSync, readFileSync, readdirSync, realpathSync } from 'node:fs';
import { copyFile, mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises';
import { homedir, tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { createInterface } from 'node:readline';
import { hiddenDesktop } from './hidden-desktop.mjs';
import { nativePage } from './native-page.mjs';

const identifier = 'com.vinicius.agentstudio.persistent-mode-qa';
const output = resolve('artifacts/persistent-native');
const built = resolve(process.argv[2] ?? '');
assert(built.endsWith('.exe') && existsSync(built), 'Name the executable of the QA build.');
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
async function until(what, check, ms = 30000) {
  for (const deadline = Date.now() + ms; ; await sleep(250)) {
    const found = await check();
    if (found) return found;
    assert(Date.now() < deadline, `Timed out: ${what}`);
  }
}

const codexHome = process.env.CODEX_HOME || join(homedir(), '.codex');
const codex = realpathSync.native(
  execFileSync('where.exe', ['codex.exe'], { encoding: 'utf8' }).split(/\r?\n/)[0],
);
// The app keeps its data under the home folder, whose real path it checks as it starts.
const root = realpathSync.native(await mkdtemp(join(tmpdir(), 'studio-persistent-')));
const at = (...path) => join(root, ...path);
const data = at('home/AppData/Local', identifier);
for (const folder of ['app', 'home/Documents', 'home/AppData/Roaming', data])
  await mkdir(resolve(root, folder), { recursive: true });
await mkdir(output, { recursive: true });
// The CLIs stay as they are.
await writeFile(join(data, 'cli-updates.json'), '{"claude":false,"codex":false,"gemini":false}');
await copyFile(built, at('app/agent-studio.exe'));
// Windows looks beside the app first: a wsl.exe that knows no distribution.
await copyFile(process.execPath, at('app/wsl.exe'));

const system = process.env.SystemRoot;
const env = Object.fromEntries(
  Object.entries(process.env).filter(
    ([name]) => !/^(path$|wslenv$|claude|anthropic|codex|openai|agent_studio)/i.test(name),
  ),
);
Object.assign(env, {
  PATH: [
    // Hooks of the Codex profile can run Node.
    ...[dirname(codex), dirname(process.execPath)],
    join(system, 'System32'),
    system,
    join(system, 'System32/WindowsPowerShell/v1.0'),
  ].join(';'),
  CODEX_HOME: codexHome,
  HOME: at('home'),
  USERPROFILE: at('home'),
  LOCALAPPDATA: at('home/AppData/Local'),
  APPDATA: at('home/AppData/Roaming'),
  // Windows draws no GPU surface on a desktop that never shows.
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:
    '--remote-debugging-port=0 --disable-gpu --disable-features=CalculateNativeWinOcclusion',
});
/** Deletes a thread through the CLI's own app-server. */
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
const app = await desktop.start(at('app/agent-studio.exe'), root);
const checked = [];
let page, failure;
try {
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

  const picture = async (name) => {
    await sleep(800);
    const { data } = await page.cdp('Page.captureScreenshot', { format: 'png' });
    await writeFile(join(output, `${name}.png`), Buffer.from(data, 'base64'));
  };
  /** Waits for the window to show something, a model's answer included. */
  const shows = (what, fn, ...args) => until(what, () => page.evaluate(fn, ...args), 240000);
  const pick = (label, text) =>
    page.evaluate(
      async (label, text) => {
        const wait = () => new Promise((resolve) => setTimeout(resolve, 300));
        document.querySelector(`[role="combobox"][aria-label="${label}"]`).click();
        await wait();
        const options = [...document.querySelectorAll('[role="option"]')];
        const option = options.find((o) => o.textContent.includes(text));
        if (!option) throw new Error(`No ${label} option ${text}`);
        option.click();
        await wait();
      },
      label,
      text,
    );
  /** Chooses a level of the Reasoning slider by its name. */
  const reason = (name) =>
    page.evaluate(async (name) => {
      const wait = () => new Promise((resolve) => setTimeout(resolve, 300));
      const picker = document.querySelector('[role="combobox"][aria-label="Reasoning"]');
      picker.click();
      await wait();
      const names = [...document.querySelectorAll('.slider-names > span')];
      const slider = document.querySelector('.choice-slider input');
      slider.value = String(names.findIndex((n) => n.textContent.trim() === name));
      slider.dispatchEvent(new Event('input', { bubbles: true }));
      await wait();
      slider.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
      await wait();
      if (picker.innerText.trim() !== name) throw new Error(`Reasoning is ${picker.innerText}`);
    }, name);
  /** Writes a message and sends it with Enter, with a picture of a number when one is named. */
  async function send(text, number) {
    if (number)
      await page.evaluate(async (number) => {
        const canvas = new OffscreenCanvas(320, 180);
        const context = canvas.getContext('2d');
        context.fillStyle = '#f4f0e6';
        context.fillRect(0, 0, 320, 180);
        context.fillStyle = '#1b1b1f';
        context.font = 'bold 120px sans-serif';
        context.fillText(number, 60, 130);
        const transfer = new DataTransfer();
        const blob = await canvas.convertToBlob({ type: 'image/png' });
        transfer.items.add(new File([blob], 'number.png', { type: 'image/png' }));
        const event = { clipboardData: transfer, bubbles: true, cancelable: true };
        document
          .querySelector('[aria-label="Message"]')
          .dispatchEvent(new ClipboardEvent('paste', event));
        for (let tries = 0; !document.querySelector('.composer img'); tries++) {
          if (tries > 100) throw new Error('The picture never reached the composer.');
          await new Promise((resolve) => setTimeout(resolve, 100));
        }
      }, number);
    await page.evaluate(async (text) => {
      const input = document.querySelector('[aria-label="Message"]');
      input.value = text;
      input.dispatchEvent(new Event('input', { bubbles: true }));
      await new Promise((resolve) => setTimeout(resolve, 300));
      input.dispatchEvent(
        new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }),
      );
    }, text);
  }
  const replies = async () => {
    const { conversations } = await page.invoke('load_workspace');
    return conversations[0].messages.filter((m) => m.role === 'assistant');
  };
  const rests = (count) =>
    shows(
      `rest ${count}`,
      (count) =>
        document.querySelector('.live-label')?.innerText.trim() === 'Resting' &&
        document.querySelectorAll('[data-testid="sent-message"]').length >= count,
      count,
    );
  const told = () =>
    page.evaluate(() =>
      [...document.querySelectorAll('[data-testid="sent-message"]')].map((m) => m.innerText.trim()),
    );

  await until('Codex', async () => (await page.invoke('load_workspace'))?.fleet.connections.length);
  await page.waitFor(() => !document.body.innerText.includes('Checking this computer'));
  await shows('the models', () => {
    const model = document.querySelector('[role="combobox"][aria-label="Model"]');
    return model && !model.disabled;
  });
  await until(
    'a model that offers the mode',
    () =>
      pick('Model', 'Astra').then(
        () => true,
        () => {},
      ),
    60000,
  );
  await reason('Low');
  await reason('Persistent');

  const again =
    'Then call update_up_next with the status "I will look at it again." and sleep for 30 minutes with clock.sleep. Never end your turn.';
  await send(
    `This checks how you rest in Persistent mode; run no command and read no file. Send me exactly WATCHING with send_message_to_user_async. ${again} Whenever a message wakes you, do what it asks, then do the same again.`,
  );
  await rests(1);
  assert.deepEqual(await told(), ['WATCHING']);
  const row = await page.evaluate(() => document.querySelector('.live-row')?.innerText ?? '');
  assert.match(row, /Resting until /);
  assert.match(row, /I will look at it again\./);
  assert.equal(
    await page.evaluate(() => document.querySelectorAll('.conversation-resting').length),
    1,
  );
  checked.push('It tells, says what comes next and rests');
  await picture('1-resting');

  await send(
    'Which number does this picture show? Send me only its digits with send_message_to_user_async.',
    '47',
  );
  await rests(2);
  assert.deepEqual(await told(), ['WATCHING', '47']);
  assert.equal(
    await page.evaluate(() => document.querySelectorAll('.steer-message img').length),
    1,
  );
  checked.push('A message with a picture wakes it, and it reads the picture');
  await picture('2-woken');

  // Its code mode leaves the call running in a cell while the agent sleeps: nothing but Agent
  // Studio tells it that the answer came.
  await send(
    `Run studio_ask_user with one question, "Which word?", and the options "Red" and "Blue", in a cell that yields after one second, and leave that call running there without waiting for it. ${again} Once the answer is there, send me only the word it chose with send_message_to_user_async.`,
  );
  await shows(
    'a rest beside the question',
    () =>
      [...document.querySelectorAll('.live-row')].some((row) =>
        row.innerText.includes('Resting until'),
      ) &&
      [...document.querySelectorAll('button')].some((b) => b.innerText.trim() === 'Send answers'),
  );
  await picture('3-asked');
  await page.evaluate(() =>
    [...document.querySelectorAll('label')].find((l) => l.innerText.trim() === 'Blue').click(),
  );
  await sleep(300);
  await page.button('Send answers');
  await rests(3);
  assert.deepEqual(await told(), ['WATCHING', '47', 'Blue']);
  checked.push('The answer to a question it left running wakes it');

  await page.button('Stop response');
  await shows('the end', () => !!document.querySelector('[aria-label="Send message"]'));
  await until('the saved reply', async () => (await replies())[0]?.status !== 'running');
  const [persistent] = await replies();
  assert.equal(persistent.status, 'cancelled');
  assert.equal(persistent.settings.persistent, true);
  assert.deepEqual(
    persistent.interim.map(({ id }) =>
      persistent.blocks.find((block) => block.progress?.id === id).text.trim(),
    ),
    ['WATCHING', '47', 'Blue'],
  );
  assert.equal(persistent.images.length, 1);
  assert.deepEqual(persistent.steeringPlaces[0].images, [persistent.images[0].id]);
  assert.ok(!persistent.resting);
  checked.push('Stop ends it as it rests, and what it told stays');

  await reason('Low');
  await send('Reply with exactly DONE.');
  await shows('the next reply', () => {
    const last = [...document.querySelectorAll('[data-testid="message"]')].at(-1);
    return last?.dataset.status === 'complete' && last.innerText.includes('DONE');
  });
  await until('the saved reply', async () => (await replies())[1]?.status === 'complete');
  assert.equal((await replies())[1].settings.persistent, false);
  checked.push('The next reply, out of the mode, is an ordinary one');
  await picture('4-after');
  assert.equal(
    await page.evaluate(() => document.querySelector('.error-banner')?.innerText ?? null),
    null,
  );
  assert.deepEqual(page.errors, []);
} catch (error) {
  failure = error;
  const shot = await page?.cdp('Page.captureScreenshot', { format: 'png' }).catch(() => {});
  if (shot) await writeFile(join(output, 'failure.png'), Buffer.from(shot.data, 'base64'));
}

// Closing the window ends the app and the CLIs it keeps, and its desktop goes with it.
await page?.button('Close window').catch(() => {});
await until('the end of the app', async () => !(await desktop.windows(app)).length).catch(() => {
  failure ??= new Error('The app did not end when its window closed.');
  execFileSync(join(system, 'System32/taskkill.exe'), ['/PID', `${app}`, '/T', '/F']);
});
desktop.close();
const bindings = join(data, 'native-sessions');
const threads = (existsSync(bindings) ? readdirSync(bindings) : [])
  .filter((name) => name.endsWith('.json'))
  .map((name) => JSON.parse(readFileSync(join(bindings, name), 'utf8')).id)
  .filter(Boolean);
const deleted = [];
for (const thread of threads) deleted.push(await deleteThread(thread));
console.log(JSON.stringify({ checked, deleted, ...(failure ? { root } : {}) }, null, 2));
if (failure) throw failure;
await rm(root, { recursive: true, force: true, maxRetries: 20, retryDelay: 500 });
process.exit(0);
