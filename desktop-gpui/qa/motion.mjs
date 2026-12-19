// Exercise GPUI's real canvas with a custom 18px interface font at 2x.
// Start unsigned for the press test and pair with a fresh isolated relay.
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { chromium, webkit } from 'playwright';
import { largeWorkspace, installation } from '../../tests/large-workspace.ts';
import { pwaFixture, testDevice } from '../relay-client/tests/fixture.mjs';
import { launch, phone } from './phone.mjs';
import { sample } from './press-sample.mjs';
import { scroller } from './scroll.mjs';

const root = fileURLToPath(new URL('../../artifacts/gpui/', import.meta.url));
mkdirSync(root, { recursive: true });
const dir = mkdtempSync(join(root, 'motion-'));
console.log(dir);

async function menuTransitions(page, name, at, tap, reduced) {
  const gutter = scroller(
    { page, state: () => ({ controls: { margin: [14, 60, 2, 767] } }) },
    'margin',
  );
  for (const [kind, target] of [
    ['color', 'look-accent'],
    ['font', 'look-font-0'],
  ]) {
    // Keep the target well away from the viewport edge. A finger on
    // Settings' margin never changes the contrast or opens a field.
    const time = Date.now();
    for (;;) {
      const [, y, , height] = await at(target);
      const dy = y + height / 2 - 400;
      if (Math.abs(dy) < 130) break;
      assert(Date.now() - time < 25000, 'Reach ' + target);
      await gutter(dy);
    }
    const original = await at(target);
    await page.evaluate(() => {
      window.motionSamples = [];
    });
    await tap(target);
    await page.waitForFunction(
      (kind) => window.motionSamples.some((frame) => frame[kind]?.alpha === 1),
      kind,
      { timeout: 8000 },
    );
    const frames = await page.evaluate(
      (kind) => window.motionSamples.map((frame) => frame[kind]).filter(Boolean),
      kind,
    );
    const samples = frames.map((f) => f.alpha);
    assert.equal(samples[0], reduced ? 1 : 0, name + ' ' + kind + ' first paint ' + samples);
    assert.equal(samples.at(-1), 1);
    for (const [index, frame] of frames.entries()) {
      assert(!index || frame.alpha >= samples[index - 1], kind + ' monotonic');
      assert.deepEqual(frame.rect, original, kind + ' trigger fixed throughout opening');
    }
    await page.keyboard.press('Escape');
    await page.waitForFunction((kind) => window.motionSamples.at(-1)?.[kind] === null, kind);
    assert.equal(await page.evaluate(() => window.studioFrame.page), 'Settings', kind + ' Escape');
    if (!reduced) {
      // Exercise the very first key during the transition. Dispatch from
      // the first published paint, before Playwright's next round-trip,
      // instead of relying on machine speed to beat a 120ms animation.
      await page.evaluate((kind) => {
        window.motionSamples = [];
        window.firstKey = null;
        window.escapeOnOpen = kind;
      }, kind);
      await tap(target);
      await page.waitForFunction(
        (kind) => window.firstKey !== null && window.motionSamples.at(-1)?.[kind] === null,
        kind,
        { timeout: 8000 },
      );
      assert.equal(await page.evaluate(() => window.firstKey), 0, kind + ' first-frame dispatch');
      assert.equal(
        await page.evaluate(() => window.studioFrame.page),
        'Settings',
        kind + ' active while fading',
      );
    }
    console.log(
      name,
      kind,
      reduced ? 'reduced' : 'normal',
      'fixed trigger',
      samples.length,
      'paints',
    );
  }
}

