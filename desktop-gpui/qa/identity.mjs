// Compare the painted type in two clean Viewer profiles. Sampling the
// composite image catches differences in both shaping and GPU rendering.
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';

const { PNG } = createRequire(import.meta.url)('playwright-core/lib/utilsBundle');

export function ink(png, left, top, right, bottom, threshold) {
  let x0 = right,
    x1 = -1,
    y0 = bottom,
    y1 = -1;
  for (let y = top; y < bottom; y++) {
    for (let x = left; x < right; x++) {
      const at = (y * png.width + x) * 4;
      const luminance = (png.data[at] + png.data[at + 1] + png.data[at + 2]) / 3;
      if (luminance <= threshold) continue;
      x0 = Math.min(x0, x);
      y0 = Math.min(y0, y);
      x1 = Math.max(x1, x);
      y1 = Math.max(y1, y);
    }
  }
  if (x0 > x1 || y0 > y1) return;
  return { x: x0, y: y0, w: x1 - x0 + 1, h: y1 - y0 + 1 };
}

function heading(png, left, right) {
  // The first line with a broad light span in the welcome is the heading.
  // Its absolute height depends on the available space above the composer.
  let start = 0;
  for (let y = 183; y < Math.floor(png.height * 0.69); y++) {
    const row = ink(png, left, y, right, y + 1, 155);
    if (row) {
      if (!start) start = y;
    } else if (start) {
      const area = ink(png, left, start, right, y, 155);
      if (area.w > 155 && area.h >= 14) return area;
      start = 0;
    }
  }
}

export function identityCheck(dir, tag, width, gpui) {
  const result = {};
  const phone = width === 390;
  const shot = async (page, stage) => {
    await page.evaluate(() => document.fonts.ready);
    await pause(425);
    return PNG.sync.read(
      await page.screenshot({ path: join(dir, tag + '-' + stage + '.png'), scale: 'css' }),
    );
  };
  function sidebar(png) {
    result.mark = ink(png, 12, 10, 37, 43, 80);
    result.wordmark = ink(png, 40, 11, 133, 44, 90);
    // The wide fixture is still an emulated touch device. GPUI keeps
    // the 44px hit targets there. Compare the text within its own field.
    const top = phone || gpui ? 117 : 104;
    result.search = ink(png, 41, top, 203, top + 31, 55);
  }
  return {
    result,
    async welcome(page) {
      if (!phone && width !== 1180) return;
      await page
        .getByRole('heading', { name: 'What’s on your mind?', exact: true })
        .first()
        .waitFor();
      if (gpui) await page.waitForFunction(() => window.studioFrame.entrances.welcome === 1);
      const png = await shot(page, 'welcome');
      result.title = phone ? ink(png, 44, 9, 328, 42, 95) : ink(png, 235, 4, 560, 42, 95);
      result.heading = heading(png, phone ? 30 : 360, phone ? width - 30 : width - 90);
      if (!phone) {
        sidebar(png);
        if (gpui) {
          const [, y, , h] = await page.evaluate(() => window.studioFrame.controls['nav-search']);
          // The absolute probe reports the area inside the single-pixel border.
          result.searchBox = { y: y - 1, h: h + 2 };
        } else {
          const { y, height } = await page.locator('.sidebar .search').boundingBox();
          result.searchBox = { y, h: height };
        }
      }
    },
    async drawer(page) {
      if (phone) sidebar(await shot(page, 'sidebar'));
    },
  };
}

export function verifyIdentity(baseline, candidate, width) {
  if (width !== 390 && width !== 1180) return;
  const near = (a, b, delta, key) =>
    assert(Math.abs(a - b) <= delta, key + ' measured ' + b + 'px versus ' + a + 'px');
  for (const key of ['mark', 'wordmark', 'title', 'heading', 'search']) {
    const a = baseline[key];
    const b = candidate[key];
    assert(a && b, 'Visible ' + key);
    near(a.x, b.x, key === 'heading' ? 6 : 2, key + ' left');
    if (key === 'search' && width === 1180) {
      assert.equal(baseline.searchBox.h, 32);
      assert.equal(candidate.searchBox.h, 44);
      near(
        baseline.searchBox.y + 7,
        candidate.searchBox.y,
        0.5,
        'Seven extra pixels for touch tabs',
      );
      const middle = (box) => box.y + box.h / 2;
      near(
        a.y - middle(baseline.searchBox),
        b.y - middle(candidate.searchBox),
        1,
        'Field text baseline',
      );
    } else {
      near(a.y, b.y, key === 'heading' ? 8 : 2, key + ' top');
    }
    near(a.w, b.w, key === 'heading' || key === 'search' ? 5 : 3, key + ' width');
    near(a.h, b.h, 2, key + ' height');
  }
}
