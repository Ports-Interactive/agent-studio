// Optional 1.x check for --device-preferences --palette-reference.
// Use production Svelte output in a fresh, independent loopback fixture.
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { setTimeout as pause } from 'node:timers/promises';
import { publicFiles, servePublic } from '../../relay/web.ts';
import { largeWorkspace, installation } from '../../tests/large-workspace.ts';
import { fixture, testDevice } from '../relay-client/tests/fixture.mjs';
import { prepareAppearance } from './appearance-product.mjs';
import { phone } from './phone.mjs';

import { scroller } from './scroll.mjs';

const { PNG } = createRequire(import.meta.url)('playwright-core/lib/utilsBundle');
const reference = publicFiles(fileURLToPath(new URL('../../build', import.meta.url)));
assert(reference.has('/service-worker.js'), 'Build the 1.x reference first');

function codeBounds(image, maxY) {
  const { width, data } = image;
  // The restored Graphite copy changes Accent only. Locate the code block by
  // its own fill so this poll can't accept stale controls over an empty card.
  const isCode = (i) => [12, 12, 14].every((c, n) => Math.abs(data[i + n] - c) <= 2);
  const runs = [];
  let run;
  for (let y = 49; y < maxY; y++) {
    let count = 0,
      left = width,
      right = 0;
    for (let x = 35; x < width - 35; x++) {
      if (!isCode((y * width + x) * 4)) continue;
      count++;
      left = Math.min(x, left);
      right = Math.max(x, right);
    }
    if (count > (width - 110) * 0.22) {
      if (!run || run.bottom < y - 4) {
        run = { left, right, top: y, bottom: y };
        runs.push(run);
      }
      run.bottom = y;
      run.left = Math.min(left, run.left);
      run.right = Math.max(right, run.right);
    }
  }
  return runs.sort((a, b) => b.bottom - b.top - (a.bottom - a.top))[0];
}

async function preview(page, image, anchor, label) {
  const block = codeBounds(image, Math.floor(anchor.y - 10));
  assert(block, label + ' code block fill');
  const { left, right, top, bottom } = block;
  // The same bounded three-line draft is used as 1.x, with no soft wrapping,
  // a static Copy caption on touch, and a single line of tabular file counts.
  assert(
    Math.abs(left - 53) <= 2 && Math.abs(image.width - 54 - right) <= 2,
    label + ' code side insets ' + JSON.stringify(block),
  );
  assert(
    Math.abs(bottom - top + 1 - 115) <= 6,
    label + ' three unwrapped lines ' + JSON.stringify(block),
  );
  let copy = 0,
    color = 0;
  for (let y = top + 1; y < bottom; y++) {
    for (let x = left + 2; x < right - 2; x++) {
      const offset = (y * image.width + x) * 4;
      const r = image.data[offset],
        g = image.data[offset + 1],
        b = image.data[offset + 2];
      const bright = Math.max(r, g, b),
        chroma = bright - Math.min(r, g, b);
      if (y < top + 35 && x > right - 66 && bright > 85 && chroma < 30) copy++;
      if (y >= top + 35 && bright > 100 && chroma > 36) color++;
    }
  }
  assert(copy > 45, label + ' static Copy caption ' + copy);
  assert(color > 80, label + ' TypeScript highlighting ' + color);
  assert.equal(
    await page.getByRole('button', { name: 'Copy', exact: true }).count(),
    0,
    label + ' no clipboard control in sample',
  );
  assert.equal(
    await page.getByRole('link', { name: 'the notes', exact: true }).count(),
    0,
    label + ' no navigable sample links',
  );
  await page.touchscreen.tap(right - 23, top + 18);
  await pause(120);
  assert.equal(
    await page.evaluate(() => window.exportedTheme),
    undefined,
    label + ' inert code surface',
  );
  console.log(
    label,
    'three-line inert sample',
    JSON.stringify(block),
    'Copy ink',
    copy,
    'syntax',
    color,
  );
}

