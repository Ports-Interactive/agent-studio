// This workaround is deliberately confined to an explicitly requested
// Windows Playwright diagnostic. The default test always checks unmodified
// presentation. A mirror run alone cannot verify browser compositing.
import assert from 'node:assert/strict';

async function mirror(page) {
  if (process.platform !== 'win32' || page.context().browser()?.browserType().name() !== 'webkit') {
    throw Error('This diagnostic is exclusive to Windows Playwright WebKit');
  }
  await page.evaluate(() => {
    const canvas = document.querySelector('canvas');
    const gl = canvas.getContext('webgl2');
    if (!gl && !canvas.getContext('bitmaprenderer'))
      throw Error('WebGL2 or bitmap renderer required for the resize diagnostic');
    const present = document.createElement('canvas');
    present.style.cssText =
      'position:absolute;top:0;left:0;pointer-events:none;width:100%;height:100%;';
    present.setAttribute('aria-hidden', 'true');
    canvas.insertAdjacentElement('afterend', present);
    const context = present.getContext('2d');
    const copy = (surface) => {
      if (present.width !== surface.width) present.width = surface.width;
      if (present.height !== surface.height) present.height = surface.height;
      context.drawImage(surface, 0, 0);
    };
    if (gl) {
      const blit = gl.blitFramebuffer.bind(gl);
      gl.blitFramebuffer = (...args) => {
        blit(...args);
        copy(canvas);
      };
    } else {
      // Snapshot the original detached GL surface before bitmap transfer.
      const capture = window.createImageBitmap.bind(window);
      window.createImageBitmap = (source, ...rest) => {
        if (source instanceof HTMLCanvasElement && !source.isConnected && source.getContext('webgl2'))
          copy(source);
        return capture(source, ...rest);
      };
    }
  });
  console.log(
    'Windows WebKit diagnostic mirror enabled. Rotation screenshots use a GPUI canvas copy.',
  );
}

export async function rotation({
  page,
  name,
  shot,
  until,
  tail,
  presentation,
  state,
  select,
  f,
  key,
  wheel,
  steady,
}) {
  const copied = name === 'webkit' && process.env.STUDIO_TEST_WEBKIT_MIRROR === '1';
  if (copied) await mirror(page);
  const portrait = page.viewportSize();
  for (const size of [{ width: portrait.height, height: portrait.width }, portrait]) {
    await page.setViewportSize(size);
    await until(
      (s) => s.width === size.width && s.height === size.height && tail(s),
      'Follow through rotation',
    );
    await page.waitForTimeout(220);
    assert(tail(await state()));
    const suffix = size.width === portrait.width ? 'portrait' : 'landscape';
    if (suffix === 'landscape') {
      const { controls, reader, messages } = await state();
      assert(controls.expand && !controls['composer-text'], 'Rested landscape editor');
      const [, top, , high] = reader.bounds;
      assert(high >= 145, 'Landscape transcript must remain readable');
      assert(
        reader.runs.some(
          ([ix, , y, , h]) =>
            ix === messages - 1 && Math.min(y + h, top + high) - Math.max(y, top) >= 12,
        ),
        'The latest reply must show actual prose above the footer',
      );
    }
    await presentation(page, shot, (copied ? 'diagnostic-copy-' : '') + 'reading-' + suffix);
  }
  // A paused reader can temporarily fit the whole chat after opening
  // a side panel or restoring a compact window. Returning must recover
  // the original line instead of engaging follow-tail during the clamp.
  await select(f.daily);
  await key('End');
  await until((s) => tail(s) && s.feed.max > 82, 'Scrollable daily transcript');
  await wheel(false, 1);
  await page.waitForTimeout(540);
  const before = await until(
    (s) => s.feed.position > 1 && !s.reader.following,
    'Pause above the end',
  );
  const tall = {
    width: 710,
    height: Math.max(1440, Math.ceil(before.feed.max) + portrait.height + 150),
  };
  await page.setViewportSize(tall);
  await until(
    (s) => s.width === tall.width && s.height === tall.height && s.feed.max < 2,
    'Temporary fit',
  );
  await page.waitForTimeout(180);
  assert(!(await state()).reader.following, 'Layout clamping must not re-enable tail');
  await page.setViewportSize(portrait);
  await until(
    (s) => s.width === portrait.width && s.height === portrait.height && s.feed.max > 82,
    'Resume portrait',
  );
  await steady(before, 'Paused reading position survives a temporary fit');
  assert(
    Math.abs((await state()).feed.position - before.feed.position) < 2,
    'Preserve exact reading offset',
  );
  assert.deepEqual(await page.evaluate(() => window.readingEvents), []);
}
