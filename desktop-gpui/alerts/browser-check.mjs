// Real Worker and Wasm checks on isolated origins. PushManager, Notification
// and push delivery are synthetic. No request may leave the fixture.
import { chromium, webkit, devices } from '@playwright/test';
import { execFileSync } from 'node:child_process';
import { readFileSync, existsSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { buildAlerts } from './build.mjs';
import { shell } from './tests/shell.mjs';
import { push } from './tests/push.mjs';
import { live } from './tests/paired.mjs';

process.chdir(fileURLToPath(new URL('.', import.meta.url)));
const out = resolve('target/browser-check');
if (!process.argv.includes('--built')) {
  const target = 'wasm32-unknown-unknown';
  const tool =
    process.env.GPUI_BINDGEN ||
    resolve('../target/web-tools/bin/wasm-bindgen' + (process.platform === 'win32' ? '.exe' : ''));
  if (!existsSync(tool)) throw Error('Run the GPUI web build first or specify GPUI_BINDGEN.');
  const run = (program, args) => execFileSync(program, args, { stdio: 'inherit' });
  run('cargo', ['build', '--locked', '--target', target, '--example', 'alerts_browser']);
  const build = JSON.parse(
    execFileSync('cargo', ['metadata', '--locked', '--format-version=1', '--no-deps']),
  );
  run(tool, [
    '--target',
    'web',
    '--no-typescript',
    '--out-dir',
    out,
    '--out-name',
    'alerts',
    join(build.target_directory, target, 'debug/examples/alerts_browser.wasm'),
  ]);
}
const wasm = new Map([
  ['alerts.js', ['text/javascript', readFileSync(join(out, 'alerts.js'))]],
  ['alerts_bg.wasm', ['application/wasm', readFileSync(join(out, 'alerts_bg.wasm'))]],
]);
const reference = execFileSync(
  process.execPath,
  ['--experimental-strip-types', 'tests/legacy/traces.mjs'],
  { encoding: 'utf8', env: { ...process.env, TZ: 'UTC' } },
);
const release = await buildAlerts(true);
for (const engine of [chromium, webkit]) {
  if (process.argv.includes('--chromium-only') && engine !== chromium) continue;
  if (process.argv.includes('--webkit-only') && engine !== webkit) continue;
  const browser = await engine.launch({
    headless: true,
    args:
      engine === chromium ? ['--disable-background-networking', '--disable-component-update'] : [],
  });
  try {
    const options = engine === chromium ? {} : devices['iPhone 13'];
    const context = await browser.newContext(options);
    try {
      await shell(context, wasm, release);
    } finally {
      await context.close();
    }
    console.log(
      engine.name(),
      'registration, shell integrity, cache separation and offline route passed',
    );
    const synthetic = await browser.newContext({ ...options, serviceWorkers: 'block' });
    try {
      await push(synthetic, wasm, release, reference);
    } finally {
      await synthetic.close();
    }
    console.log(
      engine.name(),
      'Wasm lease and event bridge, synthetic permission and subscription lifecycle passed',
    );
    await live(browser, options, wasm, release);
    console.log(
      engine.name(),
      'two paired browser sessions, real 1.x leases and simulated push delivery passed',
    );
  } finally {
    await browser.close();
  }
}
