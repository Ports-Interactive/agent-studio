// Opt-in check, in a real build, that this device's settings live in app data
// (docs/RUST-MIGRATION.md, ticket 10; src-tauri/core/src/device_settings.rs): what an earlier release
// kept in WebView2's storage is copied over once, a fresh WebView2 profile then loses nothing, a
// reload of the page and a window the app builds again show the latest choice, and what app data
// holds as the app starts is what shows.
//
//   npm run build
//   CARGO_TARGET_DIR=<scratch> npx tauri build --debug --no-bundle --config scripts/native-device-settings.tauri.json
//   node scripts/device-settings-native-smoke.mjs <that agent-studio.exe>
//
// Everything is its own: a home folder that holds the app's data and goes with the run, and a
// desktop that never shows. No provider is asked for anything. DEVICE_SETTINGS_QA_KEEP=1 leaves
// the home folder.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { copyFile, mkdir, mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { hiddenDesktop } from './hidden-desktop.mjs';
import { nativePage } from './native-page.mjs';

const identifier = 'com.vinicius.agentstudio.device-settings-qa';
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

const root = realpathSync.native(await mkdtemp(join(tmpdir(), 'studio-device-settings-')));
const at = (...path) => join(root, ...path);
const local = at('home/AppData/Local');
const data = join(local, identifier);
const file = join(data, 'device-settings.json');
const profile = join(data, 'EBWebView');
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
    ([name]) => !/^(path$|claude|anthropic|codex|openai|agent_studio|webview2)/i.test(name),
  ),
);
Object.assign(env, {
  PATH: [join(system, 'System32'), system].join(';'),
  HOME: at('home'),
  USERPROFILE: at('home'),
  LOCALAPPDATA: local,
  APPDATA: at('home/AppData/Roaming'),
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:
    '--remote-debugging-port=0 --disable-gpu --disable-features=CalculateNativeWinOcclusion',
});

const sepia = 'rgb(248, 241, 227)';
/** What app data keeps of this device's settings. */
const kept = () => {
  try {
    return JSON.parse(readFileSync(file, 'utf8')).values;
  } catch {
    return undefined;
  }
};
const processes = () => {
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
};
const alive = (pid) => processes().some((each) => each.ProcessId === pid);
/** The WebView2 browser process of the app. */
const browserOf = (pid) =>
  processes().find(
    (each) =>
      each.ParentProcessId === pid &&
      /msedgewebview2\.exe$/i.test(each.ExecutablePath ?? '') &&
      !/--type=/.test(each.CommandLine ?? ''),
  );

const desktop = hiddenDesktop(env);
let app, page, failure;
const report = { checkedAt: new Date().toISOString() };

/** Ends the app with everything it started, at once. */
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
/** The page of the window, once the app has shown its shell. */
async function attach() {
  const port = await until('the debugging port', () => {
    const named = join(profile, 'DevToolsActivePort');
    return existsSync(named) && readFileSync(named, 'utf8').split('\n')[0];
  });
  page = await until('the page', async () =>
    nativePage(port, 'http://tauri.localhost/').catch(() => undefined),
  );
  await page.waitFor(() => !!document.querySelector('button[aria-label="Settings"]'));
  assert.equal(await page.invoke('plugin:app|identifier'), identifier);
  return page;
}
async function open() {
  rmSync(join(profile, 'DevToolsActivePort'), { force: true });
  app = await desktop.start(at('app/agent-studio.exe'), root);
  return attach();
}
/** Closes the window as its title bar does, which ends the app, and WebView2 with it. */
async function close() {
  await page.button('Close window');
  page.close();
  const pid = app;
  await until('the app to end', () => !alive(pid), 30_000);
  app = undefined;
}
const radio = (group, name) =>
  page.evaluate(
    (group, name) => {
      const radios = [
        ...document.querySelectorAll(`[role="radiogroup"][aria-label="${group}"] [role="radio"]`),
      ];
      const found = radios.find(
        (each) => (each.getAttribute('aria-label') ?? each.textContent).trim() === name,
      );
      if (!found) throw new Error(`No ${name} in ${group}`);
      found.click();
    },
    group,
    name,
  );
async function chooseMode(mode) {
  await page.button('Settings');
  await page.waitFor(() => !!document.querySelector('#appearance-heading'));
  await radio('Theme', mode);
}
const sidebar = () =>
  page.evaluate(() =>
    Number(
      document
        .querySelector('[role="separator"][aria-label="Resize sidebar"]')
        .getAttribute('aria-valuenow'),
    ),
  );
const shows = (theme, background) =>
  page.waitFor(
    (theme, background) =>
      document.documentElement.dataset.theme === theme &&
      (!background || getComputedStyle(document.body).backgroundColor === background),
    theme,
    background,
  );
/** What the app handed this page as the window was made. */
const handed = () => page.evaluate(() => window.__AGENT_STUDIO_SETTINGS__?.values);
const settings = ['agent-studio.theme', 'agent-studio.appearance', 'agent-studio.opening-looks'];

