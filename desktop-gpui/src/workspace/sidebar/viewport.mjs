// Isolated phone layout checks. Neither engine summons a real software
// keyboard. Feed the genuine GPUI viewport reader CSS cutout heights and
// VisualViewport events, then inspect the product's rendered bounds.
import assert from 'node:assert/strict';
import { fileURLToPath } from 'node:url';

async function cutouts(page, insets = {}) {
  const edges = await page.evaluate((sizes) => {
    const seen = [];
    for (const el of document.querySelectorAll('div')) {
      const key =
        el.dataset.testInset ||
        /safe-area-inset-(top|right|bottom|left)/.exec(el.style.height)?.[1];
      if (!key) continue;
      if (!el.dataset.testInset) {
        el.dataset.testInset = key;
        el.dataset.originalHeight = el.style.height;
      }
      el.style.height = key in sizes ? sizes[key] + 'px' : el.dataset.originalHeight;
      seen.push(key);
    }
    window.dispatchEvent(new Event('resize'));
    return seen.sort();
  }, insets);
  assert.deepEqual(edges, ['bottom', 'left', 'right', 'top']);
}

async function keyboard(page, height, offsetTop = 0) {
  await page.evaluate(
    ({ height, offsetTop }) => {
      const viewport = window.visualViewport;
      for (const [key, value] of Object.entries({ height, offsetTop })) {
        if (height) Object.defineProperty(viewport, key, { configurable: true, get: () => value });
        else delete viewport[key];
      }
      viewport.dispatchEvent(new Event('resize'));
      viewport.dispatchEvent(new Event('scroll'));
    },
    { height, offsetTop },
  );
}

function inside(state, keys, [left, top, right, bottom]) {
  for (const key of keys) {
    const box = state.controls[key];
    assert(box, 'Missing ' + key);
    const [x, y, w, h] = box;
    assert(
      w > 0 && h > 0 && x >= left - 1 && y >= top - 1 && x + w <= right + 1 && y + h <= bottom + 1,
      key + ' outside the safe viewport ' + [left, top, right, bottom] + ' at ' + box,
    );
  }
}

