// Synthetic preferences on fresh loopback origins. The test reads only the
// settings it writes and uses an in-memory clipboard for theme export.
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium, webkit } from 'playwright';
import { launch, phone } from './phone.mjs';
import { listen } from '../web/serve.mjs';

const root = fileURLToPath(new URL('../../artifacts/gpui/', import.meta.url));
mkdirSync(root, { recursive: true });
const out = mkdtempSync(join(root, 'appearance-web-'));
console.log('Screenshots', out);
async function exercise(engine, mobile) {
  const name = engine.name() + (mobile ? '-phone' : '-desktop');
  const server = await listen();
  const base = 'http://127.0.0.1:' + server.address().port;
  const closeServer = async () => {
    if (!server.listening) return;
    server.closeAllConnections();
    await new Promise((resolve) => server.close(resolve));
  };
  const browser = await launch(engine);
  const context = await browser.newContext({
    ...(mobile ? phone : { viewport: { width: 1250, height: 840 }, deviceScaleFactor: 2 }),
    colorScheme: 'dark',
    reducedMotion: 'no-preference',
  });
  const page = await context.newPage();
  const errors = [];
  const faces = new Set();
  page.on('pageerror', (e) => errors.push(String(e)));
  page.on('console', (message) => {
    if (message.type() === 'error') errors.push(message.text());
  });
  page.on('response', (response) => {
    const url = new URL(response.url());
    if (url.pathname.startsWith('/font-') && response.ok())
      faces.add(url.pathname.split('/').pop());
  });
  await page.addInitScript(() => {
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: {
        async writeText(text) {
          window.themeExport = text;
        },
      },
    });
    window.readLook = () => ({
      mode: localStorage.getItem('agent-studio.theme'),
      prefs: JSON.parse(localStorage.getItem('agent-studio.appearance') || 'null'),
      opening: JSON.parse(localStorage.getItem('agent-studio.opening-looks') || 'null'),
      bg: document.querySelector('meta[name=theme-color]')?.content,
      base: document.documentElement.dataset.theme,
      popup: window.studioFrame?.popup,
    });
  });
  const paint = () =>
    page.evaluate(
      () =>
        new Promise((resolve) =>
          requestAnimationFrame(() => requestAnimationFrame(() => resolve())),
        ),
    );
  const click = async (x, y) => {
    if (mobile) await page.touchscreen.tap(x, y);
    else await page.mouse.click(x, y);
    await paint();
  };
  const key = async (k) => {
    await page.keyboard.press(k);
    await paint();
  };
  const shot = async (stage) => {
    // Storage and even two animation frames can precede the composited
    // change on WebKit. Check a blank header pixel on the actual capture.
    const expected = {
      graphite: '161618',
      light: 'ffffff',
      system: 'ffffff',
      restored: '000000',
      import: '1d2335',
      'offline-inter': 'ffffff',
    }[stage];
    const until = Date.now() + 30_000;
    let pixel;
    do {
      await paint();
      const png = await page.screenshot({
        path: join(out, name + '-' + stage + '.png'),
        scale: 'css',
      });
      if (!expected) return;
      const sample = await page.evaluate(async (bytes) => {
        const image = new Image();
        image.src = 'data:image/png;base64,' + bytes;
        await image.decode();
        const ctx = document.createElement('canvas').getContext('2d');
        const [x, y] = image.width === 390 ? [246, 20] : [835, 55];
        ctx.drawImage(image, x, y, 1, 1, 0, 0, 1, 1);
        const tone = [...ctx.getImageData(0, 0, 1, 1).data.slice(0, 3)]
          .map((n) => n.toString(16).padStart(2, '0'))
          .join('');
        ctx.drawImage(image, 326, 417, 1, 1, 0, 0, 1, 1);
        return { tone, buttonFill: [...ctx.getImageData(0, 0, 1, 1).data.slice(0, 3)] };
      }, png.toString('base64'));
      pixel = sample.tone;
      if (pixel === expected) {
        // After Ctrl+Enter the Import button takes focus again. Its label
        // must remain legible instead of sitting on an accent-colored fill.
        if (stage === 'import')
          assert(Math.max(...sample.buttonFill) < 100, 'Import theme focus obscures the label');
        return;
      }
    } while (Date.now() < until);
    assert.equal(pixel, expected, name + ' ' + stage + ' presentation');
  };
  const look = () => page.evaluate(() => window.readLook());
  const wait = async (want) => {
    await page.waitForFunction(want);
    return look();
  };
  const ready = async () =>
    wait(
      () =>
        window.studioFrame?.items === 1 &&
        navigator.serviceWorker?.controller?.state === 'activated',
    );
  const settings = async () => {
    await key('Control+,');
    await wait(() => window.readLook().popup === 'Settings');
  };
  try {
    await page.goto(base + '/?qa=1&demo=1');
    const initial = await ready();
    assert.equal(initial.bg, '#111113');
    assert.equal(initial.prefs, null);
    assert.equal(faces.size, 0, 'Optional fonts fetched before selection');
    await settings();
    await shot('graphite');
    if (mobile) {
      await click(150, 86);
      await wait(() => window.readLook().mode === 'light' && window.readLook().base === 'light');
      await shot('light');
      await click(245, 86);
      await wait(() => window.readLook().mode === 'system' && window.readLook().base === 'dark');
      await page.emulateMedia({ colorScheme: 'light', reducedMotion: 'reduce' });
      await wait(() => window.readLook().base === 'light');
      await shot('system');
      await click(57, 86);
      await wait(() => window.readLook().mode === 'dark' && window.readLook().base === 'dark');
      await click(192, 157);
      const chosen = await wait(() => window.readLook().prefs?.themes?.dark === 'black');
      assert.equal(chosen.bg, '#000000');
      await key('Escape');
      await page.reload();
      assert.equal((await ready()).bg, '#000000');
      await shot('restored');
    } else {
      await click(568, 160);
      let saved = await wait(() => window.readLook().prefs?.themes?.dark === 'midnight');
      assert.deepEqual(saved.prefs, { version: 1, themes: { dark: 'midnight' } });
      assert.equal(saved.bg, '#0e1320');
      assert.equal(saved.opening.dark[1], saved.bg);
      await click(335, 160);
      await wait(() => window.readLook().prefs === null);
      await click(316, 540);
      await key('ArrowRight');
      saved = await wait(() => window.readLook().prefs?.own?.length === 1);
      assert.equal(saved.prefs.own[0].from, 'graphite');
      assert.notEqual(saved.prefs.own[0].colors.accent, '#c4e88c');
      assert.equal(saved.prefs.themes.dark, saved.prefs.own[0].id);
      await shot('color');
      await key('Escape');
      assert.equal((await look()).popup, 'Settings');
      await click(563, 492);
      await page.waitForFunction(() => window.themeExport);
      const copied = JSON.parse(await page.evaluate(() => window.themeExport));
      assert.deepEqual(copied.colors, saved.prefs.own[0].colors);
      assert.equal(copied.id, undefined);
      assert.equal(copied.from, undefined);
      await click(598, 492);
      await key('Escape');
      assert.deepEqual((await look()).prefs, saved.prefs);
      await click(598, 492);
      await click(728, 492);
      await wait(() => window.readLook().prefs === null);
      await click(335, 423);
      await page.keyboard.insertText('{"not":"a theme"}');
      await paint();
      await key('Control+Enter');
      assert.equal((await look()).prefs, null);
      await shot('invalid-import');
      await key('Control+a');
      copied.name = 'Night Drive';
      copied.colors.background = '#181e31';
      await page.keyboard.insertText(JSON.stringify(copied));
      await paint();
      await key('Control+Enter');
      await wait(() => window.readLook().prefs?.own?.[0]?.name === 'Night Drive');
      assert.equal((await look()).bg, '#181e31');
      await shot('import');
      await click(598, 492);
      await click(728, 492);
      await wait(() => window.readLook().prefs === null);
      await click(420, 755);
      await page.keyboard.insertText('inter');
      await paint();
      await shot('font-search');
      await key('Enter');
      await wait(() => window.readLook().prefs?.fonts?.interface === 'Inter Variable');
      // A Promise returned from waitForFunction is itself truthy. Observe
      // the completed CacheStorage writes before checking network responses.
      const cached = await page.evaluate(async () => {
        const until = performance.now() + 30_000;
        let files;
        do {
          const key = (await caches.keys()).find((k) => k.startsWith('studio-fonts-'));
          files =
            key &&
            (await (await caches.open(key)).keys()).map((req) =>
              new URL(req.url).pathname.slice(1),
            );
          if (files?.length >= 3) break;
          await new Promise((resolve) => requestAnimationFrame(resolve));
        } while (performance.now() < until);
        return files;
      });
      assert.equal(cached.length, 3);
      assert.deepEqual([...faces].sort(), cached.sort());
      assert.equal(faces.size, 3);
      assert([...faces].every((name) => name.includes('-inter')));
      await shot('font-selected');
      // The same Enter must not reopen the picker after focus returns to
      // its trigger. One Escape should now dismiss Appearance itself.
      await key('Escape');
      await wait(() => window.readLook().popup === null);
      await settings();
      await click(599, 756);
      await wait(() => window.readLook().prefs?.sizes?.interface === 14);
      await shot('inter');
      await key('Escape');
      await wait(() => window.readLook().popup === null);
      const other = await context.newPage();
      await other.goto(base + '/icon-192.png');
      await other.evaluate(() => localStorage.setItem('agent-studio.theme', 'light'));
      await page.bringToFront();
      await wait(() => window.readLook().base === 'light');
      await other.close();
      // Like qa/web.mjs, remove the origin. On Windows, WebKit's simulated
      // offline mode rejects reloads before the service worker can respond.
      await closeServer();
      const response = await page.goto(base + '/?qa=1&demo=1', { waitUntil: 'domcontentloaded' });
      assert.equal(response.status(), 200);
      const restored = await ready();
      assert.equal(restored.base, 'light');
      assert.deepEqual(restored.prefs, {
        version: 1,
        fonts: { interface: 'Inter Variable' },
        sizes: { interface: 14 },
      });
      await shot('offline-inter');
    }
    assert.deepEqual(errors, []);
    console.log(name, 'appearance controls passed');
  } catch (error) {
    console.error(name, await look().catch(() => null), errors);
    await shot('failure').catch(() => {});
    throw error;
  } finally {
    await browser.close();
    await closeServer();
  }
}
await exercise(chromium, false);
await exercise(webkit, false);
await exercise(chromium, true);
await exercise(webkit, true);
