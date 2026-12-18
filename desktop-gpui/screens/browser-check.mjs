// Exercise the browser controller through an actual v1 relay and desktop bridge.
// The browser has no account data or fixtures other than a synthetic loopback key.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync, existsSync } from 'node:fs';
import { join } from 'node:path';
import { chromium, webkit, devices } from '@playwright/test';
import { cargo, cwd, exercise } from './tests/fixture.mjs';

const out = join(cwd, 'target', 'browser-check');
if (!process.argv.includes('--built')) {
  const target = 'wasm32-unknown-unknown';
  const tool =
    process.env.GPUI_BINDGEN ||
    join(
      cwd,
      '..',
      'target',
      'web-tools',
      'bin',
      'wasm-bindgen' + (process.platform === 'win32' ? '.exe' : ''),
    );
  if (!existsSync(tool)) throw Error('Run the GPUI web build first or specify GPUI_BINDGEN.');
  const manifest = ['--manifest-path', 'tests/browser/Cargo.toml'];
  cargo(['fmt', ...manifest, '--check']);
  cargo(['clippy', ...manifest, '--target', target, '--locked', '--', '-D', 'warnings']);
  cargo(['build', ...manifest, '--target', target, '--locked']);
  const build = JSON.parse(
    cargo(['metadata', ...manifest, '--locked', '--format-version=1', '--no-deps'], true),
  );
  execFileSync(
    tool,
    [
      '--target',
      'web',
      '--no-typescript',
      '--out-dir',
      out,
      '--out-name',
      'screens',
      join(build.target_directory, target, 'debug/studio_screens_browser.wasm'),
    ],
    { cwd, stdio: 'inherit' },
  );
}
const files = new Map([
  ['/', ['text/html', '<!doctype html><meta charset=utf-8><title>Screen library checks</title>']],
  ['/screens.js', ['text/javascript', readFileSync(join(out, 'screens.js'))]],
  ['/screens_bg.wasm', ['application/wasm', readFileSync(join(out, 'screens_bg.wasm'))]],
]);
function serve(req, res) {
  const file = files.get(req.url);
  if (!file) return res.writeHead(404).end();
  const [mime, body] = file;
  res
    .writeHead(200, {
      'content-type': mime,
      'cache-control': 'no-store',
      'content-security-policy':
        "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; connect-src 'self'; object-src 'none'",
    })
    .end(body);
}

await exercise({
  serve,
  async check({ relay, environment, screen }) {
    for (const engine of [chromium, webkit]) {
      const browser = await engine.launch({
        headless: true,
        args:
          engine === chromium
            ? ['--disable-background-networking', '--disable-component-update']
            : [],
      });
      try {
        const context = await browser.newContext({
          ...(engine === webkit ? devices['iPhone 13'] : {}),
          serviceWorkers: 'block',
        });
        try {
          const denied = [];
          await context.route('**/*', (route) => {
            const url = new URL(route.request().url());
            if (url.origin === relay.origin) return route.continue();
            denied.push(url.origin);
            return route.abort();
          });
          const page = await context.newPage();
          await page.goto(relay.origin);
          await page.evaluate(async () => {
            const wasm = await import('/screens.js');
            await wasm.default();
            window.screenDelay = () => new Promise((resolve) => setTimeout(resolve, 75));
            window.verifyScreen = wasm.exercise;
          });
          await page.evaluate(
            ({ key, environment, screen }) => window.verifyScreen(key, environment, screen),
            { key: relay.key, environment, screen },
          );
          assert.deepEqual(denied, []);
          console.log(
            engine.name(),
            'Wasm remote screen grouping, saved data, real process logs, stop and removal passed.',
          );
        } finally {
          await context.close();
        }
      } finally {
        await browser.close();
      }
    }
  },
});
