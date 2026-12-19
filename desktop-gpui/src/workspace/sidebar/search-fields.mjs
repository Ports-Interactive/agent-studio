// Use the real GPUI focus bridge on the isolated Windows desktop and paired
// Viewer. Keyboard actions address the active field, never the composer.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join } from 'node:path';

const { PNG } = createRequire(import.meta.url)('playwright-core/lib/utilsBundle');

async function visibleFocus({ page, out, shot }, rect, scale, width, height, mode) {
  const stage = 'sidebar-search-' + mode;
  await shot(stage);
  const image = PNG.sync.read(
    page ? await page.screenshot({ scale: 'css' }) : readFileSync(join(out, stage + '.png')),
  );
  // The native capture includes the invisible resize frame around the client.
  // Search has a three-pixel focus glow across the top edge on both targets.
  const ratio = page ? 1 : scale;
  const left = (image.width - width * ratio) / 2;
  const top = page ? 0 : image.height - height * ratio - left;
  const [x, y, w] = rect;
  const start = Math.round(left + (x + w / 4) * ratio);
  const end = Math.round(left + (x + (3 * w) / 4) * ratio);
  const row = Math.round(top + (y - 2) * ratio);
  let lime = 0;
  for (let i = start; i < end; ++i) {
    const p = 4 * (row * image.width + i);
    const r = image.data[p],
      g = image.data[p + 1],
      b = image.data[p + 2];
    if (g - r > 2 && g - b > 6 && g > 25) lime++;
  }
  assert(lime > (end - start) * 0.9, 'Visible ' + mode + ' focus glow at ' + row);
}

export async function searchFields(driver) {
  const { page, input, press, until, raw, focused } = driver;
  const type = async (value) => {
    if (page) await page.keyboard.insertText(value);
    else assert(await raw(value));
  };
  const key = (name, action) => (page ? page.keyboard.press(name) : input(action));
  if (page) await press('open-nav');
  let initial;
  for (const mode of ['conversations', 'screens', 'workflows']) {
    const name = 'Search ' + mode;
    const flow = mode === 'workflows';
    const field = flow ? 'flow-search' : 'nav-search';
    const clear = flow ? 'flow-clear-search' : 'clear-search';
    if (flow) await press('nav-workflow');
    if (mode === 'screens') await press('Screens');
    const ready = (s) =>
      s.controls[field] &&
      s.controls[field + '-icon'] &&
      !s.controls[clear] &&
      (!page || (s.drawer && s.navigation?.drawer?.progress === 1));
    const start = await until(ready, 'Show ' + name);
    const box = start.controls[field];
    initial ??= box;
    assert.deepEqual(box, initial, 'Same search row geometry in ' + mode);
    const query = async (text) => {
      await type(text);
      const active = await until((s) => s.controls[clear], 'Filter ' + mode);
      assert.deepEqual(active.controls[field], box);
      const [x, y, w, h] = active.controls[clear];
      // Probe::bounds uses an absolutely inset canvas inside the 1 px
      // stroke. The touch target fills the entire 44 px field including it.
      const border = 1;
      assert(
        x > box[0] &&
          x + w <= box[0] + box[2] &&
          y >= box[1] - border &&
          y + h <= box[1] + box[3] + border,
        'Clear fits inside ' + name + ' ' + JSON.stringify({ box, clear: [x, y, w, h] }),
      );
      assert.equal(w, h, 'Square clear control');
      if (page) {
        assert.equal(box[3] + 2 * border, 44, 'Exact touch label height');
        assert.equal(y, box[1] - border, 'Whole field touch alignment');
      }
      assert(w >= (page ? 44 : 24), 'Clear target size in ' + name);
      if (page)
        await page.waitForFunction((value) => document.activeElement?.value === value, text);
      return active;
    };
    const cleared = async () => {
      await until(ready, 'Clear ' + mode + ' and keep the field');
      await focused(name);
      if (page) await page.waitForFunction(() => document.activeElement?.value === '');
    };
    console.log('Shortcut', mode);
    await key('Control+k', 'navsearch');
    await focused(name);
    const active = await query('harbor');
    await visibleFocus(driver, box, active.scale, active.width, active.height, mode);
    await key('Tab', 'tab');
    await focused('Clear search');
    console.log('Keyboard clear', mode);
    await key('Enter', 'enter');
    await cleared();
    // Leave the editor before pressing the icon to prove the outer label
    // focuses it. The second query also proves it accepts text after Clear.
    await key('Tab', 'tab');
    if (page)
      await page.waitForFunction(
        (value) => document.activeElement?.getAttribute('aria-label') !== value,
        name,
      );
    console.log('Press icon', mode);
    await press(field + '-icon');
    await focused(name);
    const keyboard = async () => {
      if (page)
        await page.waitForFunction(
          () => document.activeElement?.getAttribute('inputmode') === 'text',
          null,
          { timeout: 7000 },
        );
    };
    await keyboard();
    await query('pier');
    console.log('Press clear', mode);
    await press(clear);
    await cleared();
    await keyboard();
    if (mode === 'conversations') {
      // An existing History draft is still selected. Its sibling is the
      // only search match. A simultaneous hidden Enter listener would
      // silently switch away from that draft while searching Screens.
      const { one, two, title, draft } = driver.fixture;
      await query(title);
      await until(
        (s) => s.navigation.history && s.controls[two] && !s.controls[one],
        'Keep the single matching History row',
      );
      await press('Screens');
      await until(
        (s) => s.screens.visible && s.screens.query === title.length && s.controls[clear],
        'Bring the History search into Screens',
      );
      if (!page) {
        const prior = (await driver.state()).window.reloads;
        await input('reload');
        await until(
          (s) =>
            s.window.reloads > prior &&
            s.screens.visible &&
            s.controls[clear] &&
            s.screens.query === title.length &&
            s.draft === draft,
          'Replace native editors without losing the screen query or the chat draft',
        );
      }
      await key('Control+k', 'navsearch');
      await focused('Search screens');
      await key('Enter', 'enter');
      await press('History');
      await until(
        (s) =>
          !s.screens.visible &&
          s.navigation.history &&
          s.controls[clear] &&
          s.controls[two] &&
          !s.controls[one] &&
          s.draft === draft &&
          (!page || s.drawer),
        'Only Screens handles Enter and History retains the shared search',
      );
      await press('Active');
      await until(
        (s) => !s.navigation.history && s.controls[clear],
        'Active inherits the same filter',
      );
      await press('Screens');
      await until(
        (s) => s.screens.visible && s.screens.query === title.length,
        'Screens restores the query after switching tabs',
      );
      await press(clear);
      await focused('Search screens');
      await until(
        (s) => !s.screens.query && !s.controls[clear],
        'Clear the shared query in Screens',
      );
      await press('History');
      await until(
        (s) => !s.controls[clear] && s.controls[one] && s.controls[two] && s.draft === draft,
        'Show both History rows after clearing in Screens',
      );
    }
  }
  await press('nav-agent');
  await until((s) => s.controls['nav-search'] && !s.controls['flow-search'], 'Return to chats');
  console.log('Three search fields, focus glow, pointer entry and keyboard/mouse clearing passed');
}
