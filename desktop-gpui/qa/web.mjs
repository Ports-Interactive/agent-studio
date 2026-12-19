// Run after web/build.mjs. Use a distinct origin per browser so no installed
// app, older service worker, browser profile or conversation can affect the run.
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium, webkit } from 'playwright';
import { launch, phone } from './phone.mjs';
import { listen } from '../web/serve.mjs';

const root = fileURLToPath(new URL('../../artifacts/gpui/', import.meta.url));
mkdirSync(root, { recursive: true });
const dir = mkdtempSync(join(root, 'web-'));
const turns = JSON.parse(readFileSync(new URL('../assets/snapshot.json', import.meta.url))).length;
console.log('Screenshots', dir);

for (const engine of [chromium, webkit]) {
  const name = engine.name();
  const server = await listen();
  const closeServer = async () => {
    if (!server.listening) return;
    server.closeAllConnections();
    await new Promise((resolve) => server.close(resolve));
  };
  const url = 'http://127.0.0.1:' + server.address().port + '/?qa=1&demo=1';
  const browser = await launch(engine);
  const ctx = await browser.newContext(phone);
  const page = await ctx.newPage();
  const errors = [];
  page.on('pageerror', (error) => errors.push(String(error)));
  page.on('console', (msg) => {
    if (msg.type() === 'error') errors.push(msg.text());
  });
  const client = engine === chromium ? await ctx.newCDPSession(page) : null;
  // Keep both offline launch widths. Every browser must also present
  // live resizes with the same canvas, online and offline.
  const narrowLaunch = engine === webkit && process.platform === 'win32';
  const resize = async (width, height) => {
    await page.setViewportSize({ width, height });
    await page.waitForFunction(
      ([w, h]) => {
        const surfaces = document.querySelectorAll('canvas');
        const canvas = surfaces[0];
        return (
          surfaces.length === 1 &&
          canvas === window.originalSurface &&
          canvas.width === w * devicePixelRatio &&
          canvas.height === h * devicePixelRatio &&
          canvas.clientWidth === w &&
          canvas.clientHeight === h
        );
      },
      [width, height],
    );
  };
  const trackCanvas = () =>
    page.evaluate(() => {
      window.originalSurface = document.querySelector('canvas');
    });
  const tap = (x, y) => page.touchscreen.tap(x, y);
  const shot = async (stage) => {
    await page.evaluate(
      () =>
        new Promise((resolve) =>
          requestAnimationFrame(() => requestAnimationFrame(() => resolve())),
        ),
    );
    const screenshot = await page.screenshot({
      path: join(dir, name + '-' + stage + '.png'),
      scale: 'css',
    });
    // GPUI may receive input even when a lost presentation surface is blank.
    // Check the actual composited image, independently of the Rust counters.
    const painted = await page.evaluate(async (png) => {
      const image = new Image();
      image.src = 'data:image/png;base64,' + png;
      await image.decode();
      const node = document.createElement('canvas');
      node.width = image.width;
      node.height = image.height;
      const paint = node.getContext('2d');
      paint.drawImage(image, 0, 0);
      const { data } = paint.getImageData(0, 0, image.width, image.height);
      for (let i = 0; i < data.length; i += 4) {
        if (data[i] > 120 && data[i + 1] > 120 && data[i + 2] > 120) return true;
      }
      return false;
    }, screenshot.toString('base64'));
    assert(painted, name + ' ' + stage + ' has no visible text or icons');
  };
  const state = () => page.evaluate(() => window.studioFrame);
  const expectFrame = async (expected) => {
    await page.waitForFunction(
      (expected) =>
        window.studioFrame &&
        Object.entries(expected).every(([key, value]) => window.studioFrame[key] === value),
      expected,
    );
    return state();
  };

  try {
    if (client)
      await ctx.grantPermissions(['clipboard-read', 'clipboard-write'], {
        origin: new URL(url).origin,
      });
    await page.goto(url);
    await expectFrame({ items: 1, chat: 0 });
    await page.waitForFunction(() => navigator.serviceWorker?.controller?.state === 'activated');
    assert.equal(await page.evaluate(() => document.querySelector('canvas').width), 780);
    if (client)
      assert.deepEqual(
        (await client.send('Page.getInstallabilityErrors')).installabilityErrors,
        [],
      );
    await trackCanvas();
    await shot('start');

    await tap(162, 568);
    await expectFrame({ chart: true });
    await page.frameLocator('#chart').getByText('Files', { exact: true }).first().click();
    await shot('chart');
    await tap(359, 70);
    await expectFrame({ chart: false });
    await tap(24, 24);
    await expectFrame({ drawer: true });
    await tap(110, 464);
    const end = await expectFrame({ items: turns, tail: true, drawer: false });
    assert(end.max > 0 && end.offset === end.max);
    await shot('long');
    // Width changes invalidate the estimates. Return to the original size
    // before exercising touch, and verify it recovers the original range.
    await resize(340, 844);
    await page.waitForFunction(
      (old) => window.studioFrame.max > 0 && window.studioFrame.max !== old,
      end.max,
    );
    await shot('narrow');
    await resize(390, 844);
    await expectFrame({ max: end.max, offset: end.max, tail: true });
    if (client) {
      const touch = (type, y) =>
        client.send('Input.dispatchTouchEvent', { type, touchPoints: y ? [{ x: 170, y }] : [] });
      await touch('touchStart', 195);
      for (let y = 215; y < 555; y += 34) await touch('touchMove', y);
      await touch('touchEnd');
      const moved = await expectFrame({ tail: false });
      assert(moved.offset < end.offset && moved.offset > 0);
      assert.equal(moved.max, end.max);
      // A tap during inertial touch scrolling stops the fling. Wait until
      // successive frames agree before asking the toolbar to navigate.
      await page.waitForFunction(() => {
        const current = window.studioFrame.offset;
        window.still = window.lastOffset === current ? window.still + 1 : 0;
        window.lastOffset = current;
        return window.still >= 5;
      });
    }
    await tap(327, 23);
    await expectFrame({ offset: 0, tail: false, max: end.max });
    await tap(195, 696);
    await expectFrame({ offset: end.max, max: end.max, tail: true });
    console.log(name, 'stable range', end.max, turns, 'turns');

    await tap(300, 795);
    await expectFrame({ popup: 'Effort' });
    await tap(107, 721);
    await expectFrame({ effort: 1 });
    await shot('reasoning');
    await tap(34, 242);
    await expectFrame({ popup: null });
    await tap(86, 750);
    await page.waitForFunction(() => document.activeElement?.getAttribute('inputmode') === 'text');
    const query = 'Find composer';
    await page.keyboard.type(query);
    await expectFrame({ draft: query.length });
    if (client) {
      await page.keyboard.press('Control+a');
      await page.keyboard.press('Control+c');
      await page.waitForFunction(
        async (expected) => (await navigator.clipboard.readText()) === expected,
        query,
      );
      await page.keyboard.press('End');
      await page.keyboard.press('Control+v');
      await expectFrame({ draft: query.length * 2 });
      await page.keyboard.press('Control+z');
      await expectFrame({ draft: query.length });
      await client.send('Page.setWebLifecycleState', { state: 'frozen' });
      await client.send('Page.setWebLifecycleState', { state: 'active' });
      await page.bringToFront();
      await expectFrame({ draft: query.length, items: turns });
    }
    await page.setViewportSize({ width: 390, height: 500 });
    await shot('short');
    await page.setViewportSize({ width: 390, height: 844 });
    await page.waitForFunction(() => visualViewport.height === 844);
    await shot('draft');
    await tap(342, 794);
    await expectFrame({ running: true, draft: 0, items: turns + 1 });
    await shot('stream');
    await expectFrame({ running: false });
    await tap(24, 24);
    await expectFrame({ drawer: true });
    await tap(192, 71);
    await expectFrame({ workflow: true, drawer: false });
    await shot('workflow');
    await tap(340, 80);
    await expectFrame({ workflow: false });
    const choosing = page.waitForEvent('filechooser');
    await tap(80, 795);
    const picker = await choosing;
    await picker.setFiles(fileURLToPath(new URL('../Sample conversation.json', import.meta.url)));
    await expectFrame({ items: 1, chat: 8 });
    await shot('transcript');
    console.log(name, 'chat controls passed');

    // Stop the actual server. Playwright WebKit's network emulation can
    // reject navigations before they reach the service worker.
    await closeServer();
    if (narrowLaunch) await page.setViewportSize({ width: 340, height: 844 });
    const response = await page.goto(url, { waitUntil: 'domcontentloaded' });
    assert.equal(response.status(), 200);
    await expectFrame({ items: 1, chat: 0 });
    await tap(24, 24);
    await expectFrame({ drawer: true });
    await shot('offline');
    await trackCanvas();
    await tap(110, 464);
    const offline = await expectFrame({ items: turns, tail: true, drawer: false });
    if (narrowLaunch) {
      assert(offline.max > 0 && offline.max !== end.max);
      await shot('offline-narrow');
    } else assert.equal(offline.max, end.max);
    await resize(844, 390);
    await expectFrame({ items: turns, tail: true });
    await shot('offline-landscape');
    await resize(390, 844);
    await expectFrame({ max: end.max, offset: end.max, tail: true });
    await shot('offline-portrait');
    await tap(327, 23);
    await expectFrame({ offset: 0, tail: false, max: end.max });
    await shot('offline-top');
    assert.deepEqual(errors, []);
    console.log(name, 'offline relaunch passed');
  } catch (error) {
    console.error(name, await state().catch(() => null), errors);
    await shot('failure').catch(() => {});
    throw error;
  } finally {
    await browser.close();
    await closeServer();
  }
}