async function typography(page, image, accent, gpui, stem) {
  const fields = await page.evaluate((gpui) => {
    if (gpui) {
      const controls = window.studioFrame.controls;
      if (controls['mobile-new']) throw Error('Unexpected mobile new chat in Settings');
      return ['Interface', 'Chat', 'Code'].map((role, index) => ({
        name: role,
        selector: controls['look-font-' + index],
        input: controls['look-' + role + '-1'],
      }));
    }
    const rect = (item) => {
      const b = item.getBoundingClientRect();
      return [b.x, b.y, b.width, b.height];
    };
    return [...document.querySelectorAll('.font-row')].map((row) => ({
      name: row.querySelector('.row-name').textContent.trim(),
      selector: rect(row.querySelector('.picker-trigger')),
      input: rect(row.querySelector('.stepper input')),
    }));
  }, gpui);
  assert.deepEqual(
    fields.map((f) => f.name),
    ['Interface', 'Chat', 'Code'],
  );
  const pixel = (x, y) => {
    const i = (Math.round(y) * image.width + Math.round(x)) * 4;
    return image.data.subarray(i, i + 3);
  };
  for (const {
    name,
    selector: [x, y, , h],
    input: [left, top, w, height],
  } of fields) {
    const bg = pixel(x + 6, y + h / 2);
    const surface = pixel(left + 2, top + height / 2);
    assert(
      bg.every((v, i) => Math.abs(v - surface[i]) <= 2),
      stem +
        ' ' +
        name +
        ' input and selector background ' +
        bg.toString('hex') +
        ' / ' +
        surface.toString('hex'),
    );
    assert(
      top >= 0 && left >= 0 && left + w <= image.width && top + height <= image.height,
      stem + ' ' + name + ' size control below swatches',
    );
  }
  const metrics = fields.map(({ name, selector: [x, , width], input: [left, top, w, h] }) => ({
    name,
    x,
    width,
    left,
    w,
    h,
    dy: top - accent.y,
  }));
  console.log(stem, 'type rows', JSON.stringify(metrics));
  return metrics;
}

async function layout(page, hex, out, engine, source) {
  const rows = {};
  for (const name of ['Accent', 'Background', 'Sidebar', 'Text']) {
    const field = page.getByRole('button', {
      name: new RegExp('^' + name + ', #[0-9a-f]{6}$', 'i'),
    });
    await field.waitFor();
    assert.equal(await field.getAttribute('aria-haspopup'), 'dialog', source + ' ' + name);
    assert.equal(await field.getAttribute('aria-expanded'), 'false', source + ' ' + name);
    const bounds = await field.boundingBox();
    assert(bounds && bounds.width > 0 && bounds.height > 0);
    rows[name] = bounds;
  }
  const accent = page.getByRole('button', { name: 'Accent, ' + hex, exact: true });
  await accent.focus();
  await page.keyboard.press('Tab');
  await page.keyboard.press('Shift+Tab');
  await page.waitForFunction(
    (name) => document.activeElement?.getAttribute('aria-label') === name,
    'Accent, ' + hex,
  );
  await page.evaluate(() => document.fonts.ready);
  await pause(350);
  const stem = engine + '-' + page.viewportSize().width + '-' + source + '-palette';
  const b = rows.Accent;
  // Measure the actual colored tile separately from its accessible hit box.
  const target = Buffer.from(hex.slice(1), 'hex');
  const start = Date.now();
  let inset;
  for (;;) {
    const image = PNG.sync.read(
      await page.screenshot({ path: join(out, stem + '.png'), scale: 'css' }),
    );
    const row = Math.round(b.y + b.height / 2);
    const pixel = (x) => (row * image.width + Math.round(b.x + x)) * 4;
    const matches = (x) => target.every((c, i) => Math.abs(image.data[pixel(x) + i] - c) <= 2);
    for (let x = 0; x < 24; x++) {
      if (matches(x) && matches(x + 17)) {
        inset = x;
        break;
      }
    }
    if (inset !== undefined) {
      rows.typeRows = await typography(page, image, b, source === 'gpui', stem);
      await preview(page, image, b, stem);
      await accent.focus();
      break;
    }
    assert(Date.now() - start < 7000, stem + ' missing accent pixels');
    await pause(180);
  }
  assert(inset >= 7 && inset <= 10, stem + ' focused tile inset ' + inset);
  assert(b.x >= 0 && b.y > 0 && rows.Sidebar.y + rows.Sidebar.height < phone.viewport.height);
  console.log(
    stem,
    'Accent, Background and Sidebar',
    JSON.stringify({
      x: b.x,
      inset,
      w: b.width,
      h: b.height,
      next: rows.Background.x,
      dy: rows.Sidebar.y - b.y,
    }),
  );
  return rows;
}