export async function mobileViewport({
  name,
  page,
  until,
  button,
  shot,
  drag,
  release,
  rest,
  expectDraft,
}) {
  const original = page.viewportSize();
  assert.deepEqual(original, { width: 390, height: 844 });
  const header = ['location-0', 'location-1', 'location-2', 'conversation-actions'];
  const toolbar = ['plan-mode', 'attach-image', 'templates', 'model', 'effort', 'submit'];
  const editor = ['composer-text', ...toolbar];
  const size = async (width, height) => {
    await page.setViewportSize({ width, height });
    await until((s) => s.width === width && s.height === height, 'Rotate canvas to ' + width);
  };
  const expand = async () => {
    const state = await until(
      (s) => s.controls.expand || s.controls['composer-text'],
      'Phone composer',
    );
    if (state.controls.expand) await button('expand');
    await until((s) => s.controls['composer-text'], 'Show edit field');
    await button('composer-text');
  };
  const frame = (s) => s.controls['chat-card'];
  try {
    await cutouts(page, { top: 47, bottom: 34 });
    const portrait = await until(
      (s) => frame(s)?.[1] === 95 && frame(s)[1] + frame(s)[3] === 810,
      'Portrait camera and home indicator',
    );
    inside(portrait, ['open-nav', ...header, 'submit'], [0, 47, 390, 810]);
    await expand();
    await keyboard(page, 466, 24);
    const raised = await until(
      (s) => s.controls['composer-text'] && frame(s)?.[1] + frame(s)?.[3] === 490,
      'Avoid the portrait visual keyboard once',
    );
    inside(raised, ['open-nav', ...header, ...editor], [0, 47, 390, 490]);
    assert(raised.reader.height > 90);
    await page.keyboard.insertText('Keyboard');
    await page.keyboard.press('Enter');
    await page.keyboard.insertText('draft');
    await until((s) => s.draft === 14 && s.messages === 34, 'Draft kept while keyboard raised');
    await expectDraft('Keyboard\ndraft');
    await shot('keyboard-portrait');
    await keyboard(page);
    const closed = await until(
      (s) => frame(s)?.[3] === 715 && s.draft === 14,
      'Restore height without losing the draft',
    );
    inside(closed, editor, [0, 47, 390, 810]);
    await cutouts(page, { left: 47, right: 47, bottom: 21 });
    await size(744, 390);
    const compact = await until(
      (s) =>
        s.controls['open-nav'] &&
        s.controls['composer-text'] &&
        s.draft === 14 &&
        frame(s)?.[0] === 47,
      '650 usable pixels keep the drawer',
    );
    inside(compact, ['open-nav', ...header, ...editor], [47, 0, 697, 369]);
    await shot('cutouts');
    await drag([53, 165], [289, 165]);
    await release();
    const opened = await rest(true);
    inside(
      opened,
      ['close-nav', 'nav-search', 'Active', 'History', 'connections', 'settings'],
      [47, 0, 367, 369],
    );
    assert.equal(opened.controls['phone-nav'][0], 47);
    await shot('cutout-drawer');
    await button('close-nav');
    await rest(false);
    await size(844, 390);
    await expand();
    await keyboard(page, 220);
    const landscape = await until(
      (s) => s.controls['composer-text'] && frame(s)?.[1] + frame(s)?.[3] === 220 && s.draft === 14,
      'Landscape keyboard with side cutouts',
    );
    inside(landscape, ['dismiss-keyboard', ...editor, 'usage-strip'], [47, 0, 797, 220]);
    assert(landscape.reader.height >= 16, 'One transcript line remains visible with the keyboard');
    assert(!landscape.controls['location-2'], 'Location row leaves space for the active editor');
    assert(!landscape.drawer && !landscape.navigation.drawer.compact);
    await shot('keyboard-landscape');
    const twoLines = landscape.controls['composer-text'][3];
    await keyboard(page, 185);
    const tall = await until(
      (s) =>
        s.draft === 14 &&
        s.controls['composer-text']?.[3] < twoLines &&
        frame(s)?.[1] + frame(s)?.[3] === 185,
      'Input scrolls instead of pushing controls under a taller keyboard',
    );
    inside(tall, ['dismiss-keyboard', ...editor, 'usage-strip'], [47, 0, 797, 185]);
    assert.equal(await page.locator('textarea').getAttribute('inputmode'), 'text');
    const choosing = page.waitForEvent('filechooser', { timeout: 8500 });
    const asset = fileURLToPath(new URL('../../../../static/icons/icon-192.png', import.meta.url));
    await button('attach-image');
    await (await choosing).setFiles([asset, asset]);
    const attached = await until(
      (s) => s.attachments === 2 && !s.uploads && s.controls['preview-1'],
      'Keep both local attachments in the draft',
    );
    await shot('keyboard-attachments');
    inside(attached, ['dismiss-keyboard', ...editor, 'usage-strip'], [47, 0, 797, 185]);
    await button('dismiss-keyboard');
    await page.waitForFunction(
      () => document.querySelector('textarea')?.getAttribute('inputmode') === 'none',
    );
    await keyboard(page);
    const restored = await until(
      (s) => s.draft === 14 && !s.controls['dismiss-keyboard'] && s.controls['location-2'],
      'Dismiss keyboard restores the location row and preserves the draft',
    );
    inside(restored, [...header, 'submit', 'preview-1', 'remove-1'], [47, 0, 797, 369]);
    await button('remove-1');
    await until((s) => s.attachments === 1 && s.draft === 14, 'Remove the second image');
    await button('remove-0');
    await until((s) => !s.attachments && s.draft === 14, 'Retain the text draft');
    await cutouts(page);
    await size(original.width, original.height);
    await expand();
    await page.keyboard.press('Control+a');
    await until(
      (s) => s.composition.caret[0] === 0 && s.composition.caret[1] === 14,
      'Select both lines',
    );
    await page.keyboard.press('Backspace');
    await until((s) => !s.draft && s.messages === 34, 'Remove the disposable draft');
    await expectDraft('');
    console.log(name, 'simulated cutouts, docked keyboard, rotation, text and edge swipe passed');
  } finally {
    await keyboard(page);
    await cutouts(page);
    await page.setViewportSize(original);
  }
}
