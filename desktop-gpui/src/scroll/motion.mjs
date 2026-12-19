// Functional motion assertions. No timing measurements. All pixels come from
// the actual rendered glyph inside the synthetic browser, with the same grip
// and pointer moving off before release, as in tests/motion.spec.ts.
import assert from 'node:assert/strict';

async function glyphRadius(page, box) {
  const [x, y, w, h] = box;
  const clip = { x: x + w / 2 - 12, y: y + h / 2 - 7, width: 24, height: 14 };
  const png = await page.screenshot({ clip });
  return page.evaluate(async (data) => {
    const image = new Image();
    image.src = 'data:image/png;base64,' + data;
    await image.decode();
    const canvas = document.createElement('canvas');
    const { width, height } = image;
    canvas.width = width;
    canvas.height = height;
    const brush = canvas.getContext('2d');
    brush.drawImage(image, 0, 0);
    const rgba = brush.getImageData(0, 0, width, height).data;
    let n = 0,
      s = 0,
      s2 = 0;
    for (let i = 0; i < rgba.length; i += 4) {
      const v = Math.max(0, rgba[i + 1] - rgba[1] - 2),
        x = (i / 4) % width;
      n += v;
      s += x * v;
      s2 += x * x * v;
    }
    return n ? Math.sqrt(s2 / n - (s / n) ** 2) : 0;
  }, png.toString('base64'));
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
