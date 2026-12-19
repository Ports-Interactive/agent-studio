// Visual-only companion to native.mjs, against the same assigned Tauri
// reference, synthetic data, private desktop and marked test profile.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createRequire } from 'node:module';
import { dirname, join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import fs from 'node:fs';
import { binaries, createNative, launchNative, until } from './desktop.mjs';
import { fresh, title } from './isolation.mjs';
import { workload } from './workload.mjs';
import { visible } from './paint.mjs';

const require = createRequire(import.meta.url);
const { PNG } = require(
  join(dirname(require.resolve('playwright-core/package.json')), 'lib', 'utilsBundle.js'),
);
const [reference, prepared] = process.argv.slice(2);
const out = fresh('native-zoom-');
console.log('Reference screenshots', out);
const programs = binaries(out, reference, prepared);
const lab = createNative('tauri', programs, workload());
const keys = fileURLToPath(new URL('tauri-zoom.ps1', import.meta.url));

await launchNative(lab, async ({ desktop, window, pid, shot, scale, dir }) => {
  const capture = (zoom) => join(out, 'tauri-zoom-' + zoom + '.png');
  const welcome = async (name) => {
    const file = capture(name);
    await until(async () => {
      await shot(file);
      return visible(file, scale).welcome;
    }, 'Reference welcome');
    await pause(550);
    await shot(file);
    assert(visible(file, scale).welcome);
    return PNG.sync.read(fs.readFileSync(file));
  };
  const press = async (action) => {
    const target = (await desktop.windows(pid)).find((w) => w.window === window.window);
    assert(target && target.title === title, 'Expected only the staged desktop reference');
    const focused = await desktop.focused(window.window);
    assert(focused.some((w) => w.window === window.window));
    execFileSync(
      join(lab.env.SystemRoot, 'System32/WindowsPowerShell/v1.0/powershell.exe'),
      [
        '-NoProfile',
        '-NonInteractive',
        '-File',
        keys,
        '-Parent',
        String(process.pid),
        '-Application',
        String(pid),
        '-Window',
        String(window.window),
        '-Focus',
        String(focused[0].window),
        '-Action',
        action,
      ],
      { cwd: dir, env: lab.env, windowsHide: true, stdio: ['ignore', 'ignore', 'inherit'] },
    );
    await pause(400);
  };
  const difference = (before, after) => {
    assert.equal(before.width, after.width);
    assert.equal(before.height, after.height);
    let changed = 0;
    for (let i = 0; i < before.data.length; i += 4)
      if (
        Math.abs(before.data[i] - after.data[i]) +
          Math.abs(before.data[i + 1] - after.data[i + 1]) +
          Math.abs(before.data[i + 2] - after.data[i + 2]) >
        48
      )
        changed++;
    return changed / (before.width * before.height);
  };
  const initial = await welcome(100);
  for (const [action, steps] of [
    ['larger', [110, 125, 150, 175, 200, 250, 300]],
    ['smaller', [90, 80, 75, 67, 50]],
  ]) {
    let previous = initial;
    try {
      for (const level of steps) {
        await press(action);
        const file = capture(level);
        await shot(file);
        const next = PNG.sync.read(fs.readFileSync(file));
        assert(
          difference(previous, next) > 0.005,
          'Reference did not visibly rescale at ' + level + '%',
        );
        previous = next;
        console.log('Visible change at', level + '%');
      }
    } finally {
      await press('reset');
    }
    const reset = await welcome('reset-' + action);
    assert(difference(initial, reset) < 0.007, 'Ctrl+0 must restore the original welcome');
  }
});
