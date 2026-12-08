// Opt-in check, in a real window, of chats a Claude Monitor keeps at work (docs/NOTIFICATIONS.md,
// docs/VERIFICATION.md, 2026-12-08): a chat finishes, with its alert, dot and place in the badge,
// once its Monitor's work is over, the turns the CLI begins by itself included, and quitting the
// app finishes none.
// Run it with the executable of the isolated QA build of scripts/native-monitored-chats.tauri.json:
//   node scripts/monitored-chats-native-smoke.mjs <target>/debug/agent-studio.exe
// Everything else is its own, as in artifact-opens-native-smoke.mjs: a desktop that never shows, a
// home folder that holds the app's data, no WSL distribution, and Claude Code played by
// artifact-opens-cli-fixture.mjs, whose lines here are those Claude Code 2.1.339 wrote that day.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, realpathSync } from 'node:fs';
import { copyFile, mkdir, mkdtemp, rename, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { hiddenDesktop } from './hidden-desktop.mjs';
import { nativePage } from './native-page.mjs';

const identifier = 'com.vinicius.agentstudio.monitored-chats-qa';
const output = resolve('artifacts/monitored-chats');
const built = resolve(process.argv[2] ?? '');
assert(built.endsWith('.exe') && existsSync(built), 'Name the executable of the QA build.');
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
async function until(what, check, ms = 30000) {
  for (const deadline = Date.now() + ms; ; await sleep(50)) {
    const found = await check();
    if (found) return found;
    assert(Date.now() < deadline, `Timed out: ${what}`);
  }
}

const root = realpathSync.native(await mkdtemp(join(tmpdir(), 'studio-monitored-chats-')));
const at = (...path) => join(root, ...path);
const local = at('home/AppData/Local');
for (const folder of ['app', 'cli', 'steps', 'home/Documents', 'home/AppData/Roaming'])
  await mkdir(at(folder), { recursive: true });
await mkdir(local);
await mkdir(output, { recursive: true });
await copyFile(built, at('app/agent-studio.exe'));
// Windows looks beside the app first: a wsl.exe that knows no distribution.
await copyFile(process.execPath, at('app/wsl.exe'));
const fixture = JSON.stringify(new URL('artifact-opens-cli-fixture.mjs', import.meta.url).href);
const folder = at('cli/node_modules/@anthropic-ai/claude-code');
await mkdir(folder, { recursive: true });
await writeFile(at('cli/claude.cmd'), '');
await writeFile(join(folder, 'package.json'), JSON.stringify({ bin: { claude: 'cli.mjs' } }));
await writeFile(join(folder, 'cli.mjs'), `import { claude } from ${fixture};\nawait claude();`);

const system = process.env.SystemRoot;
const env = Object.fromEntries(
  Object.entries(process.env).filter(
    ([name]) => !/^(path$|claude|anthropic|codex|openai|agent_studio)/i.test(name),
  ),
);
Object.assign(env, {
  PATH: [at('cli'), dirname(process.execPath), join(system, 'System32'), system].join(';'),
  HOME: at('home'),
  USERPROFILE: at('home'),
  LOCALAPPDATA: local,
  APPDATA: at('home/AppData/Roaming'),
  STUDIO_FIXTURE: at('steps'),
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:
    '--remote-debugging-port=0 --disable-gpu --disable-features=CalculateNativeWinOcclusion',
});
const desktop = hiddenDesktop(env);
const app = await desktop.start(at('app/agent-studio.exe'), root);

const taken = {};
/** Has the CLI of the chat whose message holds [steps:name] do something. */
async function step(name, what) {
  taken[name] = (taken[name] ?? 0) + 1;
  await mkdir(at('steps', name), { recursive: true });
  const file = at('steps', name, `${taken[name]}.json`);
  await writeFile(`${file}.part`, JSON.stringify(what));
  await rename(`${file}.part`, file);
}
// What Claude Code writes as a Monitor starts and ends, and around a turn it begins by itself.
const changed = (...tasks) => ({
  type: 'system',
  subtype: 'background_tasks_changed',
  tasks: tasks.map((task_id) => ({ task_id, task_type: 'local_bash' })),
});
const armed = (call, task, description) => [
  {
    type: 'assistant',
    message: {
      role: 'assistant',
      content: [
        { type: 'tool_use', id: call, name: 'Monitor', input: { description, command: './ci.sh' } },
      ],
    },
  },
  changed(task),
  {
    type: 'system',
    subtype: 'task_started',
    task_id: task,
    tool_use_id: call,
    description,
    is_backgrounded: true,
    task_type: 'local_bash',
  },
  {
    type: 'user',
    message: {
      role: 'user',
      content: [{ type: 'tool_result', tool_use_id: call, content: `Monitor started (${task})` }],
    },
    tool_use_result: { taskId: task, timeoutMs: 1800000, persistent: false },
  },
];
const over = (call, task, status) => [
  { type: 'system', subtype: 'task_updated', task_id: task, patch: { status } },
  { type: 'system', subtype: 'task_notification', task_id: task, tool_use_id: call, status },
  changed(),
];
const began = { type: 'system', subtype: 'init', model: 'claude-opus-5-5' };
const turnEnd = (text) => [
  { type: 'assistant', message: { role: 'assistant', content: [{ type: 'text', text }] } },
  {
    type: 'result',
    subtype: 'success',
    num_turns: 1,
    result: text,
    origin: { kind: 'task-notification', producer: 'session-task' },
  },
];

const checked = [];
let page, main, failure;
try {
  const port = join(local, identifier, 'EBWebView/DevToolsActivePort');
  page = await until('the page', async () => {
    if (existsSync(port))
      return nativePage(readFileSync(port, 'utf8').split('\n')[0], 'http://tauri.localhost/').catch(
        () => {},
      );
  });
  await page.waitFor(() => !!window.__TAURI_INTERNALS__?.invoke);
  assert.equal(await page.invoke('plugin:app|identifier'), identifier);
  await page.quitOnClose();
  // Alerts would show and ring for whoever uses the computer: the app is asked for each, and
  // shows none.
  await page.invoke('set_desktop_notifications', { enabled: false, sound: false });
  await page.evaluate(() => performance.setResourceTimingBufferSize(1_000_000));
  const asked = (command) =>
    page.evaluate(
      (command) =>
        performance.getEntriesByType('resource').filter((e) => e.name.endsWith(`/${command}`))
          .length,
      command,
    );
  await until(
    'the CLI',
    async () => (await page.invoke('load_workspace'))?.fleet.connections.length,
  );
  await page.waitFor(() => !document.body.innerText.includes('Checking this computer'));
  main = (await desktop.windows(app)).find((w) => w.class === 'Tauri Window').window;

  const enabled = (label) =>
    page.waitFor((label) => {
      const named = (b) => (b.getAttribute('aria-label') ?? b.innerText).trim() === label;
      return [...document.querySelectorAll('button')].find(named)?.disabled === false;
    }, label);
  async function send(text) {
    await page.evaluate((text) => {
      const input = document.querySelector('[aria-label="Message"]');
      input.value = text;
      input.dispatchEvent(new Event('input', { bubbles: true }));
    }, text);
    await enabled('Send message');
    await page.button('Send message');
    await enabled('Stop response');
  }
  // The CLI played here names every chat alike, so each is found by its message.
  const ids = {};
  const chat = async (name) =>
    (ids[name] ??= (await page.invoke('load_workspace')).conversations.find((c) =>
      JSON.stringify(c.messages[0]).includes(`[steps:${name}]`),
    )?.id);
  /** What the sidebar says of the chat, and how many it says are pending. */
  const shown = async (name) =>
    page.evaluate(
      (id) => {
        const row = document.querySelector(`.conversation-item[data-conversation="${id}"]`);
        return {
          says: row?.title.split(' · ').slice(1).join(' · '),
          pulse: !!row?.querySelector('.conversation-monitoring'),
          dot: !!row?.querySelector('.conversation-finished'),
          pending: Number(document.querySelector('.pending-chat-count')?.textContent ?? 0),
        };
      },
      await chat(name),
    );
  const shows = (name, expected) =>
    until(`${name}: ${JSON.stringify(expected)}`, async () => {
      const now = await shown(name);
      return Object.entries(expected).every(([key, value]) => now[key] === value);
    });
  const working = (says) => ({ says, pulse: true, dot: false, pending: 0 });

  // Chosen once, it is every new chat's agent.
  await page.click('[role="combobox"][aria-label="Agent"]');
  await page.waitFor(() => document.querySelector('[role="option"]'));
  await page.evaluate(() =>
    [...document.querySelectorAll('[role="option"]')]
      .find((option) => option.textContent.includes('Claude'))
      .click(),
  );

  // A reply arms a Monitor and completes while the reader is in another chat.
  await send('Watch the checks [steps:watch]');
  await page.button('New conversation');
  await step('watch', { lines: armed('toolu_one', 'b1', 'CI checks') });
  await step('watch', { end: 'The PR is up. I watch its checks.', parked: true });
  await shows('watch', working('Monitor still running'));
  await sleep(5000);
  assert.deepEqual(await shown('watch'), working('Monitor still running'));
  assert.equal(await asked('desktop_notification'), 0);
  await desktop.picture(main, join(output, '1-watching.png'));
  checked.push('A completed reply whose Monitor runs raises no alert, dot or count');

  // It expires: the turn the CLI begins for that takes longer than any wait for one to begin.
  await step('watch', { lines: [...over('toolu_one', 'b1', 'stopped'), began] });
  await shows('watch', working('Acting on its monitor'));
  await sleep(17000);
  assert.deepEqual(await shown('watch'), working('Acting on its monitor'));
  await step('watch', {
    lines: [...armed('toolu_two', 'b2', 'CI checks'), ...turnEnd('I watch on.')],
  });
  await shows('watch', working('Monitor still running'));
  await sleep(5000);
  assert.deepEqual(await shown('watch'), working('Monitor still running'));
  assert.equal(await asked('desktop_notification'), 0);
  checked.push('Nor does the Monitor’s expiry, the turn about it, or the next Monitor');

  // The second one ends by itself, and the agent has its last word.
  await step('watch', { lines: [...over('toolu_two', 'b2', 'completed'), began] });
  await shows('watch', working('Acting on its monitor'));
  await step('watch', { lines: turnEnd('The checks passed.') });
  const ended = Date.now();
  await shows('watch', { says: 'New reply', pulse: false, dot: true, pending: 1 });
  const waited = Date.now() - ended;
  assert(waited > 2500 && waited < 8000, `It finished ${waited} ms after its last turn`);
  await until('its alert', async () => (await asked('desktop_notification')) === 1);
  await desktop.picture(main, join(output, '2-finished.png'));
  checked.push(`The chat finishes ${waited} ms after the last turn, told once`);

  // Quitting ends the next one's CLI, and with it the Monitor, which finishes nothing.
  await send('Watch the deploy [steps:deploy]');
  await page.button('New conversation');
  await step('deploy', { lines: armed('toolu_three', 'b3', 'Deploy') });
  await step('deploy', { end: 'I watch the deploy.', parked: true });
  await shows('deploy', { says: 'Monitor still running', pulse: true, dot: false });
  await sleep(1500);
  assert.equal(await asked('desktop_notification'), 1);
  await page.button('Close window');
  const last = { looks: 0 };
  try {
    for (;;) {
      last.alerts = await asked('desktop_notification');
      last.row = await shown('deploy');
      last.looks++;
      await sleep(20);
    }
  } catch {
    // The window went.
  }
  assert(last.looks > 10, `The window went after ${last.looks} looks`);
  assert.equal(last.alerts, 1);
  assert.equal(last.row.dot, false);
  // The app had ended the CLI by then: its Monitor is off the list.
  assert.equal(last.row.says, 'Acting on its monitor');
  checked.push(`Quitting finished nothing in ${last.looks} looks until the window went`);
} catch (error) {
  failure = error;
  if (main) await desktop.picture(main, join(output, 'failure.png')).catch(() => {});
  await page?.button('Close window').catch(() => {});
}
await until('the end of the app', async () => !(await desktop.windows(app)).length).catch(() => {
  failure ??= new Error('The app did not end when its window closed.');
  execFileSync(join(system, 'System32/taskkill.exe'), ['/PID', `${app}`, '/T', '/F']);
});
desktop.close();
console.log(JSON.stringify({ checked, ...(failure ? { root } : {}) }, null, 2));
if (failure) throw failure;
await rm(root, { recursive: true, force: true, maxRetries: 20, retryDelay: 500 });
process.exit(0);
