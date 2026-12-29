// Opt-in check, in a real window, of what the window tells the app about itself and what the app
// does with it (src-tauri/src/window_health.rs, docs/standards/diagnostics.md, 2026-12-09). First
// on a desktop of its own, which never shows: the page reports the frames it draws, and none while
// its WebView2's GPU process is held still, which leaves the page running, as the picture froze
// that evening; Ctrl+R stays every other app's, since the window is in front of nobody there; a
// window whose WebView2 browser process ends comes back with its chat open; and quitting writes the
// record of the window's last minutes. With --on-screen the same app then starts on the user's
// own desktop and, once nobody has used the keyboard or pointer for a while, comes to the front
// for some seconds: Ctrl+R and Reload window in its tray menu build the window again with its
// chat open and each leaves its record, Ctrl+R is the app's only while its window is in front,
// and Quit in the tray menu ends it.
//   npm run build
//   npx tauri build --debug --no-bundle --config scripts/native-window-health.tauri.json
//   node scripts/window-health-native-smoke.mjs <target>/debug/agent-studio.exe [--on-screen]
// Everything else is its own: a home folder that holds the app's data, Claude Code and Codex
// played by artifact-opens-cli-fixture.mjs, and no WSL distribution. It reads no account or chat.
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { existsSync, readFileSync, realpathSync } from 'node:fs';
import { copyFile, mkdir, mkdtemp, readdir, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { hiddenDesktop } from './hidden-desktop.mjs';
import { nativePage } from './native-page.mjs';

const identifier = 'com.vinicius.agentstudio.window-health-qa';
const built = resolve(process.argv[2] ?? '');
const onScreen = process.argv.includes('--on-screen');
assert(built.endsWith('.exe') && existsSync(built), 'Name the executable of the QA build.');
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
async function until(what, check, ms = 30000) {
  for (const deadline = Date.now() + ms; ; await sleep(100)) {
    const found = await check();
    if (found) return found;
    assert(Date.now() < deadline, `Timed out: ${what}`);
  }
}

const root = realpathSync.native(await mkdtemp(join(tmpdir(), 'studio-window-health-')));
const at = (...path) => join(root, ...path);
const local = at('home/AppData/Local');
for (const folder of ['app', 'cli', 'steps', 'home/Documents', 'home/AppData/Roaming'])
  await mkdir(at(folder), { recursive: true });
await mkdir(local);
const exe = at('app/agent-studio.exe');
await copyFile(built, exe);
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
const data = join(local, identifier);
const diagnostics = join(data, 'diagnostics');
const system = process.env.SystemRoot;
const tools = resolve(execFileSync('git', ['--exec-path'], { encoding: 'utf8' }).trim(), '../..');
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
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:
    '--remote-debugging-port=0 --disable-gpu --disable-features=CalculateNativeWinOcclusion',
});
// The app checks its CLIs for updates a minute after it starts.
await mkdir(data, { recursive: true });
await writeFile(join(data, 'cli-updates.json'), '{"claude":false,"codex":false,"gemini":false}');

const helper = (action, options = {}) =>
  execFileSync(
    join(system, 'System32/WindowsPowerShell/v1.0/powershell.exe'),
    [
      ...['-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass'],
      ...['-File', fileURLToPath(new URL('window-health-native-helper.ps1', import.meta.url))],
      ...['-Action', action],
      ...Object.entries(options).flatMap(([name, value]) =>
        // A switch is named alone, or left out.
        typeof value === 'boolean' ? (value ? [`-${name}`] : []) : [`-${name}`, String(value)],
      ),
    ],
    { encoding: 'utf8', windowsHide: true },
  ).trim();
/** Whether another app could take Ctrl+R now. */
const keyFree = () => JSON.parse(helper('KeyFree'));

