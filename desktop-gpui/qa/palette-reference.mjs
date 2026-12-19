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
    if (inset !== undefined) break;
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
    for (const label of Object.keys(target)) {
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
