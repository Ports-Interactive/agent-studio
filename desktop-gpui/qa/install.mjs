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
  if (process.env.STUDIO_TEST_WEB && process.env.STUDIO_TEST_WEB !== engine.name()) continue;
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
        return res.writeHead(200, { 'content-type': 'application/json' }).end(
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
    page.on('pageerror', (e) => errors.push(e.name));
    await ctx.route(
      (url) => url.origin !== relay.origin,
      (route) => {
        errors.push('Unexpected external request');
        return route.abort();
      },
    );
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
    // A browser may decide the loopback origin is installable at any
    // time. Exercise only the one-shot prompt objects created below.
    await page.addInitScript(() => {
      window.addEventListener(
        'beforeinstallprompt',
        (event) => {
          if (event.isTrusted) {
            event.preventDefault();
            event.stopImmediatePropagation();
          }
        },
        true,
      );
    });
    await page.goto(relay.origin + '/?qa=1');
    await signedOut();
    await page.evaluate(() => {
      Object.defineProperty(navigator, 'onLine', { configurable: true, value: false });
      window.dispatchEvent(new Event('offline'));
    });
    await page.waitForFunction(() => window.studioFrame?.sync?.install?.offline);
    await shot('offline');
    await page.evaluate(() => {
      delete navigator.onLine;
      window.dispatchEvent(new Event('online'));
    });
    await page.waitForFunction(() => window.studioFrame?.sync?.install?.offline === false);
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
    // Probes inset to the padding box, inside each 1px border.
    const [left, top, width, height] = await (await until('install-dialog')).jsonValue();
    assert(
      Math.abs(width + 2 - 560) <= 1 && Math.abs(left - 1 - 260) <= 1,
      'Desktop dialog width: ' + [left, width],
    );
    assert(
      Math.abs(height + 2 - 318) <= 8 && Math.abs(top + height / 2 - 370) <= 1,
      'Centered installation sheet: ' + [left, top, width, height],
    );
    // With motion enabled the square-button press effect consumes a full
    // row. Both the download icon and the adjacent text must fit.
    for (const id of ['install-viewer', 'windows-installer']) {
      const [x, y, w, h] = await (await until(id)).jsonValue();
      const [left, top, width, height] = await (await until(id + '-label')).jsonValue();
      const borders = id === 'windows-installer' ? 2 : 0;
      assert(
        Math.abs(w + borders - 510) <= 1 && Math.abs(h + borders - 40) <= 1,
        'Desktop action dimensions: ' + [w, h],
      );
      assert(width > 60 && left > x && left + width < x + w);
      assert(height > 0 && top >= y && top + height <= y + h);
      assert(Math.abs(left + width / 2 - (x + w / 2 + 12)) < 2, 'Center icon and text');
    }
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
      event.userChoice = new Promise((resolve) => {
        window.dismissInstall = () => resolve({ outcome: 'dismissed' });
      });
      event.prompt = async () => {
        window.testPrompts++;
      };
      window.dispatchEvent(event);
      if (!event.defaultPrevented) throw Error('One-shot prompt not retained');
    });
    await press('install-viewer');
    await page.waitForFunction(
      () => window.testPrompts === 1 && window.studioFrame?.sync.install.prompting,
    );
    await page.keyboard.press('Escape');
    await press('install-viewer');
    await shot('choice');
    assert.equal(await page.evaluate(() => window.testPrompts), 1);
    assert(await page.evaluate(() => window.studioFrame.sync.install.prompting));
    await page.evaluate(() => window.dismissInstall());
    await page.waitForFunction(
      () => window.testPrompts === 1 && !window.studioFrame?.controls['install-viewer'],
    );
    status = 'missing';
    await press('install');
    await press('install-viewer');
    await page.waitForFunction(
      () => window.studioFrame.sync.install.help && !window.studioFrame.sync.install.pending,
    );
    await shot('help');
    assert.equal(await page.evaluate(() => window.testPrompts), 1);
    assert.deepEqual(received, ['GET', 'GET', 'GET']);
    assert(!(await page.evaluate(() => window.studioFrame.controls['windows-installer'])));
    await page.keyboard.press('Escape');
    await page.waitForFunction(() => !window.studioFrame.controls['install-viewer']);
    // Dismiss a slow lookup and reopen. A late failure belongs to the
    // earlier dialog, even if both were opened before sign-in.
    // Let the real 503 finish on the network and hold its delivery to the
    // app. WebKit may serialize two GETs to the same URL until the first
    // one times out, which would not exercise out-of-order completions.
    status = 'error';
    await page.evaluate(() => {
      const original = window.fetch;
      window.fetch = async function (...args) {
        const response = await original.apply(this, args);
        if (response.url === location.origin + '/downloads/manifest.json') {
          window.fetch = original;
          if (response.status !== 503) throw Error('Expected a failed installer probe');
          await new Promise((resolve) => {
            window.releaseProbe = resolve;
          });
          window.delivered = true;
        }
        return response;
      };
    });
    await press('install');
    await page.waitForFunction(
      () => typeof window.releaseProbe === 'function' && window.studioFrame.sync.install.pending,
    );
    await press('close-install');
    await page.waitForFunction(() => !window.studioFrame.controls['install-viewer']);
    status = 'available';
    await press('install');
    await until('windows-installer');
    await page.evaluate(() => window.releaseProbe());
    await page.waitForFunction(() => window.delivered);
    // A fresh event can appear after the fallback. Rejected prompts
    // unlock Retry without retaining the spent one-shot object.
    await page.evaluate(() => {
      const event = new Event('beforeinstallprompt', { cancelable: true });
      event.prompt = async () => {
        window.testPrompts++;
        throw Error('Synthetic prompt failure');
      };
      window.dispatchEvent(event);
    });
    await press('install-viewer');
    await page.waitForFunction(() => window.studioFrame.sync.install.failed);
    assert(await page.evaluate(() => !!window.studioFrame.controls['windows-installer']));
    await shot('prompt-failed');
    // The browser can deliver a rejected choice before prompt() settles.
    // Both handlers must be installed during this gesture. The late
    // prompt resolution must not close the dialog or unlock any duplicate.
    await page.evaluate(() => {
      const event = new Event('beforeinstallprompt', { cancelable: true });
      event.prompt = () =>
        new Promise((resolve) => {
          window.testPrompts++;
          window.acceptLate = resolve;
        });
      event.userChoice = new Promise((resolve, reject) => {
        window.denyChoice = () => reject(Error('Early rejection of choice'));
      });
      window.dispatchEvent(event);
    });
    await page.waitForFunction(() => !window.studioFrame.sync.install.failed);
    await press('install-viewer');
    await page.waitForFunction(
      () => window.testPrompts === 3 && window.studioFrame.sync.install.prompting,
    );
    await page.evaluate(() => window.denyChoice());
    await page.waitForFunction(() => window.studioFrame.sync.install.failed);
    await page.evaluate(() => window.acceptLate());
    assert(await page.evaluate(() => !!window.studioFrame.controls['install-viewer']));
    await page.evaluate(() => {
      const event = new Event('beforeinstallprompt', { cancelable: true });
      event.prompt = async () => {
        window.testPrompts++;
      };
      event.userChoice = new Promise((resolve, reject) => {
        window.rejectLate = () => reject(Error('Late cancellation'));
      });
      window.dispatchEvent(event);
    });
    await page.waitForFunction(() => !window.studioFrame.sync.install.failed);
    await press('install-viewer');
    await page.waitForFunction(
      () => window.testPrompts === 4 && window.studioFrame.sync.install.prompting,
    );
    await page.evaluate(() => window.dispatchEvent(new Event('appinstalled')));
    await page.waitForFunction(
      () =>
        window.studioFrame.sync.install.installed &&
        !window.studioFrame.controls['install-viewer'] &&
        !window.studioFrame.controls.install,
    );
    await page.evaluate(() => window.rejectLate());
    await shot('installed');
    const installed = await page.evaluate(() => window.studioFrame.sync.install);
    assert(installed.installed && !installed.failed && !installed.prompting);
    assert.deepEqual(received, Array(5).fill('GET'));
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
