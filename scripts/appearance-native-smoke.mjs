// Settings → Appearance in an isolated native app, with no provider
// (docs/standards/design-system.md): the script in app.html runs under the shipped policy, the
// window is dark or light as chosen and under System as Windows is, this computer's fonts are listed
// and one of them shows, a bundled font reaches a visual's frame, Ctrl with + and 0 zooms the
// window, and the next starts open in the chosen theme's background, at its zoom, without showing
// another color first. Last, the window that WebView2's end makes the app build again has both too.
//
//   npm run build
//   npx tauri build --debug --no-bundle --config scripts/native-appearance.tauri.json
//   APPEARANCE_QA_EXECUTABLE=<long path of that agent-studio.exe> node scripts/appearance-native-smoke.mjs
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { nativePage } from './native-page.mjs';

const identifier = 'com.vinicius.agentstudio.appearance-qa';
const port = 19931;
const executable = resolve(
  process.env.APPEARANCE_QA_EXECUTABLE ?? 'src-tauri/target/debug/agent-studio.exe',
);
const data = join(process.env.LOCALAPPDATA, identifier);
const output = 'artifacts/appearance-native';
const chatTitle = 'Appearance QA chat';
const sepia = { hex: '#f8f1e3', rgb: 'rgb(248, 241, 227)' };
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
await mkdir(output, { recursive: true });

const powershell = (...args) =>
  execFileSync('powershell.exe', ['-NoProfile', '-NonInteractive', ...args], {
    encoding: 'utf8',
    windowsHide: true,
  }).trim();
// Task Scheduler launch: normal Windows storage, never an inherited packaged-app context.
const launch = () =>
  powershell(
    '-ExecutionPolicy',
    'Bypass',
    '-File',
    'scripts/start-windows.ps1',
    '-Executable',
    executable,
  );
function processes() {
  const listed = powershell(
    '-Command',
    "Get-CimInstance Win32_Process -Filter \"Name='agent-studio.exe' or Name='msedgewebview2.exe'\" | Select-Object ProcessId, ParentProcessId, ExecutablePath, CommandLine | ConvertTo-Json -Compress",
  );
  return [listed ? JSON.parse(listed) : []].flat();
}
const appOf = (all) =>
  all.find((each) => each.ExecutablePath?.toLowerCase() === executable.toLowerCase());
const browserOf = (all) =>
  all.find(
    (each) =>
      each.ParentProcessId === appOf(all)?.ProcessId &&
      /msedgewebview2\.exe$/i.test(each.ExecutablePath ?? '') &&
      !/--type=/.test(each.CommandLine ?? ''),
  );

