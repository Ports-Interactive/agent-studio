// One running Windows workspace, the same synthetic chat in two separately
// paired phone profiles and another app tab sharing only the first profile.
// Never load a user profile, provider login, OS clipboard or device font.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { chromium, webkit } from 'playwright';
import { testDevice } from '../relay-client/tests/fixture.mjs';
import { device, prepareAppearance } from './appearance-product.mjs';
import { preferences } from './preferences.mjs';
import { launch, phone } from './phone.mjs';

const { PNG } = createRequire(import.meta.url)('playwright-core/lib/utilsBundle');
const { presets } = JSON.parse(
  readFileSync(new URL('../assets/appearance.json', import.meta.url), 'utf8'),
);
const graphite = presets.find((t) => t.id === 'graphite').colors.accent;
const nativeColor = '#f4a55e',
  phoneColor = '#3dcbe3',
  secondColor = '#7c43c8';

async function eventually(read, label) {
  const end = Date.now() + 30_000;
  do {
    const result = await read();
    if (result) return result;
    await pause(80);
  } while (Date.now() < end);
  throw Error(label);
}

async function browserDriver(host, context, name, chat, restored = false) {
  const { relay, out } = host;
  const page = await context.newPage();
  const errors = [];
  await prepareAppearance(page);
  page.on('pageerror', (e) => errors.push(e.message.replaceAll(relay.key, '[fixture]')));
  const state = () => page.evaluate(() => window.studioFrame);
  const until = (predicate, what) =>
    eventually(
      async () => {
        if (errors.length) throw Error(name + ' page error ' + errors[0]);
        const s = await state();
        return s && predicate(s) && s;
      },
      name + ' ' + what,
    );
  const press = async (id) => {
    const s = await until(
      (s) => s.controls?.[id] && (!s.drawer || s.navigation.drawer.progress === 1),
      'Find ' + id,
    );
    const [x, y, width, height] = s.controls[id];
    const tx = x + width / 2,
      ty = y + height / 2;
    assert(
      width > 0 && height > 0 && tx > 0 && tx < s.width && ty > 0 && ty < s.height,
      name + ' reach ' + id,
    );
    await page.touchscreen.tap(tx, ty);
  };
  const ready = async () => {
    await until(
      (s) => s.ready && s.relay === 'Connected' && s.chats === 1 && s.controls['open-nav'],
      'Restore one authorized chat',
    );
    await press('open-nav');
    await press('open-' + chat);
    await until(
      (s) => !s.drawer && s.messages === 2 && (s.controls['composer-text'] || s.controls.expand),
      'Open the same chat',
    );
  };
  const reload = async () => {
    await page.reload();
    await ready();
  };
  await page.goto(relay.origin + '/?qa=1');
  if (!restored) {
    const signIn = await until((s) => !s.ready && s.controls.pair, 'Fresh login');
    assert(!signIn.controls.submit && !signIn.controls['open-nav']);
    await page.getByRole('textbox', { name: 'Workspace key', exact: true }).focus();
    await page.waitForFunction(
      () =>
        document.activeElement?.tagName === 'TEXTAREA' &&
        document.activeElement.getAttribute('aria-label') === 'Workspace key',
    );
    await page.keyboard.insertText(relay.key);
    await page.waitForFunction(
      () =>
        document.querySelector('[aria-label="Sign in"]')?.getAttribute('aria-disabled') !== 'true',
    );
    await page.getByRole('button', { name: 'Sign in', exact: true }).press('Enter');
  }
  await ready();
  return {
    name,
    page,
    state,
    press,
    until,
    reload,
    errors,
    raw: (text) => page.keyboard.insertText(text),
    shot: (tag) => page.screenshot({ path: join(out, tag + '.png'), scale: 'css' }),
  };
}

// Verify actual rendered swatch ink as well as preferences. The hidden
// Windows frame includes resize borders while a CSS screenshot excludes them.
function swatch(image, s, page, hex) {
  const { width, height, data } = PNG.sync.read(image);
  const scale = page ? 1 : s.scale;
  const left = (width - s.width * scale) / 2,
    top = page ? 0 : height - s.height * scale - left;
  const [x, y, w, h] = s.controls['look-accent'];
  const target = Buffer.from(hex.slice(1), 'hex');
  let area = 0;
  for (let row = Math.round(top + y * scale); row < Math.round(top + (y + h) * scale); row++) {
    for (
      let col = Math.round(left + x * scale);
      col < Math.round(left + (x + Math.min(w, 54)) * scale);
      col++
    ) {
      const start = (row * width + col) * 4;
      if (target.every((v, i) => Math.abs(data[start + i] - v) <= 2)) area++;
    }
  }
  return area / (scale * scale);
}