async function original(browser, hex, out, engine, width) {
  const relay = await fixture({
    answer: 32_000_000,
    serve: (req, res) => servePublic(req, res, reference),
  });
  const context = await browser.newContext({
    ...phone,
    viewport: { width, height: 844 },
    colorScheme: 'dark',
  });
  try {
    const page = await context.newPage();
    await prepareAppearance(page);
    const errors = [];
    page.on('pageerror', (e) => errors.push(e.message.replaceAll(relay.key, '[fixture]')));
    const button = (name) => page.getByRole('button', { name, exact: typeof name === 'string' });
    const { fleet, conversations } = largeWorkspace();
    await testDevice(relay, installation.id).call(
      'v1/state',
      { revision: 0, workspace: { fleet, conversations: conversations.slice(0, 1) } },
      'PUT',
    );
    await page.goto(relay.origin);
    await page.getByLabel('Workspace key', { exact: true }).fill(relay.key);
    await button('Sign in').click();
    await button('Open conversations').tap();
    await button('Settings').tap();
    await button(/^Accent, #/).scrollIntoViewIfNeeded();
    await button(/^Accent, #/).tap();
    const input = page.getByRole('textbox', { name: 'Accent as text' });
    await input.fill(hex);
    await input.press('Enter');
    await button('Accent, ' + hex).waitFor();
    await page
      .locator('.wells')
      .first()
      .evaluate((e) => {
        // Restrict scrolling to Settings so the 1.x page chrome stays visible.
        const root = e.closest('.page-scroll');
        root.scrollBy(0, e.getBoundingClientRect().top - 377);
        window.scrollTo(0, 0);
      });
    const result = await layout(page, hex, out, engine, 'svelte');
    await page.keyboard.press('Enter');
    const reset = button('Reset accent');
    await reset.tap();
    await page.waitForFunction(
      () => document.activeElement?.getAttribute('aria-label') === 'Saturation and brightness',
    );
    assert.equal(await reset.count(), 0);
    await page.keyboard.press('Escape');
    await button('Accent, #c4e88c').waitFor();
    assert.deepEqual(errors, []);
    return result;
  } finally {
    await context.close();
    await relay.close();
  }
}

export async function paletteReference(browser, out, driver, hex) {
  const engine = browser.browserType().name();
  const page = driver.page;
  const widths = [320, 390];
  for (const width of widths) {
    const target = await original(browser, hex, out, engine, width);
    await page.bringToFront();
    await page.setViewportSize({ width, height: 844 });
    await driver.until(
      (s) => s.width === width && s.controls['look-accent'],
      'Layout after resize',
    );
    // A touch on the card margin avoids sliders, buttons and text inputs.
    const state = () => ({ controls: { margin: [14, 60, 2, 767] } });
    const move = scroller({ page, state }, 'margin');
    const delta = async () => (await driver.state()).controls['look-accent'][1] - target.Accent.y;
    for (let i = 0; i < 4 && Math.abs(await delta()) > 12; i++) await move(await delta());
    const actual = await layout(page, hex, out, engine, 'gpui');
    const compare = (what, p, q) => assert(Math.abs(p - q) <= 1, what + ' ' + p + ' vs ' + q);
    for (const [i, row] of target.typeRows.entries()) {
      const seen = actual.typeRows[i];
      for (const key of ['x', 'width', 'left', 'w', 'h'])
        compare(row.name + ' ' + key, row[key], seen[key]);
      assert(
        Math.abs(row.dy - seen.dy) <= 3,
        row.name + ' row distance ' + row.dy + ' vs ' + seen.dy,
      );
    }
    for (const label of ['Accent', 'Background', 'Sidebar', 'Text']) {
      const seen = actual[label],
        goal = target[label];
      compare(label + ' x', goal.x, seen.x);
      compare(label + ' width', goal.width, seen.width);
      compare(label + ' height', goal.height, seen.height);
      compare(label + ' row', goal.y - target.Accent.y, seen.y - actual.Accent.y);
      assert(seen.x + seen.width <= width, 'Right edge ' + label);
    }
    console.log(engine, width, 'matched palette geometry, semantics, reset and keyboard return');
  }
}
