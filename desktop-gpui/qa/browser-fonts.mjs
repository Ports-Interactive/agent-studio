// Browser CSS fonts without the Local Font Access API. All state and text
// belong to this disposable relay, browser context and fixture account.
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium, webkit } from 'playwright';
import { fontStack, measuredFonts } from '../../src/lib/fonts.ts';
import { installation, largeWorkspace } from '../../tests/large-workspace.ts';
import { pwaFixture, testDevice } from '../relay-client/tests/fixture.mjs';
import { launch, phone } from './phone.mjs';

const root = fileURLToPath(new URL('../../artifacts/gpui/', import.meta.url));
mkdirSync(root, { recursive: true });
const out = mkdtempSync(join(root, 'browser-fonts-'));
console.log(out);
const { fleet } = largeWorkspace();
const settings = { version: 1, fonts: { interface: 'system', chat: 'serif', code: 'system' } };
const phrase = 'AVATAR ToTo Wave';
const serif = fontStack('serif', 'chat');
const families = measuredFonts((stack) => stack.startsWith('"') ? 1 : 0);

async function compareChoices(page) {
  // Compare in the page so a directory of local families never enters
  // the test report. The reference catalog includes proportional and
  // monospaced families. It supplies the names and code classification.
  return page.evaluate(async (families) => {
    const actual = JSON.parse(await window.studioHost.measured_fonts());
    const ctx = document.createElement('canvas').getContext('2d');
    const width = (stack) => {
      ctx.font = '72px ' + stack;
      return ctx.measureText('mmMwWLliI10Oo&@').width;
    };
    const expected = families.filter(({ family }) =>
      ['monospace', 'serif', 'sans-serif'].some((other) =>
        width('"' + family + '", ' + other) !== width(other),
      ),
    );
    return expected.length === Object.keys(actual).length &&
      expected.every(({ family, mono }) => actual[family] === mono);
  }, families);
}