function editor(driver, out) {
  const { page, name, press, until, raw, shot } = driver;
  const { visit, show, tap } = preferences(driver);
  const front = async () => {
    if (page) await page.bringToFront();
  };
  const look = (condition, note) => until((s) => s.appearance && condition(s.appearance), note);
  const prefs = (test, note) =>
    eventually(
      async () => {
        const doc = await device(driver);
        return doc && test(doc.settings, doc) && doc;
      },
      name + ' ' + note,
    );
  const settings = async () => {
    await front();
    await visit('Settings');
    await until((s) => s.controls['look-Theme-0'] && s.controls['look-scroll'], 'Open Appearance');
  };
  const key = async (web, native) => {
    if (page) await page.keyboard.press(web);
    else driver.input(native);
    await pause(95);
  };
  const color = async (hex, tag) => {
    await front();
    await show('look-accent');
    if (page)
      await page.getByRole('button', { name: new RegExp('^Accent, ' + hex + '$', 'i') }).waitFor();
    const file = 'device-' + name + '-' + tag;
    await eventually(
      async () => {
        await pause(150);
        const s = await until(
          (s) => s.controls['look-accent'] && !s.appearance.editor,
          'Display edited accent',
        );
        const image = await shot(file);
        const ink = swatch(page ? image : readFileSync(join(out, file + '.png')), s, page, hex);
        if (!page) assert(ink >= 100, name + ' swatch area ' + ink);
        return ink >= 100;
      },
      name + ' ' + tag + ' actual swatch pixels',
    );
    console.log(name, tag, 'visible accent', hex);
  };
  const edit = async (hex, base) => {
    await tap('look-accent');
    await look((a) => a.editor === 'color', 'Edit color');
    await press('look-hex');
    await key('Control+a', 'selectall');
    await raw(hex.slice(1));
    // A complete hex value is live in 1.x. Saving closes its editor.
    await prefs(
      (s) => s?.own?.[0]?.colors.accent.toLowerCase() === hex,
      'Apply color while editing',
    );
    await key('Enter', 'enter');
    await look((a) => !a.editor && a.own === 1 && a.preset === null, 'Create private copy');
    const result = await prefs(
      (s) => s?.own?.length === 1 && s.own[0].from === base,
      'Save source theme',
    );
    const [copy] = result.settings.own;
    assert.equal(result.settings.themes[copy.mode], copy.id);
    await color(hex, 'edited');
    return result;
  };
  const revert = async () => {
    await tap('look-accent');
    await look((a) => a.editor === 'color', 'Reopen color');
    if (page) {
      const reset = page.getByRole('button', { name: 'Reset accent', exact: true });
      await reset.press('Enter');
      await page.waitForFunction(
        () => document.activeElement?.getAttribute('aria-label') === 'Saturation and brightness',
      );
      assert.equal(await reset.count(), 0);
    } else await press('look-reset-swatch');
    await until(
      (s) =>
        s.appearance.editor === 'color' &&
        s.appearance.own === 1 &&
        !s.controls['look-reset-swatch'] &&
        s.controls['look-Saturation and brightness'],
      'Return to color selection after reset',
    );
    await prefs(
      (s) => s?.own?.[0]?.colors.accent.toLowerCase() === graphite,
      'Save original Graphite accent',
    );
    await key('Escape', 'escape');
    await look((a) => !a.editor && a.own === 1, 'Close with reset applied');
    await color(graphite, 'reverted');
  };
  const remove = async () => {
    await tap('look-delete-theme');
    await look((a) => a.editor === 'confirm', 'Confirm device theme deletion');
    await press('look-save');
    await look((a) => !a.editor && !a.own && a.preset === 'graphite', 'Restore immutable Graphite');
    await prefs((s, d) => !s && d.mode === 'dark', 'Remove sparse overrides');
  };
  return { settings, front, look, color, edit, revert, remove, prefs, tap };
}

