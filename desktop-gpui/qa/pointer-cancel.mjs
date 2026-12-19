// Unpaired test on the loopback Viewer. Never starts an installer.
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { chromium, webkit } from 'playwright';
import { sample } from './press-sample.mjs';
import { pwaFixture } from '../relay-client/tests/fixture.mjs';
import { launch, phone } from './phone.mjs';

const root = fileURLToPath(new URL('../../artifacts/gpui/', import.meta.url));
mkdirSync(root, { recursive: true });
const dir = mkdtempSync(join(root, 'cancel-'));
console.log(dir);

// Check for perpetual invalidation independently of how quickly the
// compositor presents. A background status update is not a continuous loop.
async function settled(page, label) {
  const idle = await page.evaluate(async () => {
    let frame = window.studioFrame;
    let writes = 0;
    Object.defineProperty(window, 'studioFrame', {
      configurable: true,
      get: () => frame,
      set(next) {
        writes++;
        frame = next;
      },
    });
    let gap = 0;
    try {
      for (let n = 0; n < 12; n++) {
        const last = writes;
        await new Promise((done) => requestAnimationFrame(done));
        gap = last === writes ? gap + 1 : 0;
        if (gap >= 3) return true;
      }
      return false;
    } finally {
      Object.defineProperty(window, 'studioFrame', {
        value: frame,
        configurable: true,
        writable: true,
      });
    }
  });
  assert(idle, label + ' should stop invalidating the window');
}

