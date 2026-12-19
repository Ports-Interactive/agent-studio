// Paired product settings, not the offline preview. Keyboard, touch and
// Windows input reach the same GPUI controls, using only disposable profiles.
import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { preferences } from './preferences.mjs';

export async function prepareAppearance(page) {
  await page.addInitScript(() => {
    // Keep exported theme text in this disposable document and model an
    // explicitly rejected font permission. Never query the user's device.
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: {
        async writeText(text) {
          window.exportedTheme = text;
        },
      },
    });
    window.fontRequests = 0;
    Object.defineProperty(window, 'queryLocalFonts', {
      configurable: true,
      value: async () => {
        window.fontRequests++;
        throw new DOMException('Permission denied', 'NotAllowedError');
      },
    });
  });
  await page.emulateMedia({ colorScheme: 'dark', reducedMotion: 'no-preference' });
}

const faces = ['Inter Variable', 'Source Serif 4 Variable', 'JetBrains Mono Variable'];
const device = ({ page, profile }) => {
  if (page)
    return page.evaluate(() => ({
      settings: JSON.parse(localStorage.getItem('agent-studio.appearance') || 'null'),
      mode: localStorage.getItem('agent-studio.theme'),
      opening: JSON.parse(localStorage.getItem('agent-studio.opening-looks') || 'null'),
    }));
  const file = join(profile, 'appearance.json');
  return existsSync(file) && JSON.parse(readFileSync(file, 'utf8'));
};

async function eventually(read, what) {
  const end = Date.now() + 9000;
  for (;;) {
    const next = await read();
    if (next) return next;
    assert(Date.now() < end, what);
    await pause(80);
  }
}

