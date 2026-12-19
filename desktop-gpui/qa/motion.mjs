// A fresh unsigned Viewer. Exercise GPUI's real canvas and hardware pointer
// with a custom 18px interface font and 2x browser rasterization.
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { chromium, webkit } from 'playwright';
import { pwaFixture } from '../relay-client/tests/fixture.mjs';
import { launch, phone } from './phone.mjs';

const root = fileURLToPath(new URL('../../artifacts/gpui/', import.meta.url));
mkdirSync(root, { recursive: true });
const dir = mkdtempSync(join(root, 'motion-'));
console.log(dir);

async function sample(page, clip, path) {
  const png = await page.screenshot({ path, scale: 'device', clip });
  return page.evaluate(async (data) => {
    const img = new Image();
    img.src = 'data:image/png;base64,' + data;
    await img.decode();
    const canvas = document.createElement('canvas');
    canvas.width = img.width;
    canvas.height = img.height;
    const ctx = canvas.getContext('2d');
    ctx.drawImage(img, 0, 0);
    const { width, height } = canvas;
    const pixels = ctx.getImageData(0, 0, width, height).data;
    // The button has a leading icon. Sample only its lime text, away from
    // the outline and icon. A change to the button fill cannot pass.
    const columns = [];
    for (let x = 40; x < width; x++) {
      for (let y = 0; y < height; y++) {
        const i = (width * y + x) * 4;
        const green = pixels[i + 1];
        if (green > 135 && green - pixels[i + 2] > 28) {
          columns.push(x);
          break;
        }
      }
    }
    return { width, height, ink: columns.at(-1) - columns[0] + 1 };
  }, png.toString('base64'));
}

async function test(engine) {
  const browser = await launch(engine);
  const server = await pwaFixture();
  const name = engine.name();
  try {
    const context = await browser.newContext({ ...phone, reducedMotion: 'no-preference' });
    await context.addInitScript(() => {
      localStorage.setItem(
        'agent-studio.appearance',
        JSON.stringify({ fonts: { interface: 'Inter Variable' }, sizes: { interface: 18 } }),
      );
    });
    const page = await context.newPage();
    const errors = [];
    page.on('pageerror', (e) => errors.push(e.message));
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
      await page.mouse.move(4, 8);
      await page.mouse.up();
      await page.mouse.move(x, y);
      await pause(330);
      const released = await read('released');
      assert.deepEqual(await button.boundingBox(), bounds, 'Release leaves hit target stationary');
      const ratio = held.ink / normal.ink;
      console.log(
        name,
        key,
        '2x Inter, rest, held, released ink',
        normal.ink,
        held.ink,
        released.ink,
        'scale',
        ratio.toFixed(3),
      );
      assert.equal(released.ink, normal.ink, 'Press must release');
      if (reduced) assert.equal(held.ink, normal.ink, 'Reduced motion');
      else assert(Math.abs(ratio - 0.97) < 0.018, 'Text glyphs shrink to 97% while held');
    }
    assert.deepEqual(errors, []);
    console.log(name, 'pressed and resting text passed');
  } finally {
    await browser.close();
    await server.close();
  }
}
for (const engine of [chromium, webkit]) {
  if (!process.env.STUDIO_TEST_WEB || process.env.STUDIO_TEST_WEB === engine.name()) {
    await test(engine);
  }
}