/** What each new page shows before the app has loaded, and what the policy refused. */
const early = () => {
  window.refused = [];
  document.addEventListener('securitypolicyviolation', (event) => {
    // zod tries once whether it may compile its checks, and goes on without.
    if (event.blockedURI !== 'eval')
      window.refused.push(`${event.violatedDirective} ${event.blockedURI || event.sample}`);
  });
  document.addEventListener('readystatechange', () => {
    if (document.readyState !== 'interactive') return;
    const root = document.documentElement;
    window.opening = {
      theme: root.dataset.theme,
      background: root.style.backgroundColor,
      app: !!document.querySelector('.app-shell'),
    };
  });
};
async function open() {
  const deadline = Date.now() + 120_000;
  for (;;) {
    let page;
    try {
      page = await nativePage(port);
      assert.equal(await page.invoke('plugin:app|identifier'), identifier);
      await page.waitFor(() => document.querySelector('.template-button')?.disabled === false);
      await page.quitOnClose();
      await page.cdp('Page.enable');
      await page.cdp('Page.addScriptToEvaluateOnNewDocument', { source: `(${early})()` });
      return page;
    } catch (error) {
      page?.close();
      if (Date.now() > deadline) throw error;
      await sleep(500);
    }
  }
}
async function reload(page) {
  await page.evaluate(() => (window.before = true));
  await page.cdp('Page.reload');
  await page.waitFor(
    () => !window.before && document.querySelector('.template-button')?.disabled === false,
  );
}
async function close(page) {
  await page.button('Close window');
  page.close();
  const deadline = Date.now() + 30_000;
  while (appOf(processes())) {
    assert(Date.now() < deadline, 'The Appearance QA app did not close.');
    await sleep(250);
  }
}
const kept = async () => JSON.parse(await readFile(join(data, 'window-look.json'), 'utf8'));
async function until(read, check, what) {
  const deadline = Date.now() + 15_000;
  for (;;) {
    const value = await read().catch((error) => error);
    if (check(value)) return value;
    assert(Date.now() < deadline, `${what}: ${JSON.stringify(value)}`);
    await sleep(100);
  }
}
const capture = async (page, name) => {
  const shot = await page.cdp('Page.captureScreenshot', { format: 'png' });
  await writeFile(join(output, `${name}.png`), Buffer.from(shot.data, 'base64'));
};
const key = async (page, key, code) => {
  const each = { key, code, modifiers: 2, windowsVirtualKeyCode: key === '0' ? 48 : 187 };
  await page.cdp('Input.dispatchKeyEvent', { type: 'rawKeyDown', ...each });
  await page.cdp('Input.dispatchKeyEvent', { type: 'keyUp', ...each });
};
const radio = (page, group, name) =>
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
async function font(page, label, sought) {
  await page.click(`[role="combobox"][aria-label="${label}"]`);
  await page.waitFor(() => !!document.querySelector('input[aria-label="Find a font"]'));
  return page.evaluate(async (sought) => {
    const field = document.querySelector('input[aria-label="Find a font"]');
    field.value = sought;
    field.dispatchEvent(new Event('input', { bubbles: true }));
    await new Promise((resolve) => setTimeout(resolve, 100));
    const option = document.querySelector('[role="option"]');
    const name = option.querySelector('.option-name').textContent;
    option.click();
    return name;
  }, sought);
}

// The colors the window shows from the moment it appears, as Windows draws them: one in its sidebar
// and one in its chat. The window is kept on top meanwhile, without taking focus.
const watcher = `
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
Add-Type @'
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Runtime.InteropServices;
public static class Opening {
  [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindow(string kind, string title);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out Rect r);
  [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int t, uint flags);
  [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
  [DllImport("user32.dll")] static extern IntPtr GetDC(IntPtr h);
  [DllImport("gdi32.dll")] static extern uint GetPixel(IntPtr dc, int x, int y);
  public static string Watch(string title, int wait, int watch) {
    SetThreadDpiAwarenessContext((IntPtr)(-4));
    var clock = Stopwatch.StartNew();
    IntPtr h = IntPtr.Zero;
    while (clock.ElapsedMilliseconds < wait) {
      h = FindWindow(null, title);
      if (h != IntPtr.Zero && IsWindowVisible(h)) break;
      System.Threading.Thread.Sleep(2);
    }
    if (h == IntPtr.Zero) return "[]";
    SetWindowPos(h, (IntPtr)(-1), 0, 0, 0, 0, 0x13);
    var shown = Stopwatch.StartNew();
    var seen = new List<string>();
    string last = "";
    IntPtr screen = GetDC(IntPtr.Zero);
    while (shown.ElapsedMilliseconds < watch) {
      Rect r;
      GetWindowRect(h, out r);
      string colors = "";
      foreach (int tenth in new int[] { 1, 6 }) {
        uint c = GetPixel(screen, r.Left + (r.Right - r.Left) * tenth / 10, r.Top + (r.Bottom - r.Top) / 5);
        colors += string.Format(",\\"#{0:x2}{1:x2}{2:x2}\\"", c & 255, (c >> 8) & 255, (c >> 16) & 255);
      }
      if (colors != last) seen.Add("[" + shown.ElapsedMilliseconds + colors + "]");
      last = colors;
      System.Threading.Thread.Sleep(2);
    }
    SetWindowPos(h, (IntPtr)(-2), 0, 0, 0, 0, 0x13);
    return "[" + string.Join(",", seen) + "]";
  }
}
'@
'ready'
[Opening]::Watch('Agent Studio Appearance QA', 60000, 2500)
`;
/** Starts the app and tells each pair of colors its window showed, and after how many milliseconds. */
async function launchWatched() {
  const watching = spawn(
    'powershell.exe',
    [
      '-NoProfile',
      '-NonInteractive',
      '-EncodedCommand',
      Buffer.from(watcher, 'utf16le').toString('base64'),
    ],
    { windowsHide: true, stdio: ['ignore', 'pipe', 'inherit'] },
  );
  let text = '';
  const done = new Promise((resolve) => watching.on('close', resolve));
  await new Promise((resolve, reject) => {
    watching.on('error', reject);
    watching.stdout.on('data', (part) => {
      text += part;
      if (text.includes('ready')) resolve();
    });
  });
  launch();
  await done;
  return JSON.parse(text.split('ready')[1]);
}