// Reach theme and typography controls with large interface text on a phone.
// Run after data persistence assertions so this interaction can't mask drift.
async function scaledPreferences(second) {
  const { driver, tap, look, color } = second;
  const { page, until, shot, name } = driver;
  const { show } = preferences(driver);
  for (let size = 15; size <= 20; size++) {
    await tap('look-Interface-2');
    await look((a) => a.sizes[0] === size, 'Increase text to ' + size);
  }
  const boxes = async (width, height, tag) => {
    await page.setViewportSize({ width, height });
    await until(
      (s) => s.width === width && s.height === height && s.controls['look-scroll'],
      'Settings at ' + width + '×' + height,
    );
    await color(secondColor, tag);
    const verify = async (anchor, ids) => {
      await show('look-' + anchor);
      const { controls } = await until(
        (s) => s.controls['look-' + anchor] && !s.appearance.editor,
        anchor,
      );
      const [left, top, span, high] = controls['look-scroll'];
      const rect = (id) => controls['look-' + id];
      for (const id of ids) {
        const box = rect(id);
        assert(
          box &&
            box[0] >= left - 1 &&
            box[0] + box[2] <= left + span + 1 &&
            box[2] > 0 &&
            box[3] > 0,
          name + ' ' + tag + ' ' + id + ' fits horizontally ' + JSON.stringify(box),
        );
      }
      const [, y, , h] = rect(anchor);
      assert(y + h / 2 > top && y + h / 2 < top + high, name + ' ' + tag + ' reach ' + anchor);
      return rect;
    };
    const heading = await verify('theme-name', [
      'theme-name',
      'duplicate',
      'copy-theme',
      'delete-theme',
      'accent',
      'background',
      'text',
      'sidebar',
    ]);
    assert(
      heading('theme-name')[2] >= 80,
      tag + ' keep theme title readable ' + heading('theme-name')[2],
    );
    await tap('look-theme-name');
    await look((a) => a.editor === 'name', 'Activate theme title ' + tag);
    await page.keyboard.press('Escape');
    await look((a) => !a.editor, 'Dismiss theme title ' + tag);
    await tap('look-accent');
    await look((a) => a.editor === 'color', 'Activate swatch ' + tag);
    await shot('device-' + name + '-editor-' + tag);
    const tabTo = async (key, item, label) => {
      await page.keyboard.press(key);
      await pause(170);
      const s = await driver.state();
      const [x, y, w, h] = s.controls['look-' + item];
      const [left, top, span, high] = s.controls['look-scroll'];
      console.log(name, tag, 'reveal ' + item, [x, y, w, h], [left, top, span, high]);
      assert(
        x >= left && x + w <= left + span && y >= top && y + h <= top + high,
        name + ' ' + tag + ' keyboard reveal ' + item,
      );
      await page.waitForFunction(
        (target) => document.activeElement?.getAttribute('aria-label') === target,
        label,
        { timeout: 5000 },
      );
    };
    await tabTo('Tab', 'Hue', 'Hue');
    await tabTo('Tab', 'hex', 'Accent as text');
    await shot('device-' + name + '-field-' + tag);
    await tabTo('Shift+Tab', 'Hue', 'Hue');
    await tabTo('Shift+Tab', 'Saturation and brightness', 'Saturation and brightness');
    await page.keyboard.press('Escape');
    await look((a) => !a.editor, 'Dismiss swatch ' + tag);
    const font = await verify('Interface-1', ['Interface-0', 'Interface-1', 'font-0']);
    await shot('device-' + name + '-type-' + tag);
    assert(font('font-0')[2] >= 128, tag + ' readable font picker ' + font('font-0')[2]);
    const increase = page.getByRole('button', { name: 'Increase Interface', exact: true });
    await increase.waitFor();
    assert.equal(await increase.getAttribute('aria-disabled'), 'true', tag + ' size upper bound');
    console.log(name, tag, 'max text size, theme editing, type controls, upper bound');
  };
  await boxes(320, 844, 'large-portrait');
  await boxes(640, 320, 'large-short');
  await boxes(844, 390, 'large-landscape');
  await page.setViewportSize({ width: 390, height: 844 });
  await until((s) => s.width === 390 && s.height === 844, 'Restore portrait');
  for (let size = 19; size >= 14; size--) {
    await tap('look-Interface-0');
    await look((a) => a.sizes[0] === size, 'Restore text to ' + size);
  }
  await second.prefs((s) => s?.sizes?.interface === 14, 'Restore text size after rotation');
}