async function check(engine) {
  const browser = await launch(engine);
  const relay = await pwaFixture();
  const context = await browser.newContext({ ...phone, colorScheme: 'dark', reducedMotion: 'reduce' });
  const page = await context.newPage();
  const device = testDevice(relay, installation.id);
  const latest = async () => {
    const { drafts } = await device.call('v1/drafts/read', { since: 0 });
    return drafts.find((d) => d.key.startsWith('scratch:'));
  };
  const published = async (check, label) => {
    const end = Date.now() + 20000;
    do {
      if (check(await latest())) return;
      await page.waitForTimeout(100);
    } while (Date.now() < end);
    throw Error(label);
  };

  const name = engine.name();
  const shot = async (title) => page.screenshot({
    path: join(out, name + '-' + title + '.png'), scale: 'css',
  });
  const errors = [];
  page.on('pageerror', e => errors.push(e.message.replaceAll(relay.key, '[fixture]')));
  const textEntry = async (label) => {
    const edit = page.getByRole('textbox', { name: label, exact: true });
    await edit.focus();
    await page.waitForFunction((label) =>
      document.activeElement?.tagName === 'TEXTAREA' &&
      document.activeElement.getAttribute('aria-label') === label, label);
  };
  const wait = async (f, arg) => page.waitForFunction(f, arg, { timeout: 20000 });
  const loaded = async () => wait(() => {
    const s = window.studioFrame;
    return s?.ready && s.controls['composer-text'] &&
      s.appearance?.fonts.every(f => f.ready && f.resolved && f.changed);
  });
  const settled = () => page.evaluate(async () => {
    for (let i = 0; i < 4; i++) await new Promise(requestAnimationFrame);
  });
  const selection = async (value, begin = value.length, end = begin) => wait(([value, begin, end]) => {
    const e = document.activeElement;
    return e?.tagName === 'TEXTAREA' && e.value === value &&
      e.selectionStart === begin && e.selectionEnd === end;
  }, [value, begin, end]);
  const replace = async (value) => {
    await page.keyboard.press('Control+a');
    await page.keyboard.insertText(value);
    await selection(value);
  };
  try {
    await device.call(
      'v1/state', { revision: 0, workspace: { fleet, conversations: [] } }, 'PUT',
    );
    await page.addInitScript((settings) => {
      if (window.top !== window) return;
      Object.defineProperty(window, 'queryLocalFonts', { configurable: true, value: undefined });
      if (!sessionStorage.getItem('fixture-seeded')) {
        localStorage.setItem('agent-studio.appearance', JSON.stringify(settings));
        sessionStorage.setItem('fixture-seeded', '1');
      }
      // Count calls for known glyphs only. Do not collect text, font files
      // or the contents of the sign-in field.
      const seen = window.drawnFonts = { sans: 0, serif: 0, code: 0, pair: 0, joined: 0 };
      const prototypes = new Set([
        window.CanvasRenderingContext2D?.prototype,
        window.OffscreenCanvasRenderingContext2D?.prototype,
      ]);
      for (const proto of prototypes) {
        if (!proto) continue;
        const paint = proto.fillText;
        const width = proto.measureText;
        proto.fillText = function (text, ...args) {
          if (this.font.includes('system-ui')) seen.sans++;
          if (this.font.includes('Georgia')) seen.serif++;
          if (this.font.includes('Menlo')) seen.code++;
          if (text === '👩🏽‍💻') seen.joined++;
          return paint.call(this, text, ...args);
        };
        proto.measureText = function (text) {
          if (text === 'AV' && this.font.includes('Georgia')) seen.pair++;
          return width.call(this, text);
        };
      }
    }, settings);
    await page.goto(relay.origin + '/?qa=1');
    await textEntry('Workspace key');
    await page.keyboard.insertText(relay.key);
    await wait(() => !document.querySelector('[aria-label="Sign in"]')?.hasAttribute('aria-disabled'));
    await page.getByRole('button', { name: 'Sign in', exact: true }).press('Enter');
    await loaded();
    assert.equal(await page.evaluate(() => typeof window.queryLocalFonts), 'undefined');
    await textEntry('Message');
    await page.keyboard.insertText(phrase);
    await selection(phrase);
    await settled();
    const bounds = () => page.evaluate(() => window.studioFrame.controls['composer-text']);
    const [x, y, width, height] = await bounds();
    const ink = await page.screenshot({
      scale: 'css',
      clip: { x: Math.round(x), y: Math.round(y), width: Math.round(width), height: Math.round(height) },
    });
    const geometry = await page.evaluate(async ([bytes, text, family]) => {
      const image = new Image();
      image.src = 'data:image/png;base64,' + bytes;
      await image.decode();
      const c = document.createElement('canvas');
      c.width = image.width;
      c.height = image.height;
      const ctx = c.getContext('2d');
      ctx.drawImage(image, 0, 0);
      const { data } = ctx.getImageData(0, 0, c.width, c.height);
      let left = c.width, right = 0;
      for (let i = 0; i < data.length; i += 4) {
        const [r, g, b] = data.subarray(i, i + 3);
        if (Math.min(r, g, b) < 124 || Math.max(r, g, b) - Math.min(r, g, b) > 40) continue;
        left = Math.min(left, (i / 4) % c.width);
        right = Math.max(right, (i / 4) % c.width);
      }
      ctx.font = '16px ' + family;
      const m = ctx.measureText(text);
      return { drawn: right - left + 1, target: m.actualBoundingBoxRight + m.actualBoundingBoxLeft };
    }, [ink.toString('base64'), phrase, serif]);
    console.log(name, 'serif ink', geometry);
    assert(geometry.target > 50 && Math.abs(geometry.drawn - geometry.target) <= 3);
    await shot('kerning');

    const clusters = ['A', 'e\u0301', '👩🏽‍💻', '東', '京'];
    const joined = clusters.join('');
    await replace(joined);
    for (let i = clusters.length - 1; i >= 0; i--) {
      await page.keyboard.press('Shift+ArrowLeft');
      await selection(joined, clusters.slice(0, i).join('').length, joined.length);
    }
    await page.keyboard.press('ArrowLeft');
    await selection(joined, 0);
    for (let i = 1; i <= clusters.length; i++) {
      await page.keyboard.press('Shift+ArrowRight');
      await selection(joined, 0, clusters.slice(0, i).join('').length);
    }
    // The viewer persists a draft independently of device appearance.
    // Prove this replacement and clear reach the paired store before
    // testing the restored font and selection in a fresh document.
    await published(d => d?.text === joined, 'Publish the selected graphemes');
    const lines = (joined + ' AVATAR ').repeat(6);
    await page.keyboard.insertText(lines);
    await selection(lines);
    await wait((height) => window.studioFrame.controls['composer-text'][3] >= height * 2, height);
    await settled();
    await shot('wrapped');
    const drawn = await page.evaluate(() => window.drawnFonts);
    console.log(name, 'browser faces', drawn);
    assert(drawn.sans && drawn.serif && drawn.pair && drawn.joined);
    await page.keyboard.press('Control+a');
    await page.keyboard.press('Backspace');
    await selection('');
    await wait(() => !window.studioFrame.draft);
    await published(d => d?.cleared, 'Clear the published scratch before reloading');
    await page.reload();
    await loaded();
    assert.deepEqual(await page.evaluate(() =>
      JSON.parse(localStorage.getItem('agent-studio.appearance')).fonts), settings.fonts);
    await textEntry('Message');
    await selection('');
    const activate = (name) => page.getByRole('button', { name, exact: true })
      .evaluate((control) => control.click());
    await activate('Open conversations');
    await activate('Settings');
    await wait(() => window.studioFrame.page === 'Settings' && !window.studioFrame.drawer);
    await settled();
    // The appearance preview includes actual code rendered in its chosen face.
    await page.mouse.move(17, 400);
    for (let i = 0; i < 18 && !await page.evaluate(() => window.drawnFonts.code); i++) {
      if (engine === chromium) await page.mouse.wheel(0, 360);
      else {
        // Mobile Playwright WebKit rejects mouse.wheel. Dispatch its
        // DOM equivalent through the same GPUI surface as real input.
        await page.evaluate(() => document.querySelector('canvas').dispatchEvent(
          new WheelEvent('wheel', {
            clientX: 17, clientY: 400, deltaY: 360, bubbles: true, cancelable: true,
          }),
        ));
      }
      await settled();
    }
    await wait(() => window.drawnFonts.code > 0);
    await shot('code');
    assert(await compareChoices(page), 'CSS-visible families match the 1.x catalog');
    assert.deepEqual(errors, []);
    console.log(name, 'browser system, serif, grapheme selection, wrapping and reload passed');
  } catch (error) {
    if (await page.evaluate(() => window.studioFrame?.ready).catch(() => false))
      await shot('failure').catch(() => {});
    console.error(name, await page.evaluate(() => {
      const s = window.studioFrame, e = document.activeElement;
      return {
        ready: s?.ready, fonts: s?.appearance?.fonts, calls: window.drawnFonts,
        selection: s?.ready && [e?.selectionStart, e?.selectionEnd], draft: s?.draft,
      };
    }).catch(() => ({})));
    throw error;
  } finally {
    await context.close();
    await browser.close();
    await relay.close();
  }
}
for (const engine of [chromium, webkit]) {
  if (!process.env.STUDIO_TEST_WEB || process.env.STUDIO_TEST_WEB === engine.name()) await check(engine);
}