/** The app and its WebView2 processes, from Windows' own list. */
function processes() {
  const listed = execFileSync(
    'powershell.exe',
    [
      '-NoProfile',
      '-NonInteractive',
      '-Command',
      "Get-CimInstance Win32_Process -Filter \"Name='agent-studio.exe' or Name='msedgewebview2.exe'\" | Select-Object ProcessId, ParentProcessId, ExecutablePath, CommandLine | ConvertTo-Json -Compress",
    ],
    { encoding: 'utf8', windowsHide: true },
  ).trim();
  return [listed ? JSON.parse(listed) : []].flat();
}
/** The QA app's WebView2 browser process for the app's own page, and its GPU process. */
function webview(app) {
  const all = processes();
  const browser = all.find(
    (p) =>
      p.ParentProcessId === app &&
      /msedgewebview2\.exe$/i.test(p.ExecutablePath ?? '') &&
      !/--type=/.test(p.CommandLine ?? '') &&
      (p.CommandLine ?? '').includes(identifier),
  );
  const gpu =
    browser &&
    all.find(
      (p) =>
        p.ParentProcessId === browser.ProcessId && /--type=gpu-process/.test(p.CommandLine ?? ''),
    );
  return { browser, gpu };
}
/** Holds every thread of a process where it is, or lets them go on. */
function hold(pid, still) {
  const call = still ? 'NtSuspendProcess' : 'NtResumeProcess';
  const script = `Add-Type -Namespace Qa -Name Nt -MemberDefinition '[DllImport("ntdll.dll")] public static extern int ${call}(IntPtr process); [DllImport("kernel32.dll")] public static extern IntPtr OpenProcess(int access, bool inherit, int id); [DllImport("kernel32.dll")] public static extern bool CloseHandle(IntPtr handle);'
$process = [Qa.Nt]::OpenProcess(0x0800, $false, ${Number(pid)})
if ($process -eq [IntPtr]::Zero) { throw 'Cannot open the process' }
$status = [Qa.Nt]::${call}($process)
[void][Qa.Nt]::CloseHandle($process)
if ($status -ne 0) { throw "${call} failed: $status" }`;
  execFileSync(
    'powershell.exe',
    [
      '-NoProfile',
      '-NonInteractive',
      '-EncodedCommand',
      Buffer.from(script, 'utf16le').toString('base64'),
    ],
    { windowsHide: true },
  );
}
const end = (pid) =>
  execFileSync(join(system, 'System32/taskkill.exe'), ['/F', '/PID', String(pid)], {
    windowsHide: true,
  });

/** The app's page, once its WebView2 writes the port it listens on. */
const attach = () =>
  until(
    'the page',
    async () => {
      const port = join(data, 'EBWebView/DevToolsActivePort');
      if (!existsSync(port)) return;
      const page = await nativePage(
        readFileSync(port, 'utf8').split('\n')[0],
        'http://tauri.localhost/',
      ).catch(() => {});
      if (!page) return;
      const ready = await page
        .evaluate(
          () =>
            !!window.__TAURI_INTERNALS__?.invoke &&
            !!document.querySelector('[aria-label="Message"]'),
        )
        .catch(() => false);
      if (ready) return page;
      page.close();
    },
    120_000,
  );
/** The chat open in the window; what the window shows instead, should it not be. */
const showsChat = (page) =>
  page
    .waitFor(() =>
      [...document.querySelectorAll('.message.user')].some((m) =>
        m.innerText.includes('Plan the week'),
      ),
    )
    .catch(async (error) => {
      const shown = await page
        .evaluate(() => ({
          messages: [...document.querySelectorAll('.message')].map((m) => m.className),
          rows: [...document.querySelectorAll('.conversation-item')].map((r) => r.innerText),
          text: document.body.innerText.slice(0, 500),
        }))
        .catch(String);
      throw new Error(`${error.message}\n${JSON.stringify(shown, null, 2)}`);
    });
async function records() {
  const found = [];
  for (const name of await readdir(diagnostics).catch(() => []))
    if (name.endsWith('-windowMinutes.json'))
      found.push({ name, ...JSON.parse(await readFile(join(diagnostics, name), 'utf8')) });
  return found.sort((one, other) => one.name.localeCompare(other.name));
}
async function reports(kind) {
  const found = [];
  for (const name of await readdir(diagnostics).catch(() => []))
    if (name.endsWith(`-${kind}.json`))
      found.push(JSON.parse(await readFile(join(diagnostics, name), 'utf8')));
  return found;
}