async function staleEditor(tab) {
  const { page } = tab.driver;
  await tab.front();
  const accent = page.getByRole('button', {
    name: new RegExp('^Accent, ' + phoneColor + '$', 'i'),
  });
  await accent.focus();
  await page.keyboard.press('Enter');
  await tab.look((a) => a.editor === 'color', 'Keyboard opener');
  // Touch deliberately returns focus to the virtual keyboard receiver.
  // Keep this journey on the browser's semantic keyboard path throughout.
  await page.getByRole('textbox', { name: 'Accent as text', exact: true }).focus();
  await page.waitForFunction(
    () =>
      document.activeElement?.tagName === 'TEXTAREA' &&
      document.activeElement.getAttribute('aria-label') === 'Accent as text',
  );
  await page.keyboard.press('Control+a');
  await page.keyboard.insertText('ggg');
  await page.keyboard.press('Enter');
  await tab.look((a) => a.editor === 'color' && a.error, 'Show invalid color in current tab');
  assert.equal(await page.getByRole('dialog').count(), 1);
}

async function focusReturned(tab) {
  const { page, name } = tab.driver;
  await tab.front();
  await tab.look((a) => !a.editor, 'Dismiss stale palette');
  await page.getByRole('dialog').waitFor({ state: 'detached' });
  const expected = 'Accent, ' + graphite;
  const focused = () =>
    page.evaluate(() => document.activeElement?.getAttribute('aria-label')?.toLowerCase() || '');
  const result = await tab.driver.state();
  console.log(name, 'returned focus', await focused(), 'error', result.appearance.error);
  assert.equal(result.appearance.error, false, 'Clear errors from the dismissed editor');
  await eventually(
    async () => (await focused()) === expected.toLowerCase(),
    name + ' focus after applying the other tab’s palette',
  );
  await page.keyboard.press('Enter');
  await tab.look(
    (a) => a.editor === 'color' && !a.error,
    'Reopen the chosen color after restoration',
  );
  await page.keyboard.press('Escape');
  await tab.look((a) => !a.editor && !a.error, 'Close cleanly');
}

async function viewers(engine, host, chat, shared) {
  const name = engine.name();
  const browser = await launch(engine);
  const pages = [];
  try {
    const make = () => browser.newContext({ ...phone, colorScheme: 'dark' });
    const profile = await make();
    const open = async (ctx, suffix, sibling) => {
      const driver = await browserDriver(host, ctx, name + '-' + suffix, chat, sibling);
      pages.push(driver);
      console.log(driver.name, 'opened the same two-message conversation');
      const view = editor(driver, host.out);
      await view.settings();
      await view.look(
        (a) => a.mode === 'dark' && !a.own && a.preset === 'graphite',
        'New device Graphite',
      );
      assert(!(await device(driver)).settings, 'No Windows settings in phone profile');
      return { ...view, driver };
    };
    const first = await open(profile, 'one', false);
    const second = await open(await make(), 'two', false);
    const tab = await open(profile, 'tab', true);
    await second.front();
    await second.tap('look-Theme-1');
    await second.look((a) => a.mode === 'light' && a.preset === 'paper', 'Light theme');
    await second.tap('look-Interface-2');
    await second.look((a) => a.sizes[0] === 14, 'Larger controls');
    await second.tap('look-animations');
    await second.look((a) => !a.animations && !a.motion, 'Animations disabled');
    const paper = await second.edit(secondColor, 'paper');
    assert.equal(paper.mode, 'light');
    assert.deepEqual(paper.settings.sizes, { interface: 14 });
    assert.equal(paper.settings.animations, false);

    await first.front();
    await first.look(
      (a) => a.animations && a.sizes[0] === 13 && a.preset === 'graphite',
      'Keep other profile unchanged',
    );
    const graphiteDoc = await first.edit(phoneColor, 'graphite');
    await tab.front();
    await tab.look((a) => a.preset === null && a.own === 1, 'Update open sibling without reload');
    await tab.color(phoneColor, 'shared');
    assert.deepEqual(await device(tab.driver), graphiteDoc);
    await second.color(secondColor, 'unaffected');
    assert.deepEqual(await device(second.driver), paper);
    await shared();

    await first.front();
    await first.driver.reload();
    await first.settings();
    await first.color(phoneColor, 'restored');
    assert.deepEqual(await device(first.driver), graphiteDoc);
    if (process.argv.includes('--palette-reference')) {
      const { paletteReference } = await import('./palette-reference.mjs');
      await paletteReference(browser, host.out, first.driver, phoneColor);
    }
    await staleEditor(tab);
    await first.revert();
    await focusReturned(tab);
    await tab.color(graphite, 'shared-reset');
    await first.front();
    await first.driver.reload();
    await first.settings();
    await first.look((a) => a.own === 1 && a.preset === null, 'Restore reset custom copy');
    await first.color(graphite, 'reset-reloaded');
    await first.remove();
    await tab.front();
    await tab.look((a) => a.preset === 'graphite' && !a.own, 'Remove shared custom copy');
    await second.front();
    await second.driver.reload();
    await second.settings();
    await second.look(
      (a) => a.own === 1 && !a.animations && a.sizes[0] === 14 && a.mode === 'light',
      'Independent settings after reload',
    );
    await second.color(secondColor, 'restored');
    assert.deepEqual(await device(second.driver), paper);
    await scaledPreferences(second);
    assert.deepEqual(await device(second.driver), paper);
    for (const driver of pages) {
      assert.equal(await driver.page.evaluate(() => window.fontRequests), 0);
      assert.deepEqual(driver.errors, []);
    }
    await shared();
    console.log(name, 'separate appearance preferences and same-profile changes passed');
  } catch (error) {
    for (const driver of pages) {
      const s = await driver.state().catch(() => null);
      if (s?.ready && s.page === 'Settings' && !s.panel) {
        console.log(
          driver.name,
          'last appearance',
          s.appearance?.preset,
          s.appearance?.mode,
          s.appearance?.own,
          s.appearance?.editor,
        );
        await driver.shot('device-' + driver.name + '-failure').catch(() => {});
      }
    }
    throw error;
  } finally {
    await browser.close();
  }
}

