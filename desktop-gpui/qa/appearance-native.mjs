// Run against a local release build on Windows. This checks rendered pixels
// from a new hidden desktop and never posts input to the interactive session.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { hiddenDesktop } from '../../scripts/hidden-desktop.mjs';

const root = fileURLToPath(new URL('../../artifacts/gpui/', import.meta.url));
const exe = process.argv[2]
  ? resolve(process.argv[2])
  : fileURLToPath(new URL('../target/release/studio-gpui.exe', import.meta.url));
assert.equal(process.platform, 'win32');
assert(existsSync(exe), 'Build the native release executable first');
mkdirSync(root, { recursive: true });
const out = mkdtempSync(join(root, 'appearance-native-'));
console.log('Screenshots', out);
const log = join(out, 'panic.txt');
const env = Object.fromEntries(
  Object.entries(process.env).filter(([key]) =>
    /^(systemroot|windir|comspec|path|pathext|programfiles(\(x86\))?|programdata|processor_architecture|number_of_processors)$/i.test(
      key,
    ),
  ),
);
const desk = hiddenDesktop({
  ...env,
  USERPROFILE: out,
  APPDATA: out,
  LOCALAPPDATA: out,
  TEMP: out,
  TMP: out,
  STUDIO_QA_SCROLL: '1',
  STUDIO_GPUI_DEMO: '1',
  STUDIO_PREVIEW_LOG: log,
});
let pid, hwnd, frame;
const checks = [];
function guard() {
  if (existsSync(log)) throw new Error(readFileSync(log, 'utf8'));
}
async function waitFrame(width = 0) {
  const until = Date.now() + 30000;
  do {
    guard();
    const window = (await desk.windows(pid)).find(
      (w) => w.visible && w.title.startsWith('offset='),
    );
    if (window) {
      const info = Object.fromEntries(window.title.split(' ').map((entry) => entry.split('=')));
      hwnd = window.window;
      const scale = Number(info.scale);
      if (scale > 0 && (!width || Math.abs(width - Number(info.width)) < 1)) {
        const border = (window.width - Number(info.width) * scale) / 2;
        frame = { scale, window, border, width: Number(info.width), height: Number(info.height) };
        return;
      }
    }
    await pause(100);
  } while (Date.now() < until);
  throw new Error('No matching GPUI frame');
}
async function click(x, y) {
  const { window, border, scale } = frame;
  const result = await desk.click(
    Math.round(window.x + border + x * scale),
    Math.round(window.y + y * scale),
  );
  assert.equal(result.window, hwnd, 'The click missed the isolated GPUI window');
}
async function shot(name, ...samples) {
  await pause(450);
  guard();
  const path = join(out, name + '.png');
  await desk.picture(hwnd, path);
  for (const [x, y, hex] of samples) {
    checks.push({
      name,
      path,
      x: Math.round(frame.border + x * frame.scale),
      y: Math.round(y * frame.scale),
      hex,
    });
  }
}
try {
  pid = await desk.start(exe, out);
  await waitFrame();
  await desk.activate(hwnd);
  if (Math.abs(frame.width - 1440) > 0.5 || Math.abs(frame.height - 910) > 0.5) {
    const { window, scale } = frame;
    assert(
      await desk.place(
        hwnd,
        0,
        0,
        Math.round(window.width + (1440 - frame.width) * scale),
        Math.round(window.height + (910 - frame.height) * scale),
      ),
    );
    await waitFrame(1440);
  }
  console.log('Viewport', frame.width, frame.height, 'scale', frame.scale);
  const x = frame.width / 2 - 360;
  const y = frame.height / 2 - 410;
  const sheet = [x + 580, y + 42];
  const accent = [x + 32, y + 517];
  await shot('start', [x + 539, y + 52, '111113']);
  await click(frame.width - 43, 68);
  await shot('graphite', [...sheet, '161618'], [...accent, 'c4e88c']);
  await click(x + 128, y + 85);
  await shot('light', [...sheet, 'ffffff']);
  await click(x + 50, y + 85);
  await click(x + 300, y + 145);
  await shot('midnight', [...accent, '7cc4ff']);
  await click(x + 686, y + 27);
  await shot('chat', [x + 539, y + 52, '0e1320']);
  // Decode the real window captures with the platform image library,
  // independently of GPUI's own theme or layout data.
  const values = JSON.parse(
    execFileSync(
      join(process.env.SystemRoot, 'System32/WindowsPowerShell/v1.0/powershell.exe'),
      [
        '-NoProfile',
        '-NonInteractive',
        '-Command',
        [
          "$ErrorActionPreference='Stop'",
          'Add-Type -AssemblyName System.Drawing',
          '$samples=ConvertFrom-Json $env:STUDIO_SAMPLE_POINTS',
          '$colors=foreach ($s in $samples) {',
          '  $bitmap=[System.Drawing.Bitmap]::new($s.path)',
          '  try { $bitmap.GetPixel($s.x,$s.y).Name.Substring(2) } finally { $bitmap.Dispose() }',
          '}',
          'ConvertTo-Json -Compress -InputObject $colors',
        ].join('\n'),
      ],
      {
        windowsHide: true,
        encoding: 'utf8',
        env: { ...env, TEMP: out, TMP: out, STUDIO_SAMPLE_POINTS: JSON.stringify(checks) },
      },
    ),
  );
  for (const [index, { hex, name }] of checks.entries()) assert.equal(values[index], hex, name);
  console.log('Native palette, modal and return to chat passed');
} finally {
  try {
    if (frame) await click(frame.width - 21, 22).catch(() => {});
    await pause(450);
    if (pid && (await desk.windows(pid)).some((w) => w.window === hwnd)) process.kill(pid);
  } finally {
    desk.close();
  }
  guard();
}