assert(!appOf(processes()), 'The Appearance QA app is already running.');
launch();
let page = await open();
const errors = [];
const report = { checkedAt: new Date().toISOString(), identifier };
try {
  await page.waitFor(async () => !!(await window.__TAURI_INTERNALS__.invoke('load_workspace')));
  for (let attempt = 0; ; attempt++) {
    const workspace = await page.invoke('load_workspace');
    assert(
      workspace.conversations.every((each) => each.title.startsWith('Appearance QA')),
      'Use only a disposable Appearance QA workspace.',
    );
    if (!workspace.conversations.length) {
      const now = new Date().toISOString();
      const message = (role, text, more = {}) => ({
        id: crypto.randomUUID(),
        role,
        status: 'complete',
        createdAt: now,
        blocks: [{ type: 'markdown', text }],
        ...more,
      });
      workspace.conversations.push({
        id: crypto.randomUUID(),
        title: chatTitle,
        titleStatus: 'fallback',
        settings: { provider: 'codex', model: '', reasoning: '', instructions: '' },
        createdAt: now,
        updatedAt: now,
        messages: [
          message('user', 'Why is the list slow?'),
          message(
            'assistant',
            [
              'Every row was drawn again, as `visible` shows.',
              '<!-- visualize:rows -->',
              "```ts\nconst visible = rows.filter((row) => row.kind !== 'draft');\n```",
            ].join('\n\n'),
            {
              visualizations: [
                { id: 'rows', title: 'Rows', revision: 1, source: '<p id="total">Twelve rows</p>' },
              ],
            },
          ),
        ],
      });
      await page.invoke('save_workspace', { workspace });
    }
    await reload(page);
    const listed = await page.evaluate((title) => {
      document.querySelector('#conversation-tab-history')?.click();
      return new Promise((resolve) =>
        setTimeout(
          () =>
            resolve(
              [...document.querySelectorAll('.conversation-item')].some((row) =>
                row.textContent.includes(title),
              ),
            ),
          300,
        ),
      );
    }, chatTitle);
    if (listed) break;
    assert(attempt < 3, 'The seeded chat did not load.');
  }
  await sleep(3000);
  assert.equal(
    await page.evaluate(() => document.querySelector('.error-banner')?.textContent),
    undefined,
  );

  // The app's own look, as a first start shows it.
  const first = await page.evaluate(() => ({ opening: window.opening, refused: window.refused }));
  report.firstOpening = first.opening;
  assert.deepEqual(first.refused, []);
  assert.equal(first.opening.app, false);
  assert.equal(first.opening.theme, 'dark');
  const pixels = await page.evaluate(() => devicePixelRatio);
  report.displayScale = pixels;

  const fonts = await page.invoke('installed_fonts');
  report.installedFonts = {
    families: fonts.length,
    oneWidth: fonts.filter((each) => each.mono).length,
  };
  assert(fonts.some((each) => each.family === 'Consolas' && each.mono));
  assert(fonts.some((each) => each.family === 'Georgia' && !each.mono));

  // WebView2 takes the theme for the system's, for its menus and the pages in frames, and under
  // System the page hears Windows' own again.
  const windowsLight =
    powershell(
      '-Command',
      "(Get-ItemProperty 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize').AppsUseLightTheme",
    ) !== '0';
  report.windows = windowsLight ? 'light' : 'dark';
  await page.button('Settings');
  await page.waitFor(() => !!document.querySelector('#appearance-heading'));
  for (const [choice, light] of [
    ['Light', true],
    ['System', windowsLight],
    ['Dark', false],
    ['System', windowsLight],
    ['Light', true],
  ]) {
    await radio(page, 'Theme', choice);
    await page.waitFor(
      (light) =>
        matchMedia('(prefers-color-scheme: light)').matches === light &&
        document.documentElement.dataset.theme === (light ? 'light' : 'dark'),
      light,
    );
  }
  await page.waitFor(
    () => !!document.querySelector('[role="radiogroup"][aria-label="Light theme"]'),
  );
  await radio(page, 'Light theme', 'Sepia');
  await page.waitFor((rgb) => getComputedStyle(document.body).backgroundColor === rgb, sepia.rgb);
  await until(
    kept,
    (look) => look.background === sepia.hex && look.theme === 'light',
    'The window kept no background',
  );
  assert.equal(await font(page, 'Interface font', 'georg'), 'Georgia');
  assert.equal(await font(page, 'Chat font', 'source'), 'Source Serif');
  assert.equal(await font(page, 'Code font', 'consol'), 'Consolas');
  await page.waitFor(() =>
    /^"?Georgia/.test(getComputedStyle(document.querySelector('#appearance-heading')).fontFamily),
  );
  await capture(page, 'settings');

  // Ctrl and = zooms the window, twice, and the file keeps it.
  await key(page, '=', 'Equal');
  await page.waitFor((pixels) => Math.abs(devicePixelRatio / pixels - 1.1) < 0.01, pixels);
  await key(page, '=', 'Equal');
  await page.waitFor((pixels) => Math.abs(devicePixelRatio / pixels - 1.25) < 0.01, pixels);
  report.kept = await until(kept, (look) => look.zoom === 1.25, 'The window kept no zoom');

  // A bundled font reaches the visual's frame, which the app's policy lets the window read.
  await page.evaluate((title) => {
    document.querySelector('#conversation-tab-history')?.click();
    setTimeout(
      () =>
        [...document.querySelectorAll('.conversation-item')]
          .find((row) => row.textContent.includes(title))
          ?.click(),
      200,
    );
  }, chatTitle);
  await page.waitFor(() => !!document.querySelector('iframe[title="Rows visualization"]'));
  const inventory = await until(
    async () =>
      (await (await fetch(`http://127.0.0.1:${port}/json/list`)).json()).filter(
        (each) => each.type === 'iframe',
      ),
    (frames) => Array.isArray(frames) && frames.length === 1,
    'No frame of its own for the visual',
  );
  const frame = await nativeFrame(inventory[0].webSocketDebuggerUrl);
  report.visual = await until(
    () =>
      frame.evaluate(() => ({
        font: getComputedStyle(document.body).fontFamily.split(',')[0].replaceAll('"', ''),
        loaded: [...document.fonts]
          .filter((face) => face.status === 'loaded')
          .map((face) => face.family.replaceAll('"', '')),
        text: document.querySelector('#total')?.textContent,
      })),
    (value) => value?.loaded?.some((each) => /Source Serif/.test(each)),
    'The visual has no Source Serif',
  );
  frame.close();
  assert.equal(report.visual.font, 'Source Serif 4 Variable');
  assert.deepEqual(await page.evaluate(() => window.refused), []);
  await capture(page, 'chat');

  // Whether WebView2 lets a page take a color off the screen, which ColorPicker.svelte leaves out
  // since it calls each one off at once: else it waits for a click until called off here.
  report.screenColor = (
    await page.cdp('Runtime.evaluate', {
      expression: `(async () => {
        if (!window.EyeDropper) return 'absent';
        const stop = new AbortController();
        let called = false;
        setTimeout(() => { called = true; stop.abort(); }, 700);
        try { await new EyeDropper().open({ signal: stop.signal }); return 'picked'; }
        catch (error) { return called ? 'waits for a click' : String(error); }
      })()`,
      awaitPromise: true,
      returnByValue: true,
      userGesture: true,
    })
  ).result.value;

  errors.push(...page.errors);
  await close(page);

  // The next starts, since a wrong color shows on some alone: the theme's background from the first
  // frame. Windows fades the window in, and what the page draws goes through the display's color
  // profile and has surfaces of its own, all within a few steps of the background.
  const near = (color) =>
    [1, 3, 5].every(
      (at) =>
        Math.abs(
          Number.parseInt(color.slice(at, at + 2), 16) -
            Number.parseInt(sepia.hex.slice(at, at + 2), 16),
        ) <= 24,
    );
  report.starts = [];
  report.otherColors = [];
  for (let start = 0; start < 4; start++) {
    if (start) await close(page);
    const colors = await launchWatched();
    report.starts.push(colors);
    const there = colors.findIndex(([, ...pair]) => pair.every((each) => each === sepia.hex));
    assert(there >= 0, `The window opened in another background: ${JSON.stringify(colors)}`);
    report.otherColors.push(...colors.slice(there).filter(([, ...pair]) => !pair.every(near)));
    page = await open();
    assert.equal(
      await page.evaluate(() => getComputedStyle(document.body).backgroundColor),
      sepia.rgb,
    );
    errors.push(...page.errors);
  }
  // Its zoom too.
  await page.waitFor((pixels) => Math.abs(devicePixelRatio / pixels - 1.25) < 0.01, pixels);
  await reload(page);
  report.laterOpening = await page.evaluate(() => window.opening);
  assert.deepEqual(report.laterOpening, { theme: 'light', background: sepia.rgb, app: false });

  // The window the app builds again once WebView2's browser process ended has both too.
  errors.push(...page.errors);
  const old = browserOf(processes());
  assert(old, 'The QA app has no WebView2 browser process');
  page.close();
  execFileSync('taskkill.exe', ['/F', '/PID', String(old.ProcessId)], { windowsHide: true });
  await until(
    async () => browserOf(processes()),
    (next) => next && next.ProcessId !== old.ProcessId,
    'The window was not built again',
  );
  page = await open();
  await page.waitFor((pixels) => Math.abs(devicePixelRatio / pixels - 1.25) < 0.01, pixels);
  assert.equal(
    await page.evaluate(() => getComputedStyle(document.body).backgroundColor),
    sepia.rgb,
  );
  await key(page, '0', 'Digit0');
  await page.waitFor((pixels) => Math.abs(devicePixelRatio / pixels - 1) < 0.01, pixels);
  await until(kept, (look) => look.zoom === 1, 'The window kept its zoom');
  errors.push(...page.errors);
  assert.deepEqual(errors, []);
  await writeFile(join(output, 'result.json'), JSON.stringify(report, null, 2));
  console.log(JSON.stringify({ ...report, starts: report.starts.length }, null, 2));
  assert.deepEqual(report.otherColors, [], 'Another color showed while the window opened.');
  await close(page);
  console.log('APPEARANCE_NATIVE_PASSED');
  process.exit(0);
} catch (error) {
  await capture(page, 'failed').catch(() => {});
  await close(page).catch(() => {});
  console.error(error);
  process.exit(1);
}

/** The page inside a frame, which has an address of its own. */
async function nativeFrame(address) {
  const socket = new WebSocket(address);
  await new Promise((resolve, reject) => {
    socket.onopen = resolve;
    socket.onerror = reject;
  });
  let next = 0;
  const pending = new Map();
  socket.onmessage = ({ data }) => {
    const { id, result, error } = JSON.parse(data);
    pending.get(id)?.(error ? Promise.reject(new Error(error.message)) : result);
    pending.delete(id);
  };
  return {
    close: () => socket.close(),
    evaluate: async (fn) => {
      const id = ++next;
      const answer = new Promise((resolve) => pending.set(id, resolve));
      socket.send(
        JSON.stringify({
          id,
          method: 'Runtime.evaluate',
          params: { expression: `(${fn})()`, awaitPromise: true, returnByValue: true },
        }),
      );
      return (await answer).result.value;
    },
  };
}