export async function devicePreferences(host) {
  const { call } = testDevice(host.relay);
  const { until, press, input, saved } = host;
  await host.send('One shared conversation');
  await until(
    (s) => s.outcome === 'complete' && s.chats === 1 && !s.saving && s.relay === 'Connected',
    'One conversation',
  );
  const chat = saved().chats[0].id;
  await eventually(
    async () => (await call('v1/state/manifest')).chats[chat],
    'Publish the conversation',
  );
  const shared = async () => {
    const { meta } = await call('v1/state/meta');
    const { chats } = await call('v1/state/chats', { ids: [chat], full: [chat] });
    assert.equal(chats[0].id, chat);
    assert.equal(chats[0].messages.length, 2);
    const local = saved();
    assert.equal(local.chats.length, 1);
    assert.equal(local.chats[0].id, chat);
    const snapshot = JSON.stringify([meta, chats, local.meta, local.chats]).toLowerCase();
    for (const value of [
      nativeColor,
      phoneColor,
      secondColor,
      'agent-studio.appearance',
      'sidebar-width',
    ]) {
      assert(!snapshot.includes(value), 'Device data leaked into shared state');
    }
  };
  await press('sidebar-width');
  const width = (await until((s) => s.sidebarFocus && !s.drag, 'Resize keyboard target'))
    .sidebarWidth;
  input('right');
  await until((s) => s.sidebarWidth === width + 10, 'Device sidebar width');
  const desktop = editor(host, host.out);
  await desktop.settings();
  await desktop.look((a) => a.preset === 'graphite' && !a.own, 'Windows defaults');
  const result = await desktop.edit(nativeColor, 'graphite');
  const engines = [chromium, webkit].filter(
    (e) => !process.env.STUDIO_TEST_WEB || e.name() === process.env.STUDIO_TEST_WEB,
  );
  assert(engines.length);
  for (const engine of engines) await viewers(engine, host, chat, shared);
  await desktop.color(nativeColor, 'retained');
  assert.deepEqual(await device(host), result);
  await host.shutdown();
  await host.start();
  await until(
    (s) => s.ready && s.chats === 1 && s.sidebarWidth === width + 10,
    'Restore device preferences',
  );
  await desktop.settings();
  await desktop.color(nativeColor, 'restored');
  assert.deepEqual(await device(host), result);
  await host.resize(690, 530);
  await desktop.color(nativeColor, 'narrow');
  const compact = await until(
    (s) => s.width < 691 && s.controls['look-background'],
    'Compact settings',
  );
  for (const id of [
    'accent',
    'background',
    'sidebar',
    'text',
    'theme-name',
    'duplicate',
    'copy-theme',
    'delete-theme',
    'font-0',
    'Interface-2',
  ]) {
    const box = compact.controls['look-' + id];
    assert(
      box && box[0] >= 0 && box[2] > 0 && box[0] + box[2] <= compact.width,
      'Reach ' + id + ' in compact Settings',
    );
  }
  // Complete real reset and delete actions without enlarging the window.
  await desktop.revert();
  await desktop.remove();
  await shared();
  console.log('Windows and phone devices kept independent preferences in a shared workspace');
}
