import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';

const { PNG } = createRequire(import.meta.url)('playwright-core/lib/utilsBundle');

export function modelPixels(png) {
  const { width, height, data } = PNG.sync.read(png);
  let sum = 0;
  let red = 0,
    blue = 0,
    bright = 0;
  // Exclude the toolbar, footer, carousel buttons and the edge of the modal.
  for (let y = Math.floor(height * 0.3); y < height * 0.7; y++) {
    for (let x = Math.floor(width * 0.27); x < width * 0.73; x++) {
      const i = 4 * (y * width + x);
      const r = data[i],
        g = data[i + 1],
        b = data[i + 2];
      if (r > 85 && r - b > 40 && r - g > 20) red++;
      if (b > 85 && b - r > 40 && b - g > 20) blue++;
      if (Math.min(r, g, b) > 75) {
        bright++;
        sum += x;
      }
    }
  }
  return { width, height, red, blue, bright, center: bright ? sum / bright : 0 };
}

// An initialized canvas can still be completely blank. Check the presented
// pixels, whether they came from WebGL or the host-rendered turntable.
export async function checkRenderedModel(driver, stage, textured = false) {
  const { page, out, shot, name } = driver;
  const start = Date.now();
  for (;;) {
    await shot(stage);
    const file = (page ? name + '-' : '') + stage + '.png';
    const pixels = modelPixels(readFileSync(join(out, file)));
    const { red, blue, bright, width, height } = pixels;
    const minimum = Math.round(width * height * 0.003);
    const drawn = textured ? red > minimum && blue > minimum : bright > minimum * 2;
    if (drawn || Date.now() - start > 45000) {
      console.log(name, stage, pixels);
      assert(
        drawn,
        'Expected ' +
          (textured ? 'both colors of the embedded texture' : 'a visible mesh') +
          ' in ' +
          stage,
      );
      return;
    }
    await pause(220);
  }
}