async function exerciseTransitions(page, server, name) {
  const { fleet, conversations } = largeWorkspace();
  const workspace = { fleet, conversations };
  await testDevice(server, installation.id).call('v1/state', { revision: 0, workspace }, 'PUT');
  const at = async (id) => {
    await page.waitForFunction((k) => window.studioFrame?.controls?.[k], id);
    return page.evaluate((k) => window.studioFrame.controls[k], id);
  };
  const tap = async (id) => {
    const [x, y, w, h] = await at(id);
    await page.touchscreen.tap(x + w / 2, y + h / 2);
  };
  // Record only numeric probes in the test origin. Waiting for the
  // compositor elsewhere can otherwise miss the first GPUI paint.
  await page.evaluate(() => {
    let frame = window.studioFrame;
    window.motionSamples = [];
    Object.defineProperty(window, 'studioFrame', {
      get: () => frame,
      set(next) {
        frame = next;
        if (next.ready && next.entrances) {
          window.motionSamples.push({
            ...next.entrances,
            theme: next.appearance.transition,
            bg: next.appearance.background,
            y: next.controls?.['chat-welcome']?.[1],
            submit: next.controls?.submit,
            color:
              next.appearance.editor === 'color'
                ? {
                    alpha: next.appearance.editorOpacity,
                    rect: next.controls['look-accent'],
                  }
                : null,
            font: next.appearance.fonts[0].open
              ? {
                  alpha: next.appearance.fonts[0].opacity,
                  rect: next.controls['look-font-0'],
                }
              : null,
          });
          const test = window.escapeOnOpen;
          if (test && window.motionSamples.at(-1)[test]?.alpha === 0) {
            window.escapeOnOpen = null;
            queueMicrotask(() => {
              window.firstKey = window.motionSamples.at(-1)[test]?.alpha;
              for (const type of ['keydown', 'keyup']) {
                (document.activeElement ?? document).dispatchEvent(
                  new KeyboardEvent(type, {
                    key: 'Escape',
                    code: 'Escape',
                    bubbles: true,
                    cancelable: true,
                    view: window,
                  }),
                );
              }
            });
          }
        }
      },
    });
  });
  const sample = async (key, target, done, reduced) => {
    await page.evaluate(() => {
      window.motionSamples = [];
    });
    await tap(target);
    await page.waitForFunction(done);
    await page.waitForFunction(
      (k) =>
        k === 'theme'
          ? window.studioFrame.appearance.transition === 1
          : window.studioFrame.entrances[k] === 1,
      key,
    );
    const frames = await page.evaluate(() => window.motionSamples);
    const first = frames.findIndex((v) => v[key] === 0);
    const trans = frames.slice(first < 0 ? 0 : first).map((v) => v[key]);
    if (reduced) {
      assert(trans.length && trans.every((a) => a === 1), 'Reduced motion skips ' + key);
    } else {
      assert(first >= 0, 'Entrance samples for ' + key);
      assert(trans.at(0) === 0 && trans.at(-1) === 1);
      assert(
        trans.every((a, i) => !i || (a >= trans[i - 1] && a <= 1)),
        key + ' is monotonic',
      );
    }
    console.log(name, target, key, reduced ? 'reduced' : 'normal', trans.length, 'paints');
    return frames.slice(Math.max(first, 0));
  };
  await page.emulateMedia({ reducedMotion: 'no-preference' });
  await page.waitForFunction(() => window.studioFrame?.appearance?.reduced === false);
  const [x, y, w] = await at('pair');
  await page.touchscreen.tap(x + w / 2, y - 29);
  await page.keyboard.insertText(server.key);
  await page.waitForFunction(
    () => document.querySelector('[aria-label="Sign in"]')?.getAttribute('aria-disabled') === null,
  );
  await tap('pair');
  await page.waitForFunction(
    () =>
      window.studioFrame?.ready &&
      window.studioFrame?.controls?.['open-nav'] &&
      window.studioFrame.entrances.welcome === 1,
  );
  for (const reduced of [false, true]) {
    await page.emulateMedia({ reducedMotion: reduced ? 'reduce' : 'no-preference' });
    await page.waitForFunction((r) => window.studioFrame?.appearance?.reduced === r, reduced);
    await tap('open-nav');
    await sample('sidebar', 'History', () => window.studioFrame.navigation.history, reduced);
    await sample('sidebar', 'Active', () => !window.studioFrame.navigation.history, reduced);
    await sample('page', 'settings', () => window.studioFrame.page === 'Settings', reduced);
    const dark = await page.evaluate(() => window.studioFrame.appearance.background);
    const light = await sample(
      'theme',
      'look-Theme-1',
      () => window.studioFrame.appearance.mode === 'light',
      reduced,
    );
    assert.notEqual(light.at(-1).bg, dark, 'Light theme reached');
    if (!reduced) assert.equal(light[0].bg, dark, 'Crossfade begins at the current color');
    await page.screenshot({
      path: join(dir, name + '-light-' + (reduced ? 'reduced' : 'normal') + '.png'),
      scale: 'css',
    });
    const back = await sample(
      'theme',
      'look-Theme-0',
      () => window.studioFrame.appearance.mode === 'dark',
      reduced,
    );
    assert.equal(back.at(-1).bg, dark, 'Dark theme restored');
    await menuTransitions(page, name, at, tap, reduced);
    await page.keyboard.press('Escape');
    await page.waitForFunction(
      () =>
        window.studioFrame.page === 'Chats' &&
        window.studioFrame.entrances.page === 1 &&
        window.studioFrame.entrances.welcome === 1,
    );
    await tap('open-nav');
    const frames = await sample(
      'welcome',
      'nav-add',
      () => !window.studioFrame.drawer && window.studioFrame.controls.submit,
      reduced,
    );
    const valid = frames.filter((f) => Number.isFinite(f.y) && f.submit);
    assert(valid.length, 'Welcome and editor present');
    const height = valid[0].y - valid.at(-1).y;
    assert(Math.abs(height - (reduced ? 0 : 6)) <= 1, '6px welcome translation, got ' + height);
    assert(
      valid.every((f) => JSON.stringify(f.submit) === JSON.stringify(valid[0].submit)),
      'Editor should not move as the welcome rises',
    );
    await page.screenshot({
      path: join(dir, name + '-welcome-' + (reduced ? 'reduced' : 'normal') + '.png'),
      scale: 'css',
    });
  }
}

