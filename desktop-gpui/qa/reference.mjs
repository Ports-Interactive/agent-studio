// Exercise the unmodified production Svelte build with synthetic data only.
// --measure is for an Agent Studio computer reservation. Ordinary runs only make pictures.
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { mkdirSync, mkdtempSync, writeFileSync, existsSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium, webkit } from 'playwright';
import { createRelay } from '../../relay/server.ts';
import { largeWorkspace, installation } from '../../tests/large-workspace.ts';
import { mockDesktop } from '../../tests/desktop-helper.ts';
import { launch, phone } from './phone.mjs';

process.chdir(fileURLToPath(new URL('../../', import.meta.url)));
assert(existsSync('build/service-worker.js'), 'Build the reference with npm run build first.');
const measure = process.argv.includes('--measure');
const root = resolve('artifacts/gpui');
mkdirSync(root, { recursive: true });
const out = mkdtempSync(join(root, measure ? 'reference-measure-' : 'reference-'));
console.log(out);
const fixture = largeWorkspace();
const payload = JSON.stringify(fixture);
const size = Buffer.byteLength(payload);
writeFileSync(join(out, 'synthetic.json'), payload);
const results = [];
async function reference(browser, mobile, index) {
  const token = randomUUID();
  const directory = mkdtempSync(join(out, 'isolated-'));
  const server = createRelay({ token, directory, webDirectory: resolve('build') });
  await new Promise((yes, no) => server.once('error', no).listen(0, '127.0.0.1', yes));
  const url = 'http://127.0.0.1:' + server.address().port + '/';
  const context = await browser.newContext(
    mobile ? phone : { viewport: { width: 1200, height: 760 } },
  );
  const page = await context.newPage();
  const engine = browser.browserType().name();
  const prefix = engine + (mobile ? '-phone-' : '-desktop-');
  const failures = [];
  page.on('pageerror', (e) => failures.push(e.message));
  const shot = async (name) => {
    if (measure && name !== 'failure') return;
    await page.evaluate(() => document.fonts.ready);
    await page.waitForTimeout(400);
    await page.screenshot({ path: join(out, prefix + name + '.png'), scale: 'css' });
  };
  const button = (name) => page.getByRole('button', { name, exact: true });
  const message = page.getByLabel('Message', { exact: true });
  const view = { engine, version: browser.version(), mobile, index, size };
  try {
    if (mobile) {
      const { fleet, conversations } = fixture;
      const response = await fetch(url + 'v1/state', {
        method: 'PUT',
        headers: {
          authorization: 'Bearer ' + token,
          'x-environment-id': installation.id,
          'content-type': 'application/json',
        },
        body: JSON.stringify({ revision: 0, workspace: { fleet, conversations } }),
      });
      assert.equal(response.status, 200, 'Fixture was not accepted by the reference relay');
    } else {
      await mockDesktop(page, 'capabilities');
      await page.addInitScript((data) => {
        if (top === window && !localStorage.getItem('test-workspace'))
          localStorage.setItem('test-workspace', data);
      }, payload);
    }
    if (measure)
      await page.addInitScript(() => {
        const time = () => performance.now();
        const watch = () => {
          if (!window.splashAt && document.querySelector('input[type=password]'))
            window.splashAt = time();
          const input = document.querySelector(
            'textarea[aria-label=Message], [aria-label=Message][contenteditable], .composer-area',
          );
          if (!window.readyAt && input?.getBoundingClientRect().height > 0) {
            window.readyAt = time();
            observer.disconnect();
          }
        };
        const observer = new MutationObserver(watch);
        observer.observe(document, { childList: true, subtree: true });
      });
    await page.goto(url);
    if (mobile) {
      const key = page.getByLabel('Workspace key', { exact: true });
      await key.waitFor();
      await shot('login');
      if (measure) view.loginMs = await page.evaluate(() => window.splashAt);
      await key.fill(token);
      await button('Sign in').click();
    }
    await message.waitFor();
    await shot('welcome');
    if (measure) {
      await page.waitForFunction(() => window.readyAt > 0);
      view.firstMs = await page.evaluate(() => window.readyAt);
      if (mobile)
        await page.waitForFunction(() => navigator.serviceWorker.controller?.state === 'activated');
      // Keep a reload from tearing down a still-loading font or worker.
      await page.evaluate(async () => {
        await document.fonts.ready;
        await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
      });
      await page.reload();
      await message.waitFor();
      await page.waitForFunction(() => window.readyAt > 0);
      view.warmMs = await page.evaluate(() => window.readyAt);
    }
    if (mobile) await button('Open conversations').click();
    else await page.getByRole('tab', { name: /^History/ }).click();
    const target = page.locator('.conversation-item', { hasText: 'Long performance chat' });
    await target.waitFor();
    await shot('sidebar');
    if (measure)
      await target.evaluate((el) =>
        el.addEventListener(
          'click',
          () => {
            const begin = performance.now();
            const painted = () => {
              if (document.querySelectorAll('[data-testid=message]').length === 34)
                requestAnimationFrame(() => (window.chatMs = performance.now() - begin));
              else requestAnimationFrame(painted);
            };
            requestAnimationFrame(painted);
          },
          { capture: true, once: true },
        ),
      );
    await target.click();
    await page.waitForFunction(
      () => document.querySelectorAll('[data-testid=message]').length === 34,
    );
    await shot('chat');
    if (measure) {
      await page.waitForFunction(() => window.chatMs > 0);
      view.switchMs = await page.evaluate(() => window.chatMs);
      await page.waitForTimeout(700);
      const session = engine === 'chromium' ? await context.newCDPSession(page) : null;
      if (session) {
        await session.send('Performance.enable');
        await session.send('HeapProfiler.collectGarbage');
        view.jsHeap = (await session.send('Runtime.getHeapUsage')).usedSize;
        const sample = async () =>
          Object.fromEntries(
            (await session.send('Performance.getMetrics')).metrics.map((m) => [m.name, m.value]),
          );
        const begin = await sample();
        await page.waitForTimeout(3500);
        const end = await sample();
        view.idleMainMsPerSec =
          ((end.TaskDuration - begin.TaskDuration) * 1000) / (end.Timestamp - begin.Timestamp);
      }
      await message.click();
      await page.evaluate(() => {
        window.keystrokes = [];
        document.addEventListener(
          'input',
          () => {
            const at = performance.now();
            requestAnimationFrame(() =>
              requestAnimationFrame(() => window.keystrokes.push(performance.now() - at)),
            );
          },
          true,
        );
      });
      await page.keyboard.type('Round trip test', { delay: 45 });
      await page.waitForTimeout(300);
      view.inputToSecondFrameMs = await page.evaluate(() => window.keystrokes);
      assert(view.inputToSecondFrameMs.length > 0);
      if (!mobile) {
        await page.mouse.move(720, 330);
        await page.evaluate(() => {
          window.framesObserved = [];
          let last = performance.now();
          const record = () => {
            const at = performance.now();
            window.framesObserved.push(at - last);
            last = at;
            window.raf = requestAnimationFrame(record);
          };
          window.raf = requestAnimationFrame(record);
        });
        for (let i = 0; i < 24; i++) {
          await page.mouse.wheel(0, -170);
          await page.waitForTimeout(22);
        }
        view.scrollingFrameGapsMs = await page.evaluate(() => {
          cancelAnimationFrame(window.raf);
          return window.framesObserved;
        });
      }
      assert.deepEqual(failures, []);
      results.push(view);
      writeFileSync(join(out, 'samples.json'), JSON.stringify(results, null, 2));
      console.log(prefix, index, 'ok');
    } else {
      const last = page.getByTestId('message').last();
      await last.locator('summary[aria-label="Work history"]').click();
      await last.locator('.activity-group').first().waitFor({ state: 'attached' });
      await shot('history');
      if (mobile) {
        await message.click();
        await page.keyboard.type('Keep this draft');
        await page.setViewportSize({ width: 390, height: 500 });
        await shot('keyboard');
      } else {
        await button('Settings').click();
        await page.getByRole('heading', { name: 'Appearance' }).waitFor();
        await shot('appearance');
        await button('Connections').click();
        await shot('connections');
      }
    }
    assert.deepEqual(failures, []);
  } catch (e) {
    await shot('failure').catch(() => {});
    throw e;
  } finally {
    await context.close();
    server.closeAllConnections();
    await new Promise((resolve) => server.close(resolve));
  }
}
for (const [engine, mobile] of [
  [chromium, false],
  [chromium, true],
  [webkit, true],
]) {
  const browser = mobile ? await launch(engine) : await engine.launch();
  try {
    for (let i = 0; i < (measure ? 3 : 1); i++) await reference(browser, mobile, i);
  } finally {
    await browser.close();
  }
}
console.log('Reference journeys passed with', size, 'bytes');
