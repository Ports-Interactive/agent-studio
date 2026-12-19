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

// Install a synthetic FontData source only after the denied-permission
// path. No user fonts, OS dialog, network or font enumeration are needed.
// The family below is this repository's OFL face. The device selection
// uses its internal name, distinct from the normal bundled preference.
const deviceFamily = 'Atkinson Hyperlegible Next';
async function supplyTestFont(page) {
  const font = readFileSync(
    new URL('../assets/fonts/atkinson-hyperlegible-next.ttf', import.meta.url),
    'base64',
  );
  await page.evaluate(
    ({ name, font }) => {
      window.fontReads = 0;
      const bytes = Uint8Array.from(atob(font), (c) => c.charCodeAt(0));
      Object.defineProperty(window, 'queryLocalFonts', {
        configurable: true,
        value: async () => {
          window.fontRequests++;
          return [
            {
              family: name,
              style: 'Bold',
              async blob() {
                throw Error('Regular face expected');
              },
            },
            {
              family: name,
              style: 'Regular',
              async blob() {
                window.fontReads++;
                return new Blob([bytes], { type: 'font/ttf' });
              },
            },
          ];
        },
      });
    },
    { name: deviceFamily, font },
  );
}

async function faceCache(page) {
  return page.evaluate(async () => {
    const urls = [];
    for (const name of await caches.keys()) {
      const cache = await caches.open(name);
      for (const row of await cache.keys()) {
        if (row.url.endsWith('atkinson-hyperlegible-next.ttf')) urls.push(row.url);
      }
    }
    return urls.sort();
  });
}