export async function appearanceProduct(driver) {
  const { press, until, raw, shot, page, input, name, start, shutdown, saved } = driver;
  const { visit, tap } = preferences(driver);
  const key = async (native, web) => {
    if (page) await page.keyboard.press(web);
    else input(native);
    await pause(90);
  };
  const look = async (check, note) =>
    (await until((s) => s.appearance && check(s.appearance, s), note)).appearance;
  const persisted = (check, note) =>
    eventually(async () => {
      const doc = await device(driver);
      return doc && check(doc.settings, doc) && doc;
    }, note);
  const set = async (id, check) => {
    await tap('look-' + id);
    return look(check, 'Apply ' + id);
  };
  const dialog = (kind) => look((a) => a.editor === kind, 'Show ' + kind);
  const closed = () => dialog(null);
  const button = (id) => press('look-' + id);
  const enter = async () => {
    await key('enter', 'Enter');
    await closed();
  };
  const replace = async (text) => {
    await key('selectall', 'Control+a');
    await raw(text);
    await pause(175);
  };
  const cancel = async () => {
    await key('escape', 'Escape');
    await closed();
  };
  const screen = async (tag) => shot('appearance-' + tag);
  const defaults = await look((a) => !!a.preset, 'Initial Graphite');
  assert.equal(defaults.mode, 'dark');
  assert.equal(defaults.preset, 'graphite');
  assert.equal(defaults.own, 0);
  assert.deepEqual(defaults.sizes, [13, 14, 12.5]);
  if (!page) {
    const step = async (ch, z) => {
      input(ch);
      await look((a) => a.zoom === z, ch);
    };
    await step('zoomin', 1.1);
    await step('zoomout', 1);
    await step('zoomout', 0.9);
    await step('zoomreset', 1);
  }
  await visit('Settings');
  await until((s) => s.controls['look-scroll'] && s.controls['look-Theme-0'], 'Appearance mounted');
  await screen('graphite');
  await set('Theme-1', (a) => a.mode === 'light' && a.preset === 'paper');
  await screen('paper');
  await set(
    'Theme-2',
    (a) => a.mode === 'system' && a.display === (a.systemLight ? 'light' : 'dark'),
  );
  if (page) {
    await page.emulateMedia({ colorScheme: 'light' });
    await look((a) => a.systemLight && a.preset === 'paper', 'Switch with system');
    await page.emulateMedia({ colorScheme: 'dark' });
    await look((a) => !a.systemLight && a.preset === 'graphite', 'Follow dark mode');
  }
  await tap('look-Dark theme-1');
  await tap('look-Light theme-1');
  const {
    settings: { themes },
  } = await persisted((s) => s?.themes?.dark && s.themes.light, 'Pair two themes');
  assert.notEqual(themes.dark, 'graphite');
  assert.notEqual(themes.light, 'paper');
  await set('Theme-1', (a) => a.mode === 'light' && a.preset === themes.light);
  await set('Light theme-0', (a) => a.preset === 'paper');
  await set('Theme-0', (a) => a.mode === 'dark' && a.preset === themes.dark);
  await set('Dark theme-0', (a) => a.preset === 'graphite');
  await persisted(
    (s, d) => !s && d.mode === 'dark',
    'Restoring both built-ins removes all overrides',
  );
  await tap('look-duplicate');
  await dialog('name');
  await replace('Horizon');
  await enter();
  await persisted((s) => s?.own?.[0]?.name === 'Horizon', 'Save a custom name');
  await tap('look-Contrast');
  const contrast = async (native, web, value) => {
    await key(native, web);
    await persisted((s) => s?.own?.[0]?.contrast === value, 'Keyboard contrast ' + value);
  };
  await contrast('home', 'Home', -1);
  await contrast('right', 'ArrowRight', -0.9);
  await contrast('end', 'End', 1);
  await tap('look-Contrast');
  await persisted(
    (s) => s?.own?.[0] && !('contrast' in s.own[0]),
    'Center contrast removes the override',
  );
  await set('more-colors', (a) => a.more);
  const expanded = await until((s) => s.controls['look-comment'], 'More colors');
  for (const token of [
    'accent',
    'background',
    'sidebar',
    'text',
    'surface',
    'border',
    'bubble',
    'code',
    'secondary',
    'muted',
    'success',
    'warning',
    'danger',
    'info',
    'keyword',
    'string',
    'number',
    'title',
    'type',
    'comment',
  ]) {
    const rect = expanded.controls['look-' + token];
    assert(rect && rect[2] > 0 && rect[3] > 0, 'Expose ' + token);
  }
  await set('more-colors', (a) => !a.more);
  await tap('look-accent');
  await dialog('color');
  await button('suggestion-2');
  await until((s) => s.controls['look-reset-swatch'], 'Preview suggested accent');
  await screen('color');
  await button('reset-swatch');
  await closed();
  await tap('look-accent');
  await dialog('color');
  await button('hex');
  await replace('ggg');
  await key('enter', 'Enter');
  await look((a) => a.error && a.editor === 'color', 'Reject invalid color');
  await replace('bada55');
  await enter();
  const changed = await persisted(
    (s) => s?.own?.[0]?.colors.accent?.toLowerCase() === '#bada55',
    'Persist edited accent',
  );
  const owned = changed.settings.own[0];
  assert.equal(owned.from, 'graphite');
  assert.equal(changed.settings.themes.dark, owned.id);
  let transported;
  if (page) {
    await tap('look-copy-theme');
    transported = JSON.parse(
      await eventually(() => page.evaluate(() => window.exportedTheme), 'Export theme'),
    );
    const { id, from, ...plain } = owned;
    assert.deepEqual(transported, plain);
  } else {
    // No cross-desktop clipboard access on Windows. Type an independent
    // valid document into the real import editor instead.
    transported = {
      name: 'Horizon',
      mode: 'dark',
      colors: { accent: '#bada55', background: '#17171c', text: '#f2f2f0' },
    };
  }
  await tap('look-import-theme');
  await dialog('import');
  await replace('{}');
  await button('save');
  await look((a) => a.editor === 'import' && a.error, 'Reject incompatible theme');
  await button('field');
  await replace(JSON.stringify(transported));
  await button('save');
  await closed();
  const imported = await persisted((s) => s?.own?.length === 2, 'Import theme');
  assert.equal(imported.settings.own[1].name, 'Horizon 2');
  assert.notEqual(imported.settings.own[1].id, owned.id);
  assert.equal(imported.settings.own[1].from, undefined);
  await tap('look-delete-theme');
  await dialog('confirm');
  await cancel();
  await look((a) => a.own === 2, 'Cancel theme deletion');
  await tap('look-delete-theme');
  await dialog('confirm');
  await button('save');
  await look((a) => !a.editor && a.own === 1 && a.preset === 'graphite', 'Delete imported copy');
  const choices = await until((s) => s.controls['look-Dark theme-1'], 'Custom card');
  const available = Object.keys(choices.controls).filter((id) => /^look-Dark theme-\d+$/.test(id));
  await set('Dark theme-' + (available.length - 1), (a) => a.preset === null && a.own === 1);
  await screen('custom');
  await set('Interface-2', (a) => a.sizes[0] === 14);
  await tap('look-Chat-1');
  await dialog('number');
  await replace('16.5');
  await enter();
  await look((a) => a.sizes[1] === 16.5, 'Typed size');
  await set('Code-0', (a) => a.sizes[2] === 12);
  await set('Line spacing-2', (a) => a.leading === 1.8);
  const openFont = async (index) => {
    await tap('look-font-' + index);
    await look((a) => a.fonts[index].open, 'Open font ' + index);
    await pause(130);
  };
  await openFont(0);
  if (page) {
    assert.equal(
      await page.evaluate(() => window.fontRequests),
      0,
      'No automatic local font query',
    );
    await key('tab', 'Tab');
    await key('enter', 'Enter');
    await eventually(
      () => page.evaluate(() => window.fontRequests === 1),
      'Explicit declined font query',
    );
    assert.equal((await look((a) => a.fonts[0].open, 'Font denied')).listed, false);
  } else await look((a) => a.listed && a.installed > 0, 'Read device font catalog');
  await screen('fonts');
  await key('escape', 'Escape');
  await look((a) => a.fonts.every((f) => !f.open), 'Escape closes font menu only');
  const selectFont = async (index, search, expected) => {
    await openFont(index);
    // Touch opens the menu without summoning the software keyboard.
    // Visit the device-font footer and move back to the search field.
    if (page) {
      await key('tab', 'Tab');
      await key('backtab', 'Shift+Tab');
    }
    await raw(search);
    await pause(190);
    await key('enter', 'Enter');
    await look((a) => !a.fonts[index].open && a.fonts[index].changed, 'Choose ' + search);
    const role = ['interface', 'chat', 'code'][index];
    await persisted((s) => s?.fonts?.[role] === expected, 'Font identifier ' + role);
  };
  const missing = 'Synthetic Orchard Missing Font';
  await selectFont(0, missing, missing);
  await look((a) => !a.fonts[0].ready, 'Display unavailable face without losing selection');
  for (const [index, search] of ['Inter', 'Source Serif', 'JetBrains Mono'].entries()) {
    await selectFont(index, search, faces[index]);
    await look((a) => a.fonts[index].ready, 'Use bundled ' + search);
    await look((a) => a.fonts[index].resolved, 'Resolve requested face ' + search);
  }
  await set('ligatures', (a) => !a.ligatures);
  await screen('text');
  await set('Chat width-3', (a) => a.chatWidth === 0);
  await set('Corners-3', (a) => a.corners === 1.5);
  await set('sidebar-motion', (a) => !a.sidebar && !a.motion && a.animations);
  await set('sidebar-motion', (a) => a.sidebar);
  await set('animations', (a) => !a.animations && !a.motion);
  if (page) {
    const s = await until((s) => s.controls['look-Layout-0'], 'Mobile layout');
    assert(!s.controls['look-Zoom-1'] && !s.controls['look-Resources-0']);
    await set('animations', (a) => a.animations && a.motion);
    await page.emulateMedia({ reducedMotion: 'reduce' });
    await look((a) => a.reduced && !a.motion && a.animations, 'Honor OS reduced motion');
    await page.emulateMedia({ reducedMotion: 'no-preference' });
    await look((a) => !a.reduced && a.motion, 'Restore animations');
    await set('animations', (a) => !a.animations && !a.motion);
  } else {
    await set('Resources-2', (a) => a.meters === 'button');
    await set('Zoom-2', (a) => a.zoom === 1.1);
  }
  await screen('layout');
  await visit('Chats');
  const checkPersisted = (a) =>
    a.own === 1 &&
    a.preset === null &&
    !a.animations &&
    a.corners === 1.5 &&
    a.chatWidth === 0 &&
    !a.ligatures &&
    a.sizes[1] === 16.5 &&
    a.fonts.every((f) => f.ready && f.changed && f.resolved) &&
    (page ? a.zoom === 1 : a.zoom === 1.1);
  await look(checkPersisted, 'Apply custom appearance outside Settings');
  await screen('chat');
  const before = await persisted(
    (s) => s?.fonts?.code === faces[2] && s.animations === false && (page || s.zoom === 1.1),
    'Persist before restart',
  );
  assert.equal(before.settings.version, 1);
  assert.equal(before.settings.themes.dark, owned.id);
  assert.equal(before.settings.lineSpacing, 1.8);
  assert.deepEqual(before.settings.sizes, { interface: 14, chat: 16.5, code: 12 });
  // No device appearance state may leak into the shared workspace.
  assert(!JSON.stringify(saved().meta).includes('Horizon'));
  assert(!JSON.stringify(saved().meta).includes(faces[2]));
  if (page) {
    await page.reload();
    await until((s) => s.ready && s.controls['open-nav'], 'Resume signed-in PWA');
  } else {
    await shutdown();
    await start();
  }
  await look(checkPersisted, 'Restore full local appearance');
  assert.deepEqual(await device(driver), before);
  await visit('Settings');
  await set(
    'Text-0',
    (a) => a.fonts.every((f) => !f.changed && f.ready) && a.ligatures && a.leading === 1.7,
  );
  await look(
    (a) => a.sizes[0] === 13 && a.sizes[1] === 14 && a.sizes[2] === 12.5,
    'Reset only text',
  );
  await set(
    'Layout-0',
    (a) =>
      a.zoom === 1 &&
      a.corners === 1 &&
      a.chatWidth === 820 &&
      a.animations &&
      a.sidebar &&
      a.meters === 'compact',
  );
  await tap('look-delete-theme');
  await dialog('confirm');
  await button('save');
  await look((a) => !a.own && a.preset === 'graphite', 'Restore built-in theme');
  await persisted((s, d) => !s && d.mode === 'dark', 'Sparse appearance after reset');
  await visit('Chats');
  console.log(name, 'appearance, accessibility settings, device-only storage and relaunch passed');
}