try {
  // An earlier release: what its page chose, kept in WebView2's own storage alone.
  await open();
  await chooseMode('Light');
  await page.waitFor(
    () => !!document.querySelector('[role="radiogroup"][aria-label="Light theme"]'),
  );
  await radio('Light theme', 'Sepia');
  await shows('light', sepia);
  await page.evaluate(() => {
    const handle = document.querySelector('[role="separator"][aria-label="Resize sidebar"]');
    for (let step = 0; step < 6; step++)
      handle.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true }));
  });
  const width = await sidebar();
  const chosen = await until('the choices in app data', () => {
    const values = kept();
    return (
      values?.['agent-studio.theme'] === 'light' &&
      values['agent-studio.appearance']?.includes('sepia') &&
      values['agent-studio.sidebar-width'] === String(width) &&
      values
    );
  });
  const earlier = {
    ...Object.fromEntries(
      [...settings, 'agent-studio.sidebar-width'].map((name) => [name, chosen[name]]),
    ),
    'something-else': 'x',
  };
  await page.evaluate((earlier) => {
    for (const [name, value] of Object.entries(earlier)) localStorage.setItem(name, value);
  }, earlier);
  // WebView2 writes its storage to disk a moment after a change, and as it ends.
  await sleep(8000);
  await close();
  rmSync(file);
  log(`an earlier release kept light, Sepia and a sidebar ${width} px wide in WebView2`);

  // The first start after the update copies those over, once, and shows them.
  await open();
  assert.equal(await handed(), null, 'the app handed over nothing yet');
  const copied = await until('the copy in app data', kept);
  for (const name of Object.keys(earlier))
    if (name !== 'something-else') assert.equal(copied[name], earlier[name], name);
  assert.equal(copied['something-else'], undefined);
  await shows('light', sepia);
  assert.equal(await sidebar(), width);
  report.copied = Object.keys(copied).sort();
  log(`the page copied over ${report.copied.length} settings`);

  // A fresh WebView2 profile loses nothing.
  await close();
  rmSync(profile, { recursive: true, force: true });
  assert(!existsSync(profile));
  await open();
  assert.equal(await page.evaluate(() => localStorage.getItem('agent-studio.theme')), null);
  assert.equal((await handed())['agent-studio.theme'], 'light');
  await shows('light', sepia);
  assert.equal(await sidebar(), width);
  log('a fresh WebView2 profile showed light, Sepia and the sidebar as kept');

  // A reload shows what the page chose since the window was made, from the session's copy,
  // under the shipped policy.
  await chooseMode('Dark');
  await shows('dark');
  await until('dark in app data', () => kept()?.['agent-studio.theme'] === 'dark');
  await page.cdp('Page.enable');
  await page.cdp('Page.addScriptToEvaluateOnNewDocument', {
    source: `(${() => {
      window.refused = [];
      document.addEventListener('securitypolicyviolation', (event) => {
        // zod tries once whether it may compile its checks, and goes on without.
        if (event.blockedURI !== 'eval')
          window.refused.push(`${event.violatedDirective} ${event.blockedURI || event.sample}`);
      });
      document.addEventListener('readystatechange', () => {
        if (document.readyState === 'interactive')
          window.opening = document.documentElement.dataset.theme;
      });
    }})()`,
  });
  await page.evaluate(() => (window.before = true));
  await page.cdp('Page.reload');
  await page.waitFor(
    () => !window.before && !!document.querySelector('button[aria-label="Settings"]'),
  );
  await shows('dark');
  assert.equal(await page.evaluate(() => window.opening), 'dark');
  assert.deepEqual(await page.evaluate(() => window.refused), []);
  assert.equal((await handed())['agent-studio.theme'], 'light', 'as the window was made');
  log('a reload opened dark, as chosen since the window was made');

  // A window the app builds again, once WebView2's browser process ended, is handed the latest.
  const old = await until('the WebView2 browser process', () => browserOf(app));
  page.close();
  rmSync(join(profile, 'DevToolsActivePort'), { force: true });
  execFileSync('taskkill.exe', ['/F', '/PID', String(old.ProcessId)], { windowsHide: true });
  await until(
    'the window built again',
    () => {
      const next = browserOf(app);
      return next && next.ProcessId !== old.ProcessId;
    },
    120_000,
  );
  await attach();
  assert.equal((await handed())['agent-studio.theme'], 'dark');
  await shows('dark');
  assert.equal(await sidebar(), width);
  log('the window built again was handed dark');

  // What app data holds as the app starts is what shows, whatever a page held before.
  await close();
  const saved = JSON.parse(readFileSync(file, 'utf8'));
  saved.values['agent-studio.theme'] = 'light';
  writeFileSync(file, JSON.stringify(saved));
  await open();
  await shows('light', sepia);
  log('a change to app data while the app was closed showed at its next start');
  assert.deepEqual(page.errors, []);
  await close();
  report.passed = true;
  log('PASS');
} catch (error) {
  failure = error;
  report.kept = kept();
} finally {
  page?.close();
  end();
  desktop.close();
  await mkdir(resolve('artifacts'), { recursive: true });
  writeFileSync(
    resolve('artifacts', 'device-settings-native-result.json'),
    JSON.stringify({ ...report, failure: failure && String(failure) }, null, 2),
  );
  if (!process.env.DEVICE_SETTINGS_QA_KEEP)
    await rm(root, { recursive: true, force: true }).catch(() => {});
}
if (failure) throw failure;
process.exit(0);
