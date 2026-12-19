// Functional motion assertions. No timing measurements. All pixels come from
// the actual rendered glyph inside the synthetic browser, with the same grip
// and pointer moving off before release, as in tests/motion.spec.ts.
import assert from 'node:assert/strict';

import { createRequire } from 'node:module';
const { PNG } = createRequire(import.meta.url)('playwright-core/lib/utilsBundle');

async function glyphRadius(page, box) {
  const [x, y, w, h] = box;
  const viewport = page.viewportSize();
  // WebKit on Windows returns CSS-sized captures in phone emulation even with
  // a larger drawing buffer. Its screenshot clip uses another coordinate space.
  // Read actual presented pixels and calibrate against the current viewport.
  for (let attempt = 0; attempt < 20; attempt++) {
    const { width, height, data } = PNG.sync.read(await page.screenshot());
    const sx = width / viewport.width,
      sy = height / viewport.height;
    const x0 = Math.round((x + w / 2 - 12) * sx),
      y0 = Math.round((y + h / 2 - 7) * sy);
    const x1 = Math.round((x + w / 2 + 12) * sx),
      y1 = Math.round((y + h / 2 + 7) * sy);
    assert(x0 >= 0 && x1 <= width && y0 >= 0 && y1 <= height, 'Visible grip');
    const green = (i, j) => data[4 * (j * width + i) + 1];
    const bg = green(x0, y0);
    let n = 0,
      s = 0,
      s2 = 0;
    for (let j = y0; j < y1; j++) {
      for (let i = x0; i < x1; i++) {
        const v = Math.max(0, green(i, j) - bg - 2),
          dx = (i - x0) / sx;
        n += v;
        s += dx * v;
        s2 += dx * dx * v;
      }
    }
    if (n) return Math.sqrt(s2 / n - (s / n) ** 2);
    await page.waitForTimeout(280);
  }
  return 0;
}

export async function exerciseMotion({ page, until, shot, tail, send }) {
  async function checkGlyph(reduced) {
    const before = await until(
      (s) => s.controls['conversation-actions'] && s.reader.motion === !reduced,
      'Observe reduced-motion preference',
    );
    const box = before.controls['conversation-actions'];
    const [x, y, w, h] = box;
    await page.mouse.move(x + w / 2, y + h / 2);
    await page.waitForTimeout(240);
    const atRest = await glyphRadius(page, box);
    assert(atRest > 0, 'Visible ellipsis');
    try {
      await page.mouse.down();
      await page.waitForTimeout(230);
      const held = await glyphRadius(page, box);
      await shot(reduced ? 'reading-pressed-still' : 'reading-pressed');
      const after = await until((s) => s.controls['conversation-actions'], 'Continued toolbar');
      assert.deepEqual(
        after.controls['conversation-actions'],
        box,
        'Unchanged tap target while pressed',
      );
      const ratio = held / atRest;
      console.log('Ellipsis', JSON.stringify({ box, reduced, atRest, held, ratio }));
      assert(
        reduced ? Math.abs(ratio - 1) < 0.024 : ratio > 0.86 && ratio < 0.99,
        'Expected ' + (reduced ? 'steady' : 'pressed') + ' ellipsis, actual ratio ' + ratio,
      );
    } finally {
      await page.mouse.move(40, page.viewportSize().height / 2);
      await page.mouse.up();
    }
    await page.waitForTimeout(245);
    assert(
      Math.abs((await glyphRadius(page, box)) / atRest - 1) < 0.024,
      'Recover the unpressed glyph',
    );
  }
  async function sendAndObserve(reduced) {
    const s = await until(tail, 'Reading the end before send');
    await page.evaluate(() => {
      let active = true,
        glide = false;
      const observe = () => {
        glide ||= Boolean(window.studioFrame?.reader?.glide);
        if (active) requestAnimationFrame(observe);
      };
      observe();
      window.endReadingObservation = () => {
        active = false;
        return glide;
      };
    });
    let moved;
    try {
      await send(reduced ? 'Restore the river record.' : 'Continue from here.');
      await until(
        (f) => f.messages === s.messages + 2 && f.outcome === 'complete' && !f.saving && tail(f),
        'Follow sent reply',
        24000,
      );
    } finally {
      moved = await page.evaluate(() => window.endReadingObservation());
    }
    assert.equal(moved, !reduced, 'Send glide respects reduced motion');
  }

  await page.emulateMedia({ reducedMotion: 'no-preference' });
  await checkGlyph(false);
  await sendAndObserve(false);
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await checkGlyph(true);
  await sendAndObserve(true);
  await page.emulateMedia({ reducedMotion: 'no-preference' });
  await until((s) => s.reader?.motion, 'Restore motion preference');
}
