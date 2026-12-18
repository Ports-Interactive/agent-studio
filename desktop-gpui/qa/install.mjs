// Public signed-out PWA. Exercise real controls and service worker, stubbing only
// installer availability and the browser-owned prompt. Never run an installer.
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium, webkit } from 'playwright';
import { launch } from './phone.mjs';
import { fixture } from '../relay-client/tests/fixture.mjs';
import { listen } from '../web/serve.mjs';

const root = fileURLToPath(new URL('../../artifacts/gpui/', import.meta.url));
mkdirSync(root, { recursive: true });
const dir = mkdtempSync(join(root, 'install-'));
console.log(dir);
for (const engine of [chromium, webkit]) {
  const received = [],
    downloads = [];
  let status = 'error';
  const webServer = await listen();
  const [web] = webServer.listeners('request');
  webServer.removeListener('request', web);
  const relay = await fixture({
    webServer,
    serve(req, res) {
      if (req.url === '/downloads/manifest.json') {
        received.push(req.method);
        if (status === 'error') return res.writeHead(503).end('{}');
        return res
          .writeHead(200, { 'content-type': 'application/json' })
          .end(
            JSON.stringify({
              windows: status === 'available',
              url: 'https://invalid.test/other.exe',
            }),
          );
      }
      if (req.url.startsWith('/downloads/')) {
        downloads.push(relay.origin + req.url);
        return res
          .writeHead(200, {
            'content-type': 'application/octet-stream',
            'content-disposition': 'attachment',
          })
          .end('synthetic file');
      }
      return web(req, res);
    },
  });
  const browser = await launch(engine);
  try {
    const ctx = await browser.newContext({
      viewport: { width: 1080, height: 740 },
      deviceScaleFactor: 2,
    });
    const page = await ctx.newPage();
    const errors = [];
    page.on('pageerror', (e) => errors.push(String(e)));
    const until = async (id) =>
      page.waitForFunction((id) => window.studioFrame?.controls?.[id], id, { timeout: 40000 });
    const press = async (id) => {
      const [x, y, w, h] = await (await until(id)).jsonValue();
      await page.mouse.click(x + w / 2, y + h / 2);
    };
    const shot = async (stage) => {
      await page.evaluate(
        () => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => r()))),
      );
      await page.screenshot({
        path: join(dir, engine.name() + '-' + stage + '.png'),
        scale: 'css',
      });
    };
    const signedOut = async () => {
      await page.waitForFunction(
        () =>
          window.studioFrame?.relay === 'Disconnected' &&
          !window.studioFrame.ready &&
          !window.studioFrame.controls.submit,
      );
      await until('install');
    };
    await page.goto(relay.origin + '/?qa=1');
    await signedOut();
    await page.waitForFunction(() => navigator.serviceWorker?.controller?.state === 'activated');
    const manifest = await page.evaluate(
      async () => await (await fetch(document.querySelector('link[rel=manifest]').href)).json(),
    );
    assert.equal(manifest.name, 'Agent Studio Viewer');
    assert.equal(manifest.display, 'standalone');
    await shot('login');
    await press('install');
    await until('retry-installer');
    await shot('error');
    status = 'available';
    await press('retry-installer');
    await until('windows-installer');
    await shot('available');
    const file = page.waitForEvent('download', { timeout: 10000 });
    await press('windows-installer');
    const download = await file;
    assert.equal(readFileSync(await download.path(), 'utf8'), 'synthetic file');
    assert.equal(download.url(), relay.origin + '/downloads/agent-studio-windows-x64-setup.exe');
    assert.deepEqual(downloads, [relay.origin + '/downloads/agent-studio-windows-x64-setup.exe']);
    await download.delete();
    // Browser prompt events are one-shot even if the browser declines installation.
    await page.evaluate(() => {
      const event = new Event('beforeinstallprompt', { cancelable: true });
      window.testPrompts = 0;
      event.prompt = async () => {
        window.testPrompts++;
      };
      window.dispatchEvent(event);
    });
    await press('install-viewer');
    await page.waitForFunction(
      () => window.testPrompts === 1 && !window.studioFrame?.controls['install-viewer'],
    );
    status = 'missing';
    await press('install');
    await press('install-viewer');
    await page.waitForTimeout(350);
    await shot('help');
    assert.equal(await page.evaluate(() => window.testPrompts), 1);
    assert.deepEqual(received, ['GET', 'GET', 'GET']);
    assert(!(await page.evaluate(() => window.studioFrame.controls['windows-installer'])));
    await page.keyboard.press('Escape');
    await page.waitForFunction(() => !window.studioFrame.controls['install-viewer']);
    assert.deepEqual(
      await page.evaluate(async () => {
        const cached = [];
        for (const cache of await caches.keys())
          for (const req of await (await caches.open(cache)).keys()) {
            const path = new URL(req.url).pathname;
            if (path.startsWith('/v1/') || path.startsWith('/downloads/')) cached.push(path);
          }
        return cached;
      }),
      [],
    );
    assert.deepEqual(errors, []);
    console.log(
      engine.name(),
      'verified installer availability, fixed paths, prompt consumption, keyboard close and shell cache',
    );
  } finally {
    await browser.close();
    await relay.close();
  }
}
