// Opt-in check, in a real window, that the desktop window still drives the app's core now that the
// core builds without Tauri (docs/RUST-MIGRATION.md, ticket 1): each command finds what it keeps in
// the core, what the core tells its interface reaches the page, a reply runs through it to its end,
// and closing the window releases the core's work and ends the app.
// Run it with the executable of the isolated QA build of scripts/native-core-split.tauri.json:
//   node scripts/core-split-native-smoke.mjs <target>/debug/agent-studio.exe
// Everything else is its own: a desktop that never shows (hidden-desktop.mjs), a home folder that
// holds the app's data, Claude Code and Codex played by artifact-opens-cli-fixture.mjs, and no WSL
// distribution. It reads no account or chat of the user's.
import assert from 'node:assert/strict';
import { existsSync, readFileSync, realpathSync } from 'node:fs';
import { copyFile, mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { execFileSync } from 'node:child_process';
import { hiddenDesktop } from './hidden-desktop.mjs';
import { nativePage } from './native-page.mjs';

const identifier = 'com.vinicius.agentstudio.core-split-qa';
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

// The app keeps its data under the home folder, whose real path it checks as it starts.
const root = realpathSync.native(await mkdtemp(join(tmpdir(), 'studio-core-split-')));
const at = (...path) => join(root, ...path);
const local = at('home/AppData/Local');
const data = join(local, identifier);
for (const folder of ['app', 'cli', 'steps', 'home/Documents', 'home/AppData/Roaming'])
  await mkdir(at(folder), { recursive: true });
await mkdir(data, { recursive: true });
// The app runs each CLI's own updater a minute after it starts: none of these.
await writeFile(join(data, 'cli-updates.json'), '{"claude":false,"codex":false,"gemini":false}');
await copyFile(built, at('app/agent-studio.exe'));
// Windows looks beside the app first: a wsl.exe that knows no distribution.
await copyFile(process.execPath, at('app/wsl.exe'));
const fixture = JSON.stringify(new URL('artifact-opens-cli-fixture.mjs', import.meta.url).href);
for (const [name, entry] of [
  ['claude', '@anthropic-ai/claude-code'],
  ['codex', '@openai/codex'],
]) {
  const folder = at('cli/node_modules', entry);
  await mkdir(folder, { recursive: true });
  await writeFile(at('cli', `${name}.cmd`), '');
  await writeFile(join(folder, 'package.json'), JSON.stringify({ bin: { [name]: 'cli.mjs' } }));
  await writeFile(join(folder, 'cli.mjs'), `import { ${name} } from ${fixture};\nawait ${name}();`);
}
const tools = resolve(execFileSync('git', ['--exec-path'], { encoding: 'utf8' }).trim(), '../..');
const system = process.env.SystemRoot;
const env = Object.fromEntries(
  Object.entries(process.env).filter(
    ([name]) => !/^(path$|claude|anthropic|codex|openai|agent_studio)/i.test(name),
  ),
);
Object.assign(env, {
  PATH: [
    ...[at('cli'), dirname(process.execPath), resolve(tools, '../cmd')],
    ...[join(system, 'System32'), system],
  ].join(';'),
  HOME: at('home'),
  USERPROFILE: at('home'),
  LOCALAPPDATA: local,
  APPDATA: at('home/AppData/Roaming'),
  STUDIO_FIXTURE: at('steps'),
  // A debugging port of its own for the app's WebView2. Windows draws no GPU surface on a desktop
  // that never shows.
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:
    '--remote-debugging-port=0 --disable-gpu --disable-features=CalculateNativeWinOcclusion',
});
const desktop = hiddenDesktop(env);
const app = await desktop.start(at('app/agent-studio.exe'), root);
const running = () => {
  try {
    const listed = execFileSync('tasklist', ['/FI', `PID eq ${app}`, '/NH'], { encoding: 'utf8' });
    return listed.includes(String(app));
  } catch {
    return false;
  }
};

const checked = [];
let page, failure;
try {
  page = await until('the page', async () => {
    const port = join(data, 'EBWebView/DevToolsActivePort');
    if (existsSync(port))
      return nativePage(readFileSync(port, 'utf8').split('\n')[0], 'http://tauri.localhost/').catch(
        () => {},
      );
  });
  await page.waitFor(() => !!window.__TAURI_INTERNALS__?.invoke);
  assert.equal(await page.invoke('plugin:app|identifier'), identifier);
  await page.quitOnClose();
  // Alerts would show and ring for whoever uses the computer.
  await page.invoke('set_desktop_notifications', { enabled: false, sound: false });
  checked.push('The window starts on the core, and Tauri answers its own plugins');

  // Commands that read what the core keeps, each its own state: one the core lacked, or one the
  // window looked for in Tauri's states, would panic and answer with that.
  const commands = [
    ['get_installation'],
    ['app_session'],
    ['load_workspace'],
    ['unsynced_chats'],
    ['load_drafts'],
    ['live_runs'],
    ['live_account_updates'],
    ['background_work'],
    ['pc_state'],
    ['pc_settings'],
    ['pc_history'],
    ['resource_usage', { history: false, details: false }],
    ['sign_ins'],
    ['pending_workflow_calls'],
    ['cli_update_status'],
    ['workflow_file_names'],
    ['shutdown_watch'],
    ['worktree_folder'],
    ['desktop_notification_settings'],
    ['list_import_sources'],
    ['window_behavior'],
    ['app_update_status'],
  ];
  for (const [command, args] of commands) {
    const answer = await page.evaluate(
      (command, args) =>
        window.__TAURI_INTERNALS__.invoke(command, args).then(
          () => 'ok',
          (error) => `failed: ${error}`,
        ),
      command,
      args ?? {},
    );
    // Refusals of their own, such as importing before Connections are saved, are answers too.
    assert.doesNotMatch(answer, /internal error|state/i, `${command}: ${answer}`);
  }
  assert.deepEqual(
    await page.invoke('desktop_notification_settings').then(({ enabled, sound }) => [
      enabled,
      sound,
    ]),
    [false, false],
  );
  checked.push(`${commands.length} commands answer from the core's states`);

  // What the core tells its interface reaches the page as Tauri's events.
  await page.evaluate(() => {
    window.__coreSplitEvents = [];
    const internals = window.__TAURI_INTERNALS__;
    const handler = internals.transformCallback((event) =>
      window.__coreSplitEvents.push(event.event),
    );
    return internals.invoke('plugin:event|listen', {
      event: 'studio-cli-update',
      target: { kind: 'Any' },
      handler,
    });
  });
  await page.invoke('set_cli_auto_update', { provider: 'codex', automatic: false });
  await page.waitFor(() => window.__coreSplitEvents.includes('studio-cli-update'));
  checked.push('An event the core emits reaches the page');

  // A reply, through the core's runner, pool and reply feed, to its end in the chat.
  const workspace = () => page.invoke('load_workspace');
  await until('the CLIs', async () => (await workspace())?.fleet.connections.length, 60000);
  await page.waitFor(() => !document.body.innerText.includes('Checking this computer'));
  const enabled = (label) =>
    page.waitFor((label) => {
      const named = (b) => (b.getAttribute('aria-label') ?? b.innerText).trim() === label;
      return [...document.querySelectorAll('button')].find(named)?.disabled === false;
    }, label);
  await page.evaluate(() => {
    const input = document.querySelector('[aria-label="Message"]');
    input.value = 'Say hello';
    input.dispatchEvent(new Event('input', { bubbles: true }));
  });
  await enabled('Send message');
  await page.button('Send message');
  await until('the reply', async () => {
    const [chat] = (await workspace())?.conversations ?? [];
    const reply = chat?.messages?.at(-1);
    return reply?.role === 'assistant' && reply.status === 'complete';
  });
  await page.waitFor(() => document.body.innerText.includes('Nothing to do.'));
  checked.push('A reply runs through the core and its end shows in the chat');
  // The core keeps the chat in the folder Tauri gave the window's WebView2.
  assert(existsSync(join(data, 'workspace.json')), 'The workspace is not in the app data folder');
  assert(existsSync(join(data, 'EBWebView')));
  checked.push('The core keeps its data in the folder Tauri locates for the app');
  assert.deepEqual(
    await page.evaluate(() =>
      [...document.querySelectorAll('.error-banner')].map((banner) => banner.innerText),
    ),
    [],
  );

  // Closing the window releases what the core runs, the chat's parked CLI included, and ends the
  // app.
  await page.button('Close window');
  await until('the app to end', () => !running(), 60000);
  checked.push('Closing the window releases the core\u2019s work and ends the app');
} catch (error) {
  failure = error;
} finally {
  page?.close();
  if (running()) execFileSync('taskkill', ['/PID', String(app), '/T', '/F'], { stdio: 'ignore' });
  desktop.close();
  await sleep(1000);
  await rm(root, { recursive: true, force: true }).catch(() => {});
}
for (const line of checked) console.log(`ok - ${line}`);
if (failure) {
  console.error(failure);
  process.exit(1);
}
process.exit(0);
