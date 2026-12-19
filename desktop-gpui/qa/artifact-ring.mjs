import { createRequire } from 'node:module';
import { expect } from '@playwright/test';

const { PNG } = createRequire(import.meta.url)('playwright-core/lib/utilsBundle');

// In the dark fixture an inset lime shadow should be painted along all
// four edges. Check the canvas pixels, not just semantic DOM focus.
export async function keyboardRing(page, control, name, visible = true) {
  const coverage = async () => {
    const clip = await control.boundingBox();
    const { width, height, data } = PNG.sync.read(await page.screenshot({ clip, scale: 'css' }));
    function edge(length, pixel) {
      let covered = 0;
      for (let i = 0; i < length; i++) {
        for (let j = 0; j < 3; j++) {
          const p = pixel(i, j) * 4;
          const red = data[p],
            green = data[p + 1],
            blue = data[p + 2];
          if (green > 90 && green - blue > 35 && red - blue > 15) {
            covered++;
            break;
          }
        }
      }
      return covered / length;
    }
    return Math.min(
      edge(width, (i, j) => j * width + i),
      edge(width, (i, j) => (height - j - 1) * width + i),
      edge(height, (i, j) => i * width + j),
      edge(height, (i, j) => (i + 1) * width - j - 1),
    );
  };
  if (visible) {
    await expect
      .poll(coverage, { message: 'A visible keyboard focus ring on ' + name })
      .toBeGreaterThan(0.34);
  } else {
    await expect
      .poll(coverage, { message: 'Touch must leave ' + name + ' without a keyboard ring' })
      .toBeLessThan(0.1);
  }
}