async function test(engine) {
  const browser = await launch(engine);
  const server = await pwaFixture();
  const name = engine.name();
  try {
    const context = await browser.newContext({ ...phone, reducedMotion: 'no-preference' });
    await context.addInitScript(() => {
      // The appearance belongs to the Viewer, never its isolated content frames.
      if (window.top !== window) return;
      localStorage.setItem(
        'agent-studio.appearance',
        JSON.stringify({ fonts: { interface: 'Inter Variable' }, sizes: { interface: 18 } }),
      );
    });
    const page = await context.newPage();
    const errors = [];
    page.on('pageerror', (e) => errors.push(e.message));
    await context.route(
      (url) => url.origin !== server.origin,
      (route) => route.abort(),
    );
    await page.addInitScript(() => {
      window.addEventListener(
        'beforeinstallprompt',
        (event) => {
          event.preventDefault();
          event.stopImmediatePropagation();
        },
        true,
      );
      window.addEventListener(
        'pointerdown',
        (event) => {
          const { pointerId, pointerType, clientX, clientY, target } = event;
          window.cancelCurrentPress = (type = 'pointercancel', other = false) =>
            target.dispatchEvent(
              new PointerEvent(type, {
                pointerId: pointerId + (other ? 1 : 0),
                buttons: 0,
                pointerType,
                isPrimary: true,
                clientX,
                clientY,
                bubbles: true,
              }),
            );
        },
        true,
      );
    });
    await page.goto(server.origin + '/?qa=1');
    await page.waitForFunction(() => {
      const s = window.studioFrame;
      const font = s?.appearance?.fonts[0];
      return (
        s &&
        !s.ready &&
        s.controls.install &&
        s.appearance.sizes[0] === 18 &&
        font?.changed &&
        font.ready &&
        font.resolved
      );
    });
    for (const reduced of [false, true]) {
      await page.emulateMedia({ reducedMotion: reduced ? 'reduce' : 'no-preference' });
      await page.waitForFunction(
        (reduce) => window.studioFrame?.appearance?.reduced === reduce,
        reduced,
      );
      const key = name + (reduced ? '-reduced-' : '-normal-');
      const button = page.getByRole('button', { name: 'Install app', exact: true });
      const bounds = await button.boundingBox();
      assert(bounds && bounds.width > 50 && bounds.height > 25);
      const x = bounds.x + bounds.width / 2;
      const y = bounds.y + bounds.height / 2;
      await page.mouse.move(x, y);
      await pause(240);
      const read = (state) => sample(page, bounds, join(dir, key + state + '.png'));
      const normal = await read('rest');
      assert(
        Math.abs(normal.width - bounds.width * 2) <= 2 && normal.ink > 50,
        'Text visible at 2x',
      );
      await page.mouse.down();
      await pause(320);
      const held = await read('held');
      assert.deepEqual(await button.boundingBox(), bounds, 'Press leaves hit target stationary');

      await settled(page, 'Held');
      if (reduced) assert.equal(held.ink, normal.ink, 'Reduced motion');
      else assert(Math.abs(held.ink / normal.ink - 0.97) < 0.018, 'Install held at 97%');

      // The browser never emits an up after a real pointercancel. Keep
      // the driver mouse physically down until we have checked the frame.
      await page.evaluate(() => window.cancelCurrentPress());
      await pause(320);
      const cancelled = await read('cancelled');
      assert.equal(
        cancelled.ink,
        normal.ink,
        'A cancelled press returns to rest without pointerup',
      );
      await settled(page, 'Cancelled');
      assert.deepEqual(await button.boundingBox(), bounds);
      const closed = async (cause = 'cancelled pointer') => {
        await pause(250);
        assert.equal(
          await page.evaluate(() => Boolean(window.studioFrame.controls['install-dialog'])),
          false,
          cause + ' must not activate Install app',
        );
      };
      await closed();
      await page.mouse.up();
      await closed();

      // Real drivers cannot take the OS cursor outside a headless
      // browser. Simulate independent capture loss and re-entry with
      // a released mouse. A different pointer must not cancel our press.
      for (const kind of ['lostpointercapture', 'pointermove']) {
        await page.mouse.down();
        await page.evaluate((type) => window.cancelCurrentPress(type, true), kind);
        await pause(320);
        assert.equal((await read(kind + '-other')).ink, held.ink, 'Ignore a different pointer');
        await page.evaluate((type) => window.cancelCurrentPress(type), kind);
        await pause(320);
        assert.equal((await read(kind + '-rest')).ink, normal.ink, 'Recover from ' + kind);
        await page.mouse.up();
        await closed();
      }

      if (name === 'chromium') {
        const cdp = await context.newCDPSession(page);
        await cdp.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [{ x, y }] });
        await cdp.send('Input.dispatchTouchEvent', { type: 'touchCancel', touchPoints: [] });
        await cdp.detach();
        await closed();
      }
      // A canvas can lose pointer capture without a pointercancel.
      // Any later up inside the canvas must not complete that old tap.
      const synthetic = async (pointerType, interruption) => {
        await page.evaluate(
          ({ x, y, pointerType, interruption }) => {
            const canvas = document.elementFromPoint(x, y);
            if (!(canvas instanceof HTMLCanvasElement))
              throw Error('Test must hit the GPUI canvas');
            for (const type of ['pointerdown', interruption, 'pointerup'].filter(Boolean)) {
              canvas.dispatchEvent(
                new PointerEvent(type, {
                  pointerType,
                  pointerId: 710,
                  view: window,
                  isPrimary: true,
                  bubbles: true,
                  cancelable: true,
                  composed: true,
                  clientX: x,
                  clientY: y,
                  buttons: type === 'pointerdown' ? 1 : 0,
                }),
              );
            }
          },
          { x, y, pointerType, interruption },
        );
      };
      for (const pointerType of ['touch', 'pen']) {
        for (const cause of ['pointercancel', 'lostpointercapture']) {
          await synthetic(pointerType, cause);
          await closed(pointerType + ' ' + cause);
        }
      }
      const cancelledTouch = await read('touch-cancelled');
      assert.equal(cancelledTouch.ink, normal.ink, 'Touch cancel never activates the button');

      // The lost pointer must not swallow the next actual tap.
      const closeActive = async () => {
        await page.waitForFunction(() => window.studioFrame?.controls?.['close-install']);
        const [a, b, w, h] = await page.evaluate(
          () => window.studioFrame.controls['close-install'],
        );
        await page.touchscreen.tap(a + w / 2, b + h / 2);
        await page.waitForFunction(
          () =>
            window.studioFrame?.controls?.install && !window.studioFrame.controls['close-install'],
        );
      };
      await page.touchscreen.tap(x, y);
      await closeActive();
      // Positive controls for the synthetic interruption paths. An
      // identical press without the interruption must actually activate.
      for (const pointerType of ['touch', 'pen']) {
        await synthetic(pointerType, null);
        await closeActive();
      }
      console.log(
        name,
        key,
        'rest, held, pointercancel and touchcancel',
        normal.ink,
        held.ink,
        cancelled.ink,
        cancelledTouch.ink,
      );
    }
    assert.deepEqual(errors, []);
  } finally {
    await browser.close();
    await server.close();
  }
}
for (const engine of [chromium, webkit]) {
  if (!process.env.STUDIO_TEST_WEB || process.env.STUDIO_TEST_WEB === engine.name())
    await test(engine);
}