const checked = [];
let page, app, failure;
const desktop = hiddenDesktop(env);
try {
  app = await desktop.start(exe, root);
  page = await attach();
  assert.equal(await page.invoke('plugin:app|identifier'), identifier);
  await page.quitOnClose();
  // Alerts would show and ring for whoever uses the computer.
  await page.invoke('set_desktop_notifications', { enabled: false, sound: false });
  await until(
    'the CLIs',
    async () => (await page.invoke('load_workspace'))?.fleet.connections.length,
  );
  await page.waitFor(() => !document.body.innerText.includes('Checking this computer'));
  const main = (await desktop.windows(app)).find((w) => w.class === 'Tauri Window').window;

  // A chat, which the stand-in Claude answers at once.
  await page.evaluate(async () => {
    const wait = () => new Promise((done) => setTimeout(done, 300));
    document.querySelector('[role="combobox"][aria-label="Agent"]').click();
    await wait();
    const option = [...document.querySelectorAll('[role="option"]')].find((o) =>
      o.textContent.includes('Claude'),
    );
    if (!option) throw new Error('No Claude to choose');
    option.click();
    await wait();
    const input = document.querySelector('[aria-label="Message"]');
    input.value = 'Plan the week';
    input.dispatchEvent(new Event('input', { bubbles: true }));
  });
  await page.waitFor(
    () => document.querySelector('button[aria-label="Send message"]')?.disabled === false,
  );
  await page.button('Send message');
  await showsChat(page);
  await page.waitFor(
    () =>
      !!document.querySelector('button[aria-label="Send message"]') &&
      !!document.querySelector('.message:not(.user)'),
  );
  checked.push('A chat, answered by the stand-in Claude');

  // Input reaches the page, from the desktop that never shows: a click on the message field, as
  // the mouse sends it, and typing.
  await desktop.activate(main);
  const own = (await desktop.children(main))
    .filter((w) => w.class === 'WRY_WEBVIEW')
    .sort((one, other) => other.width - one.width)[0];
  const [x, y] = await page.evaluate(() => {
    const box = document.querySelector('[aria-label="Message"]').getBoundingClientRect();
    return [box.x + box.width / 2, box.y + box.height / 2].map((at) => at * devicePixelRatio);
  });
  await desktop.click(Math.round(own.x + x), Math.round(own.y + y));
  await desktop.type(main, 'A draft', 40);
  // The window is active where nobody types: Ctrl+R stays the other apps'.
  assert.equal(keyFree().free, true);
  checked.push('Ctrl+R stays free for other apps while the window is in front of nobody');

  // Frames drawn, then none while the GPU process is held still and the page runs on.
  await sleep(12_000);
  const { browser, gpu } = webview(app);
  assert(gpu, 'The page has no GPU process to hold still');
  hold(gpu.ProcessId, true);
  const heldAt = Date.now();
  await sleep(22_000);
  assert.equal(await page.evaluate(() => 1 + 1), 2, 'The page stopped running too');
  hold(gpu.ProcessId, false);
  const resumedAt = Date.now();
  await sleep(12_000);

  // Its browser process ends: the window comes back, with the chat open.
  page.close();
  end(browser.ProcessId);
  page = await until(
    'a new browser process',
    async () => webview(app).browser?.ProcessId !== browser.ProcessId && (await attach()),
    120_000,
  );
  await showsChat(page);
  checked.push('A window whose browser process ended comes back with its chat open');
  const repaired = await until('its report', async () =>
    (await reports('webviewProcess')).find(
      (r) => r.process?.kind === 'browserProcessExited' && r.recoveredAfterMs != null,
    ),
  );
  assert.equal(repaired.repair, 'window');

  // Quitting writes the record of the last minutes.
  await page.button('Close window');
  await until('the end of the app', async () => !(await desktop.windows(app)).length, 60_000);
  const [quit] = await until('the record', async () =>
    (await records()).filter((r) => r.reason === 'quit'),
  );
  const said = quit.samples.filter((s) => s.page);
  const time = (s) => Date.parse(s.at);
  assert(
    said.some((s) => time(s) < heldAt && s.page.painted === true),
    'No frame before the hold',
  );
  const held = said.filter((s) => time(s) > heldAt + 6_000 && time(s) < resumedAt);
  assert(held.length >= 2, 'The page stopped checking in while held');
  assert(
    held.every((s) => s.page.painted === false),
    JSON.stringify(held),
  );
  assert(
    said.some((s) => time(s) > resumedAt + 6_000 && s.page.painted === true),
    'No frame after the hold',
  );
  assert(
    said.some((s) => s.page.inputs > 0),
    'No input reached the page',
  );
  assert(
    quit.samples.every((s) => s.inFront === false),
    'In front on a desktop nobody uses',
  );
  assert(quit.samples.every((s) => typeof s.windowThreadMs === 'number'));
  checked.push(
    `The record of the quit: ${said.length} check-ins, frames before and after the hold and none during it, input, never in front`,
  );
  // Nothing in it held the window to rebuild it: a window in front of nobody is left alone.
  assert.equal((await reports('windowNotDrawing')).length, 0);
} catch (error) {
  failure = error;
  page?.close();
  if (app && (await desktop.windows(app).catch(() => [])).length)
    execFileSync(join(system, 'System32/taskkill.exe'), ['/PID', `${app}`, '/T', '/F']);
} finally {
  desktop.close();
}