async function test(engine) {
  const browser = await launch(engine);
  const server = await pwaFixture();
  const name = engine.name();
  try {
    const context = await browser.newContext({ ...phone, reducedMotion: 'no-preference' });
    await context.addInitScript(() => {
      // The appearance belongs to the Viewer, never its isolated content frames.
      if (window.top !== window) return;
      localStorage.setItem(
        'agent-studio.appearance',
        JSON.stringify({ fonts: { interface: 'Inter Variable' }, sizes: { interface: 18 } }),
      );
    });
    const page = await context.newPage();
    const errors = [];
    page.on('pageerror', (e) => errors.push(e.message));
    await page.goto(server.origin + '/?qa=1');
    await page.waitForFunction(() => {
      const s = window.studioFrame;
      const font = s?.appearance?.fonts[0];
      return (
        s &&
        !s.ready &&
        s.controls.install &&
        s.appearance.sizes[0] === 18 &&
        font?.changed &&
        font.ready &&
        font.resolved
      );
    });
    await page.evaluate(() => {
      window.pressEvents = [];
      for (const event of [
        'pointerdown',
        'pointermove',
        'pointerup',
        'pointercancel',
        'lostpointercapture',
      ]) {
        window.addEventListener(
          event,
          (e) => {
            window.pressEvents.push([e.type, e.pointerType, e.pointerId, e.buttons]);
          },
          true,
        );
      }
    });
    for (const reduced of [false, true]) {
      await page.evaluate(() => {
        window.pressEvents.length = 0;
      });
      await page.emulateMedia({ reducedMotion: reduced ? 'reduce' : 'no-preference' });
      await page.waitForFunction(
        (reduce) => window.studioFrame?.appearance?.reduced === reduce,
        reduced,
      );
      const key = name + (reduced ? '-reduced-' : '-normal-');
      const button = page.getByRole('button', { name: 'Install app', exact: true });
      const bounds = await button.boundingBox();
      assert(bounds && bounds.width > 50 && bounds.height > 25);
      const x = bounds.x + bounds.width / 2;
      const y = bounds.y + bounds.height / 2;
      await page.mouse.move(x, y);
      await pause(240);
      const read = (state) => sample(page, bounds, join(dir, key + state + '.png'));
      const normal = await read('rest');
      assert(
        Math.abs(normal.width - bounds.width * 2) <= 2 && normal.ink > 50,
        'Text visible at 2x',
      );
      await page.mouse.down();
      await pause(320);
      const held = await read('held');
      assert.deepEqual(await button.boundingBox(), bounds, 'Press leaves hit target stationary');
      await page.mouse.move(4, 8);
      await page.mouse.up();
      await page.mouse.move(x, y);
      await pause(330);
      const released = await read('released');
      assert.deepEqual(await button.boundingBox(), bounds, 'Release leaves hit target stationary');
      const ratio = held.ink / normal.ink;
      console.log(
        name,
        key,
        '2x Inter, rest, held, released ink',
        normal.ink,
        held.ink,
        released.ink,
        'scale',
        ratio.toFixed(3),
      );
      if (released.ink !== normal.ink) {
        console.error('Press sequence', await page.evaluate(() => window.pressEvents));
      }
      assert.equal(released.ink, normal.ink, 'Press must release');
      if (reduced) assert.equal(held.ink, normal.ink, 'Reduced motion');
      else assert(Math.abs(ratio - 0.97) < 0.018, 'Text glyphs shrink to 97% while held');
    }
    console.log(name, 'pressed and resting text passed');
    await exerciseTransitions(page, server, name);
    assert.deepEqual(errors, []);
    console.log(name, 'navigation and welcome transitions passed');
  } finally {
    await browser.close();
    await server.close();
  }
}
for (const engine of [chromium, webkit]) {
  if (!process.env.STUDIO_TEST_WEB || process.env.STUDIO_TEST_WEB === engine.name()) {
    await test(engine);
  }
}