const faces = ['Inter Variable', 'Source Serif 4 Variable', 'JetBrains Mono Variable'];
export const device = ({ page, profile }) => {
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

// Coordinates must land inside both the window and the clipping chat
// surface. Layout extents alone once let an invisible Send button pass.
function inside(s, ids, box = [0, 0, s.width, s.height]) {
  const [left, top, width, height] = box;
  for (const id of ids) {
    const actual = s.controls[id];
    assert(actual, 'Missing ' + id);
    const [x, y, w, h] = actual;
    assert(
      x >= left - 1 && y >= top - 1 && w > 0 && h > 0 &&
        x + w <= left + width + 1 && y + h <= top + height + 1,
      id + ' outside ' + box + ' at zoom ' + s.appearance.zoom + ': ' + actual,
    );
  }
}

function desktopFooter(s) {
  const row = ['pc-resources', 'pc-reservations', 'account-usage', 'connections', 'settings', 'pc-power'];
  assert(s.pc.local && s.pc.power && s.pc.style === 'compact', 'All six desktop actions present');
  inside(s, row);
  if (s.drawer) inside(s, row, s.controls['phone-nav']);
  const y = s.controls.settings[1] + s.controls.settings[3] / 2;
  let end = 0;
  for (const id of row) {
    const [x, top, width, height] = s.controls[id];
    assert(
      x >= end - 1 && width >= 23 * s.appearance.zoom && top < y && y < top + height,
      id + ' overlaps or is too small at ' + s.controls[id],
    );
    end = x + width;
  }
}

async function selectedValues({ name, page }, model, level) {
  const effort = level === 'xhigh' ? 'Extra high' :
    level ? level[0].toUpperCase() + level.slice(1) : 'Default';
  const cdp = name === 'chromium' ? await page.context().newCDPSession(page) : null;
  try {
    if (cdp) await cdp.send('Accessibility.enable');
    for (const [role, label, value] of [
      ['combobox', 'Model', model], ['button', 'Reasoning', effort],
    ]) {
      // Keep the original accessible name. The value belongs in the
      // description, and must change even when the same node is reused.
      const item = page.getByRole(role, { name: label, exact: true });
      await item.waitFor({ state: 'visible' });
      assert.equal(await item.count(), 1);
      const selector = '#gpui-accessibility [role="' + role + '"][aria-label="' + label + '"]';
      await page.waitForFunction(
        ({ selector, value }) =>
          document.querySelector(selector)?.getAttribute('aria-description') === value,
        { selector, value },
        { timeout: 7500 },
      );
      assert.equal(await item.getAttribute('aria-description'), value);
      if (!cdp) continue;
      const { root } = await cdp.send('DOM.getDocument', { depth: 0 });
      const { nodeId } = await cdp.send('DOM.querySelector', { nodeId: root.nodeId, selector });
      const { nodes } = await cdp.send('Accessibility.getPartialAXTree', {
        nodeId, fetchRelatives: false,
      });
      const control = nodes.find((c) => !c.ignored && c.name?.value === label);
      assert.equal(control?.role?.value, role, 'AX role for ' + label);
      assert.equal(control?.description?.value, value, 'AX selection for ' + label);
    }
  } finally {
    if (cdp) await cdp.detach();
  }
}

// The Codex fixture advertises the unknown “Fixture” model. Its CPU
// fallback must not replace the print + version on a known product.
async function versionedModel(driver, screen) {
  const { until, press, page, input } = driver;
  const select = (provider) => preferences({
    ...driver,
    async press(id) {
      await press(id);
      if (page || id !== 'location-2') return;
      // The measured agent popup can show fewer than two rows at 300%.
      // Reveal the target in the virtual list before looking for its bounds.
      await until((s) => s.composition.agentOpen, 'Open the zoomed account picker');
      input(provider === 'claude' ? 'end' : 'home');
    },
  }).select(provider);
  if (page) {
    // Reloading Appearance with no draft can restore the initial unplaced
    // scratch. Only an explicit + assigns the default computer and account.
    const initial = await until(
      (s) => s.ready && s.available === 4 && s.composition?.projectsReady,
      'Restore the paired fleet and local project choices',
    );
    if (initial.composition.scratch && !initial.composition.placed) {
      assert(!initial.draft && !initial.attachments && !initial.uploads);
      await preferences(driver).newChat();
    }
  }
  const first = await until((s) => s.controls.model && s.models > 0, 'Model catalog');
  if (first.provider !== 'claude') await select('claude');
  // Use the explicit Opus entry in the synthetic CLI's discovered
  // catalog. A bare "CLI default" keeps the generic icon.
  await press('model');
  await until((s) => s.controls['model-item-1'], 'Opus in the model picker');
  await screen('models');
  await press('model-item-1');
  await until((s) => !s.composition.picker && s.composition.modelIndex === 1,
    'Explicit model picked');
  const s = await until(
    // The offline fallback can supply a family before the CLI supplies
    // its version. Wait for the actual versioned mark in both cases.
    (s) => s.provider === 'claude' && s.controls.model &&
      s.controls['model-art']?.[2] > s.controls['model-art']?.[3],
    'Resolved Opus 5 badge',
  );
  const row = [
    'plan-mode', 'fast-mode', 'attach-image', 'templates', 'model', 'effort', 'submit',
  ];
  inside(s, row, s.controls['chat-card']);
  const [, top, , side] = s.controls.submit;
  let right = 0;
  for (const key of row) {
    const [x, y, w, h] = s.controls[key];
    assert(Math.abs(y + h / 2 - top - side / 2) <= 1, key + ' stays on the send row');
    assert(x >= right - 1, key + ' must not overlap another tool');
    right = x + w;
  }
  inside(s, ['model-art'], s.controls.model);
  const [, , width, height] = s.controls['model-art'];
  const scale = s.appearance.zoom;
  assert(height >= 31 * scale && width >= height + 12 * scale,
    'Space for the full print and version at ' + scale + '×: ' + [width, height]);
  await screen('model-opus-5');
  if (page) {
    await selectedValues(driver, 'Opus 5', s.composition.level);
    for (const [index, label] of [[2, 'Sonnet 5'], [0, 'CLI default']]) {
      await press('model');
      await press('model-item-' + index);
      const changed = await until(
        (s) => !s.composition.picker && s.composition.modelIndex === index,
        'Change model to ' + label,
      );
      await selectedValues(driver, label, changed.composition.level);
      if (index === 0)
        await until((s) => !s.controls['model-art'], 'Clear the previous print and version');
    }
  }
  await select('codex');
  const fallback = await until(
    (s) => s.provider === 'codex' && s.controls.model && !s.controls['model-art'],
    'Generic icon for the unknown Codex fixture model',
  );
  inside(fallback, ['model', 'submit'], fallback.controls['chat-card']);
}

function replyFooter(s, id) {
  const time = 'time-' + id;
  const center = (key) => s.controls[key][1] + s.controls[key][3] / 2;
  const file = Object.keys(s.controls).find((key) =>
    key.startsWith('work-Files-') && Math.abs(center(time) - center(key)) <= 2,
  );
  assert(file, 'Files stays beside reply time');
  const keys = [time, file, 'time-report-' + id, 'fork-' + id];
  inside(s, keys, s.reader.bounds);
  for (const key of keys)
    assert(Math.abs(center(time) - center(key)) <= 2, key + ' stays on one line');
  return s.controls[time][1] - s.reader.bounds[1];
}

async function desktopZoom({ press, input, until, raw, saved, resize, automation }, screen, first) {
  const menu = async () => {
    await press('open-nav');
    const open = await until(
      (s) => s.drawer && s.navigation.drawer.progress === 1 && s.controls.settings,
      'Conversations on a zoomed desktop',
    );
    inside(open, ['close-nav', 'nav-search', 'settings', 'connections'], open.controls['phone-nav']);
    desktopFooter(open);
    return open;
  };
  const closed = async () =>
    until((s) => !s.drawer && s.navigation.drawer.progress === 0, 'Zoomed drawer closed');
  inside(first, ['open-nav', 'Minimize', 'Maximize', 'Close']);
  const zoom = first.appearance.zoom;
  assert(first.controls['usage-strip'][3] >= zoom * 38, 'Value labels on the empty conversation');
  assert(
    first.controls['composer-text'][1] - first.controls['editor-scroll'][1] >= zoom * 9,
    'The focus glow stays inside the editor viewport',
  );
  await menu();
  await screen('zoom-300-nav');
  input('escape');
  assert.equal((await closed()).navigation.drawer.focus, 'toggle');
  await menu();
  await press('settings');
  await closed();
  await until((s) => s.page === 'Settings' && s.controls['look-scroll'], 'Pinned settings action');
  await screen('zoom-300-settings');
  input('escape');
  await until((s) => s.page === 'Chats' && s.controls['composer-text'], 'Back to the new chat');

  // The window is narrow. It still has a hardware keyboard, and Enter
  // must preserve the desktop send behavior through a layout change.
  const ask = async (text, submit) => {
    const before = await until(
      (s) => s.ready && s.auth === 'ready' && s.controls['composer-text'],
      'Ready to type',
    );
    await press('composer-text');
    await raw(text);
    await until((s) => s.draft === text.length, 'Message reached the desktop editor');
    if (submit) await press('submit');
    else input('enter');
    const reply = await until(
      (s) => !s.running && !s.saving && !s.draft && s.outcome === 'complete' &&
        s.messages >= before.messages + 2 && s.reader?.height > 0 && s.feed?.max > 0,
      'Synthetic reply in a zoomed conversation',
    );
    inside(reply, ['composer-text', 'submit', 'usage-strip'], reply.controls['chat-card']);
    assert(reply.controls['usage-strip'][3] < zoom * 26, 'Compact meter while reading');
    return reply;
  };
  await ask('Zoomed desktop', false);
  const answer = await ask('[prose] Read a long answer', true);
  await screen('zoom-300-reply');
  const id = saved().chats[0].messages.at(-1).id;
  const tail = await until(
    (s) => s.feed.tail && s.controls['fork-' + id] && s.controls['time-' + id],
    'Footer reached the bottom of the transcript',
  );
  assert(replyFooter(tail, id) >= 21 * zoom, 'Room for an answer line above the footer');
  const inspect = automation();
  inspect('activate');
  const tree = inspect();
  for (const label of ['Reply time, usage and cost', 'Time report', 'Files edited 0', 'Fork from here']) {
    const disclosure = label === 'Reply time, usage and cost' || label === 'Files edited 0';
    assert(
      tree.controls.some((c) =>
        c.name === label && c.visible && c.enabled && c.role === 'ControlType.Button' &&
        (disclosure ? c.expandable && !c.expanded && !c.invoke : c.invoke)),
      'Accessible at 300%: ' + label,
    );
  }
  await press('time-' + id);
  await until((s) => s.controls['work-Receipt-' + id], 'Show the reply receipt');
  await press('time-' + id);
  await until((s) => !s.controls['work-Receipt-' + id], 'Dismiss the receipt');
  // Opening a disclosure deliberately parks the reader. At the bottom
  // it has no jump button and is no longer following. The visible anchor
  // must remain where it was before the receipt opened.
  const restored = await until(
    (s) => s.reader?.height > 0 && !s.reader.glide &&
      Math.abs(s.feed.position - s.feed.max) < 1 && s.controls['time-' + id],
    'Reader settled on the last line after folding the receipt',
  );
  assert(Math.abs(restored.controls['time-' + id][1] - tail.controls['time-' + id][1]) < 1,
    'Receipt disclosure keeps the reading position');
  // The first response frame can still have a differently sized editor.
  // Address the settled reader, after both receipt layout changes.
  const [x, y, w, h] = restored.reader.bounds;
  console.log('Zoomed wheel bounds', JSON.stringify({
    first: answer.reader.bounds, restored: restored.reader.bounds,
    initial: answer.feed.max, extent: restored.feed.max,
  }));
  input('wheel', x + w * 0.65, y + h * 0.58, 600);
  const earlier = await until(
    (s) => !s.reader.following && s.reader.jump && s.controls['jump-tail'],
    'A wheel can read previous messages at 300%',
  );
  assert(earlier.feed.position < answer.feed.max - 1);
  await screen('zoom-300-read');
  await press('jump-tail');
  await until((s) => s.feed.tail && s.reader.following && !s.reader.glide, 'Back to latest');
  await menu();
  await press('close-nav');
  await closed();

  await resize(690, 530);
  const mini = await until(
    (s) => s.controls['editor-scroll'] && s.reader?.height > 0 && s.navigation.drawer.compact,
    'Minimum window preserves a reading area',
  );
  await screen('zoom-300-minimum');
  assert(replyFooter(mini, id) >= 21 * zoom, 'The last answer line survives minimum height');
  const title = ['open-nav', 'Minimize', 'Maximize', 'Close'];
  const bar = ['location-0', 'location-1', 'location-2', 'conversation-actions'];
  inside(mini, [...title, ...bar, 'editor-scroll']);
  const bottom = (key) => mini.controls[key][1] + mini.controls[key][3];
  const titleEdge = Math.max(...title.map(bottom));
  for (const key of bar) {
    const [, y, , height] = mini.controls[key];
    assert(y >= titleEdge - 1 && bottom(key) <= mini.reader.bounds[1] + 1,
      key + ' clears both the native controls and transcript');
    assert(height >= zoom * 32 - 1, key + ' keeps its full target');
  }
  const drawer = await menu();
  const [left, top] = drawer.controls['phone-nav'];
  const chat = 'open-' + saved().chats[0].id;
  const panel = (s) => [left, top, s.controls['phone-nav'][2], s.controls.settings[1] - top];
  const visible = (s, id, [_, t, , h]) =>
    s.controls[id] && s.controls[id][1] >= t - 1 && s.controls[id][1] + s.controls[id][3] <= t + h + 1;
  if (!visible(drawer, chat, panel(drawer))) {
    input('wheel', left + 12, drawer.controls['nav-search'][1] + 12, -1200);
    await until((s) => visible(s, chat, panel(s)), 'Scroll the list into view over the pinned footer');
  }
  const shown = await until((s) => visible(s, chat, s.controls['nav-rail']), 'An unclipped conversation row');
  inside(shown, [chat], shown.controls['nav-rail']);
  await screen('zoom-300-minimum-nav');
  await press(chat);
  await closed();
  const scrollEditor = async (button, delta) => {
    const pane = await until((s) => s.controls['editor-scroll'], 'The short desktop editor');
    const bounds = pane.controls['editor-scroll'];
    if (!visible(pane, button, bounds)) input('wheel', bounds[0] + 9, bounds[1] + 15, delta);
    return until((s) => visible(s, button, s.controls['editor-scroll']), 'Reach ' + button);
  };
  await scrollEditor('composer-text', 1200);
  await press('composer-text');
  await raw('Compact');
  await until((s) => s.draft === 7, 'Type in a narrow, zoomed window');
  await screen('zoom-300-minimum-editor');
  const reachSend = await scrollEditor('submit', -1200);
  inside(reachSend, ['submit', 'usage-strip'], reachSend.controls['editor-scroll']);
  assert(reachSend.controls['usage-strip'][3] >= 40, 'Meter remains clickable');
  await press('submit');
  await until(
    (s) => !s.draft && !s.running && !s.saving && s.outcome === 'complete' &&
      s.messages >= answer.messages + 2 && s.reader?.height > 0,
    'Send while the short window leaves the conversation visible',
  );
  await resize(1200, 760);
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
  const { appearanceKeys } = await import('./appearance-keys.mjs');
  await appearanceKeys(driver);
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
  await until(
    (s) => s.appearance.editor === 'color' && !s.controls['look-reset-swatch'] &&
      s.controls['look-Saturation and brightness'],
    'Reset keeps the color picker open and removes its reset control',
  );
  await persisted((s) => s?.own?.[0]?.colors.accent === '#c4e88c', 'Restore Graphite');
  await cancel();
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
  let granted = false;
  const selectFont = async (index, search, expected) => {
    await openFont(index);
    // Touch opens the menu without summoning the software keyboard.
    // Visit the device-font footer and move back to the search field.
    if (page && granted) {
      // With no footer, typing into an open picker transfers focus to search.
      await page.keyboard.press('a');
      await page.waitForFunction(() => document.activeElement?.tagName === 'TEXTAREA');
      await key('selectall', 'Control+a');
    } else if (page) {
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
  const resolveFont = async (index, search, expected) => {
    await selectFont(index, search, expected);
    await look((a) => a.fonts[index].ready && a.fonts[index].resolved, 'Resolve ' + search);
  };
  if (page) {
    // System stacks exist before and after explicit denial. No file
    // permission or downloaded font is needed on an iPhone.
    await resolveFont(0, 'System', 'system');
    await resolveFont(1, 'System serif', 'serif');
    await resolveFont(2, 'System', 'system');
    await screen('system-fonts');
    assert.equal(await page.evaluate(() => window.fontRequests), 1);
    // Confirm a non-bundled name using the browser's own CSS metrics.
    // Do not assume a particular Windows family on other systems.
    const available = await page.evaluate(() => {
      const ctx = document.createElement('canvas').getContext('2d');
      const width = (family) => {
        ctx.font = '72px ' + family;
        return ctx.measureText('mmMwWLliI10Oo&@').width;
      };
      const familiar = ['Arial', 'Georgia', 'Helvetica Neue', 'Liberation Sans', 'DejaVu Sans'];
      return familiar.find((f) => ['monospace', 'serif', 'sans-serif'].some(
        (fallback) => width('"' + f + '", ' + fallback) !== width(fallback),
      ));
    });
    if (available) {
      await resolveFont(0, available, available);
      await screen('named-css-font');
    }
    assert.equal(await page.evaluate(() => window.fontRequests), 1);
    const before = await faceCache(page);
    await supplyTestFont(page);
    await openFont(0);
    await key('tab', 'Tab');
    await key('enter', 'Enter');
    await look((a) => a.listed && a.installed === 1, 'List one synthetic device family');
    // Permission removes the currently focused footer. Its picker must
    // retain focus and consume Escape before Settings returns to Chats.
    await page.waitForFunction(
      () => {
        const trigger = document.activeElement;
        return (
          trigger?.getAttribute('role') === 'combobox' &&
          trigger.getAttribute('aria-label') === 'Interface font' &&
          trigger.getAttribute('aria-expanded') === 'true'
        );
      },
      null,
      { timeout: 5500 },
    );
    granted = true;
    assert.deepEqual(
      await page.evaluate(() => [window.fontRequests, window.fontReads]),
      [2, 0],
      'Enumerating choices does not load font bytes',
    );
    await key('escape', 'Escape');
    const closedFont = await until(
      (s) => !s.appearance.fonts[0].open,
      'Close the device-font menu',
    );
    assert.equal(closedFont.page, 'Settings', 'Escape closes only the device-font menu');
    await resolveFont(0, deviceFamily, deviceFamily);
    assert.deepEqual(
      await page.evaluate(() => [window.fontRequests, window.fontReads]),
      [2, 1],
      'Read only the matching regular face',
    );
    assert.deepEqual(
      await faceCache(page),
      before,
      'Device selection did not populate the bundled font cache',
    );
    assert(!JSON.stringify(saved().meta).includes(deviceFamily));
  } else {
    await resolveFont(0, 'System', 'system');
    await resolveFont(1, 'System serif', 'serif');
    await resolveFont(2, 'System', 'system');
    await screen('system-fonts');
  }
  await resolveFont(0, 'Atkinson Hyperlegible', 'Atkinson Hyperlegible Next Variable');
  await resolveFont(1, 'OpenDyslexic', 'OpenDyslexic');
  await resolveFont(2, 'Fira Code', 'Fira Code Variable');
  await screen('additional-fonts');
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
  if (page) {
    await versionedModel(driver, screen);
    assert.equal(
      await page.evaluate(() => window.fontRequests),
      0,
      'Never re-query fonts on reload',
    );
  } else {
    for (const [command, steps] of [
      ['zoomin', [1.1, 1.25, 1.5, 1.75, 2, 2.5, 3]],
      ['zoomout', [0.9, 0.8, 0.75, 0.67, 0.5]],
    ]) {
      for (const expected of steps) {
        input(command);
        await look((a) => a.zoom === expected, 'Zoom ' + expected);
        if ([0.5, 1.75, 3].includes(expected)) {
          await screen('zoom-' + Math.round(expected * 100));
          const s = await until(
            (s) => s.controls.submit && s.controls['composer-text'],
            'Show composer after zoom',
          );
          const ids = ['submit', 'composer-text', 'usage-strip'];
          inside(s, ids);
          assert(s.controls['chat-card']);
          inside(s, ids, s.controls['chat-card']);
          if (expected === 3) {
            await versionedModel(driver, screen);
            await desktopZoom(driver, screen, s);
          }
        }
      }
      input('zoomreset');
      await look((a) => a.zoom === 1, 'Ctrl+0 restores 100%');
    }
    // Stress independent interface scale, window zoom and minimum size.
    await driver.resize(690, 530);
    desktopFooter(await until((s) => s.controls['pc-resources'], 'Narrow desktop controls'));
    await screen('minimum-footer');
    await driver.resize(1200, 760);
    await visit('Settings');
    await tap('look-Interface-1');
    await dialog('number');
    await replace('20');
    await enter();
    await look((a) => a.sizes[0] === 20, 'Maximum interface size');
    await visit('Chats');
    for (const level of [1.1, 1.25, 1.5, 1.75, 2, 2.5, 3]) {
      input('zoomin');
      await look((a) => a.zoom === level, 'Large interface zoom ' + level);
    }
    await driver.resize(690, 530);
    const lastReply = saved().chats[0].messages.at(-1).id;
    const large = await until((s) =>
      s.width <= 691 && s.height <= 531 && s.reader?.height > 0 && s.controls['editor-scroll'] &&
      s.controls['fork-' + lastReply] && s.controls['time-' + lastReply],
      'Reading area with largest text and zoom',
    );
    inside(large, [
      'open-nav', 'Minimize', 'Maximize', 'Close', 'editor-scroll', 'location-0',
      'location-1', 'location-2', 'conversation-actions',
    ]);
    await screen('zoom-300-large-chat');
    replyFooter(large, lastReply);
    await press('open-nav');
    const full = await until(
      (s) => s.drawer && s.navigation.drawer.progress === 1 && s.controls['pc-resources'],
      'Large interface drawer',
    );
    desktopFooter(full);
    await screen('zoom-300-large-footer');
    await press('settings');
    await until((s) => !s.drawer && s.page === 'Settings', 'Activate the compact footer');
    input('zoomreset');
    await look((a) => a.zoom === 1, 'Reset the large interface zoom');
    await driver.resize(1200, 760);
    await set('Text-0', (a) => a.sizes[0] === 13);
    await visit('Chats');
    await persisted(
      (s, d) => !s && d.mode === 'dark',
      'Do not store the default zoom as an override',
    );
  }
  console.log(name, 'appearance, accessibility settings, device-only storage and relaunch passed');
}