if (onScreen && !failure) {
  let shown;
  let before;
  try {
    // WebView2 shares one browser process per data folder: the one that ended must be gone.
    await until(
      'the hidden app’s WebView2 gone',
      () => !processes().some((p) => (p.CommandLine ?? '').includes(identifier)),
      60_000,
    );
    const log = (await import('node:fs')).openSync(at('on-screen.log'), 'w');
    shown = spawn(exe, [], { env, cwd: root, stdio: ['ignore', log, log] });
    app = shown.pid;
    page = await attach();
    await page.invoke('set_close_to_tray', { enabled: true });
    await page.invoke('set_desktop_notifications', { enabled: false, sound: false });
    // The chat went to History as the app started: open it.
    await page.evaluate(async () => {
      [...document.querySelectorAll('[role="tab"]')]
        .find((t) => /^History/.test(t.innerText))
        ?.click();
      await new Promise((done) => setTimeout(done, 300));
      document.querySelector('.conversation-item')?.click();
    });
    await showsChat(page);
    // Out of the way in the tray until the user's computer is quiet.
    await page.button('Close window');
    /** Whether the app's own window is in front, rather than its tray menu's. */
    const front = () => JSON.parse(helper('State', { QAProcessId: app })).mainInFront;
    // What this check does is input too, and so is the key Tauri presses as it brings its window
    // to the front: input in the moments after a step is the check's own.
    let actedAt = 0;
    const press = (action, options) => {
      helper(action, options);
      actedAt = Date.now();
    };
    /** Nobody has used the computer since this check's latest step: it goes on. */
    const quiet = () =>
      assert(
        Number(helper('Idle')) + 2_500 >= Date.now() - actedAt,
        'Someone used the computer: stopped',
      );
    /** Whether another app can take Ctrl+R, once the app has had time to take or give it back. */
    const settles = (free) =>
      until(`Ctrl+R ${free ? 'free' : 'held'}`, () => keyFree().free === free, 3_000);
    // Only once nobody has used the keyboard or pointer for 15 seconds.
    await until('a quiet moment', () => Number(helper('Idle')) > 15_000, 600_000);
    before = helper('Foreground');
    press('Tray', { QAProcessId: app, Item: 'Open Agent Studio' });
    await sleep(1500);
    /**
     * The QA window in front, whether Ctrl+R is then the app's, and with `pressing` Ctrl+R
     * pressed: in one helper, since a process starting can take the front from the window.
     * Windows keeps an app that took no input from coming to the front by itself, so the helper
     * brings it there as a click does.
     */
    const frontKey = (pressing) => {
      const result = JSON.parse(helper('FrontKey', { QAProcessId: app, Press: pressing }));
      actedAt = Date.now();
      assert(result.front, 'The window did not come to the front');
      assert(result.held, 'Ctrl+R is not the app’s while its window is in front');
      return result;
    };
    frontKey(false);
    checked.push('Ctrl+R is the app’s while its window is in front');

    for (const [how, reason] of [
      [
        () => {
          quiet();
          assert(frontKey(true).pressed, 'Ctrl+R was not pressed');
        },
        'shortcut',
      ],
      [() => press('Tray', { QAProcessId: app, Item: 'Reload window' }), 'reload'],
    ]) {
      const old = webview(app).browser.ProcessId;
      page.close();
      how();
      page = await until(
        'the window built again',
        async () => webview(app).browser?.ProcessId !== old && (await attach()),
        120_000,
      );
      await showsChat(page);
      await until(`a ${reason} record`, async () =>
        (await records()).some((r) => r.reason === reason),
      );
      checked.push(
        `${reason === 'shortcut' ? 'Ctrl+R' : 'Reload window'} builds the window again with its chat open`,
      );
    }
    // The window built again takes Ctrl+R too.
    frontKey(false);
    checked.push('The window built again holds Ctrl+R while in front');

    quiet();
    press('Restore', { Window: before });
    await until('another window in front', () => !front());
    await settles(true);
    checked.push('Ctrl+R goes back to the other apps once another window is in front');

    helper('Tray', { QAProcessId: app, Item: 'Quit Agent Studio' });
    await until('the end of the app', () => shown.exitCode !== null, 60_000);
    await until(
      'the record of the quit',
      async () => (await records()).filter((r) => r.reason === 'quit').length === 2,
    );
    checked.push('Quit in the tray menu ends the app and writes its record');
  } catch (error) {
    failure = error;
    const state = shown?.exitCode === null ? helper('State', { QAProcessId: app }) : 'ended';
    if (before) helper('Restore', { Window: before });
    // Quit from the tray writes the record of what the app saw meanwhile.
    try {
      if (shown?.exitCode === null) {
        helper('Tray', { QAProcessId: app, Item: 'Quit Agent Studio' });
        await until('the end of the app', () => shown.exitCode !== null, 30_000);
      }
    } catch {}
    const last = (await records()).at(-1);
    console.error(
      JSON.stringify({ state, reason: last?.reason, samples: last?.samples.slice(-8) }, null, 2),
    );
  } finally {
    page?.close();
    if (shown && shown.exitCode === null)
      execFileSync(join(system, 'System32/taskkill.exe'), ['/PID', `${shown.pid}`, '/T', '/F']);
  }
}

console.log(JSON.stringify({ checked, ...(failure ? { root } : {}) }, null, 2));
if (failure) throw failure;
await rm(root, { recursive: true, force: true, maxRetries: 20, retryDelay: 500 });
process.exit(0);
