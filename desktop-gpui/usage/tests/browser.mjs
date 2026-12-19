// Native-looking scenarios using actual dedicated Workers in two mobile browsers.
// All origins and script URLs here are loopback-only.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { once } from 'node:events';
import { existsSync, readFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium, webkit } from 'playwright';
import { buildUsage } from '../assets.mjs';

const cwd = fileURLToPath(new URL('../', import.meta.url));
const out = join(cwd, 'target', 'browser-check');
const target = 'wasm32-unknown-unknown';
const installed = join(
  cwd,
  '..',
  'target',
  'web-tools',
  'bin',
  process.platform === 'win32' ? 'wasm-bindgen.exe' : 'wasm-bindgen',
);
const bindgen = process.env.WASM_BINDGEN ?? (existsSync(installed) ? installed : 'wasm-bindgen');
const debug = !process.argv.includes('--release');
const files = buildUsage(out, bindgen, { debug });
const cargo = (...args) =>
  execFileSync('cargo', args, { cwd, stdio: ['ignore', 'pipe', 'inherit'], encoding: 'utf8' });
const root = JSON.parse(
  cargo('metadata', '--locked', '--no-deps', '--format-version=1'),
).target_directory;
cargo(
  'build',
  '--locked',
  '--target',
  target,
  '--example',
  'usage_browser',
  ...(debug ? [] : ['--release']),
);
execFileSync(
  bindgen,
  [
    '--target',
    'web',
    '--no-typescript',
    '--out-dir',
    out,
    '--out-name',
    'scenario',
    join(root, target, debug ? 'debug' : 'release', 'examples', 'usage_browser.wasm'),
  ],
  { stdio: 'inherit' },
);
files.push('scenario.js', 'scenario_bg.wasm');

async function exercise(engine) {
  const served = new Set();
  const server = createServer((req, res) => {
    if (req.url === '/') {
      res.writeHead(200, { 'content-type': 'text/html' });
      return res.end('<!doctype html><meta charset=utf-8><title>Usage worker</title>');
    }
    const name = files.find((f) => req.url === '/' + f);
    if (!name) {
      res.writeHead(404);
      return res.end();
    }
    served.add(name);
    res.writeHead(200, {
      'content-type': name.endsWith('.wasm') ? 'application/wasm' : 'text/javascript',
    });
    res.end(readFileSync(join(out, name)));
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  const origin = 'http://127.0.0.1:' + server.address().port;
  let browser;
  try {
    browser = await engine.launch();
    const context = await browser.newContext({
      viewport: { width: 390, height: 844 },
      hasTouch: true,
      isMobile: true,
      locale: 'pt-BR',
      timezoneId: 'America/Sao_Paulo',
    });
    await context.route('**/*', (route) =>
      new URL(route.request().url()).origin === origin ? route.continue() : route.abort(),
    );
    const page = await context.newPage();
    const errors = [];
    page.on('pageerror', (e) => errors.push(e.message));
    page.on('console', (m) => {
      if (m.type() === 'error') errors.push(m.text());
    });
    const workers = [];
    page.on('worker', (worker) => workers.push(worker.url()));
    await page.addInitScript(() => {
      window.inspection = { sparse: [], spend: [], batches: 0, headers: 0, excluded: false };
      const state = window.inspection;
      window.Worker = class extends Worker {
        postMessage(value, ...rest) {
          state.batches++;
          state.excluded ||= value.includes('isolated worker marker');
          for (const item of JSON.parse(value)) {
            if (item.Message) state.headers++;
            if (item.Sync) {
              state.sparse.push(state.headers);
              state.headers = 0;
            }
            if (item.Spend) {
              state.spend.push([item.Spend.id, state.headers]);
              state.headers = 0;
            }
            if (item.ReadTime) state.headers = 0;
          }
          return super.postMessage(value, ...rest);
        }
      };
    });
    await page.goto(origin);
    const result = await page.evaluate(async () => {
      const api = await import('./scenario.js');
      await api.default();
      return { result: await api.run_scenario(), ...window.inspection };
    });
    assert.deepEqual(errors, []);
    assert.equal(result.result, 'passed');
    assert.equal(result.excluded, false);
    assert.deepEqual(result.sparse, [606, 0, 1, 0]);
    // The existing chat shares the compact ledger with the limit worker.
    // Only the new Codex chat needs to project its two session readings.
    assert.deepEqual(result.spend, [
      [11, 0],
      [12, 2],
    ]);
    assert.ok(result.batches > 10);
    assert.deepEqual(workers, [origin + '/usage-worker.js']);
    assert.deepEqual(served, new Set(files));
    console.log(
      engine.name(),
      'passed 303 replies, fork deduplication, one-message updates, active spend, report paging, scoped time, command privacy and sign-out in a dedicated WASM worker',
    );
  } finally {
    await browser?.close();
    server.closeAllConnections();
    await new Promise((resolve) => server.close(resolve));
  }
}
for (const engine of [chromium, webkit]) await exercise(engine);
