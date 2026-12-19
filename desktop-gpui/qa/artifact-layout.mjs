// Match the original viewer and GPUI against the same opaque local document.
// Both apps run on disposable origins with a fresh 1.x relay and no CLI.
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { chromium, webkit } from 'playwright';
import { expect } from '@playwright/test';
import { createRelay } from '../../relay/server.ts';
import { installation, largeWorkspace } from '../../tests/large-workspace.ts';
import { pwaFixture, testDevice } from '../relay-client/tests/fixture.mjs';
import { launch, phone } from './phone.mjs';
import { keyboardRing } from './artifact-ring.mjs';
import { documentKeys } from './artifact-keys.mjs';

const root = fileURLToPath(new URL('../../', import.meta.url));
const reference = resolve(process.env.STUDIO_TEST_REFERENCE || join(root, 'build'));
assert(existsSync(join(reference, 'service-worker.js')), 'Build the Svelte app first');
const lab = resolve(root, 'artifacts/gpui');
mkdirSync(lab, { recursive: true });
const out = mkdtempSync(join(lab, 'artifact-layout-'));
console.log(out);

const title = 'Northern routes';
const sample = [
  '<!doctype html>',
  '<meta charset="utf-8">',
  '<title>Northern routes</title>',
  '<style>',
  '  html {',
  '    background: #f0ede1;',
  '    color: #264137;',
  '    font: 16px Georgia, serif;',
  '  }',
  '  body { margin: 26px; }',
  '  h1 { font-weight: 500; }',
  '  svg { width: 100%; }',
  '</style>',
  '<h1>Northern routes</h1>',
  '<p>Ferry arrivals at low tide</p>',
  '<svg viewBox="0 0 310 200">',
  '  <rect fill="#aad1cc" width="310" height="200" rx="6"/>',
  '  <path fill="#538677" d="M0 0H100L139 40 64 81 79 131 0 155Z"/>',
  '  <path fill="#376859" d="M310 24L261 47 250 89 181 161 190 200H310Z"/>',
  '  <path fill="none" stroke="#fff" stroke-width="2" stroke-dasharray="6 5" d="M52 72 Q185 193 274 70"/>',
  '  <g fill="#ffc662"><circle cx="52" cy="72" r="6"/><circle cx="274" cy="70" r="6"/></g>',
  '</svg>',
  '<p>Helsinki · 09:15<br>Tallinn · 11:30</p>',
].join('\n');
const { fleet, conversations: seed } = largeWorkspace();
const base = seed.find((c) => c.title === 'Long performance chat');
const now = new Date().toISOString();
const assistant = {
  id: randomUUID(),
  runId: randomUUID(),
  createdAt: now,
  settings: base.settings,
  role: 'assistant',
  status: 'complete',
  blocks: [{ type: 'markdown', text: '<!-- artifact:route -->' }],
  artifacts: [{ id: 'route', revision: 1, title, language: 'html', source: sample }],
};
const chat = {
  id: randomUUID(),
  title: 'Ferry timetable',
  titleStatus: 'generated',
  archived: false,
  createdAt: now,
  updatedAt: now,
  settings: base.settings,
  messages: [
    {
      id: randomUUID(),
      createdAt: now,
      role: 'user',
      status: 'complete',
      blocks: [{ type: 'markdown', text: 'Show the crossing.' }],
    },
    assistant,
  ],
};
const workspace = { fleet, conversations: [chat] };

async function original() {
  const key = randomUUID();
  const directory = mkdtempSync(join(out, 'isolated-'));
  const server = createRelay({ token: key, directory, webDirectory: reference });
  await new Promise((resolve, reject) =>
    server.once('error', reject).listen(0, '127.0.0.1', resolve),
  );
  return {
    key,
    origin: 'http://127.0.0.1:' + server.address().port,
    async close() {
      server.closeAllConnections();
      await new Promise((done) => server.close(done));
    },
  };
}
async function openViewer(page, relay, gpui) {
  if (!gpui) {
    await page.goto(relay.origin);
    await page.getByLabel('Workspace key', { exact: true }).fill(relay.key);
    await page.getByRole('button', { name: 'Sign in', exact: true }).click();
    await page.getByLabel('Message', { exact: true }).waitFor();
    const drawer = page.getByRole('button', { name: 'Open conversations', exact: true });
    if (await drawer.isVisible()) await drawer.click();
    await page.locator('.conversation-item', { hasText: chat.title }).click();
    await page.getByRole('button', { name: title + ' Open HTML', exact: true }).click();
    await expect(
      page.frameLocator('iframe[title="Northern routes preview"]').getByRole('heading'),
    ).toHaveText(title);
    return;
  }
  const until = async (f) => page.waitForFunction(f, undefined, { timeout: 35000 });
  const tap = async (key) => {
    await page.waitForFunction((k) => window.studioFrame?.controls?.[k], key);
    const [x, y, w, h] = await page.evaluate((k) => window.studioFrame.controls[k], key);
    await page.touchscreen.tap(x + w / 2, y + h / 2);
  };
  await page.goto(relay.origin + '/?qa=1');
  await page.getByRole('textbox', { name: 'Workspace key', exact: true }).focus();
  await until(
    () =>
      document.activeElement?.tagName === 'TEXTAREA' &&
      document.activeElement.getAttribute('aria-label') === 'Workspace key',
  );
  await page.keyboard.insertText(relay.key);
  await until(
    () => !document.querySelector('[aria-label="Sign in"]')?.hasAttribute('aria-disabled'),
  );
  await page.getByRole('button', { name: 'Sign in', exact: true }).press('Enter');
  await until(() => window.studioFrame?.ready && window.studioFrame.chats === 1);
  if (!(await page.evaluate(() => !!window.studioFrame.controls['nav-search']))) {
    await tap('open-nav');
    await until(
      () => window.studioFrame.drawer && window.studioFrame.navigation.drawer.phase === 'rest',
    );
  }
  await tap('open-' + chat.id);
  await until(() => window.studioFrame.messages === 2 && !window.studioFrame.drawer);
  await tap('open-page-' + assistant.id + ':artifact:route');
  await until(() => window.studioFrame.viewer.modal && window.studioFrame.viewer.loaded === 1);
  await expect(
    page
      .frameLocator('[data-studio-surface]:visible > iframe')
      .frameLocator('iframe')
      .getByRole('heading'),
  ).toHaveText(title);
}

async function capture(browser, gpui, width, height, reduce) {
  const relay = gpui ? await pwaFixture() : await original();
  const profile = await browser.newContext({
    ...phone,
    viewport: { width, height },
    colorScheme: 'dark',
    reducedMotion: reduce ? 'reduce' : 'no-preference',
  });
  const page = await profile.newPage();
  const tag = [browser.browserType().name(), width, gpui ? 'gpui' : 'svelte'].join('-');
  const errors = [];
  page.on('pageerror', () => errors.push('page error'));
  try {
    await testDevice(relay, installation.id).call('v1/state', { revision: 0, workspace }, 'PUT');
    await openViewer(page, relay, gpui);
    await page.evaluate(() => document.fonts.ready);
    const opened = page.getByRole('dialog', { name: title, exact: true });
    await expect(opened).toBeVisible();
    const controls = {
      viewer: opened,
      preview: opened.getByRole('tab', { name: 'Preview' }),
      source: opened.getByRole('tab', { name: 'Source' }),
      reload: opened.getByRole('button', { name: 'Restart preview' }),
      download: opened.getByRole('button', { name: 'Download' }),
      close: opened.getByRole('button', { name: 'Close artifact' }),
    };
    const rects = {};
    for (const [name, element] of Object.entries(controls)) {
      const r = await element.boundingBox();
      assert(
        r && r.width > 0 && r.height > 0 && r.x >= -1 && r.x + r.width <= width + 1,
        'Place ' + name + ' inside the phone',
      );
      rects[name] = r;
    }
    await pause(250);
    await page.screenshot({ path: join(out, tag + '-preview.png'), scale: 'css' });
    const surface = page.locator('[data-studio-surface]:visible');
    const turn = async (name) => {
      const bounds = await opened.getByRole('button', { name, exact: true }).boundingBox();
      await page.touchscreen.tap(bounds.x + bounds.width / 2, bounds.y + bounds.height / 2);
    };
    if (gpui) {
      await keyboardRing(page, controls.close, 'Close on touch', false);
      await expect(surface).toHaveCSS('border-bottom-left-radius', '11px');
      await turn('Open in side panel');
      await expect(surface).toHaveCSS('border-bottom-left-radius', '0px');
      await turn('Open in modal');
      await expect(surface).toHaveCSS('border-bottom-right-radius', '11px');
      // A tap inside the preview can leave the nested frame owning all
      // hardware keys, even after the next tap selects Source.
      const heading = page
        .frameLocator('[data-studio-surface]:visible > iframe')
        .frameLocator('iframe')
        .getByRole('heading');
      await heading.tap();
      if (browser.browserType().name() === 'chromium') {
        await expect
          .poll(() => page.evaluate(() => document.activeElement?.tagName))
          .toBe('IFRAME');
        await page.keyboard.press('End');
        await expect(controls.preview).toHaveAttribute('aria-selected', 'true');
      }
    }
    const source = rects.source;
    await page.touchscreen.tap(source.x + source.width / 2, source.y + source.height / 2);
    await expect(opened.getByRole('tab', { name: 'Source', selected: true })).toBeVisible();
    if (gpui)
      await page.waitForFunction(
        (rows) => window.studioFrame.viewer.sourceView?.rows === rows,
        sample.split('\n').length,
      );
    else await expect(opened.getByRole('tabpanel', { name: 'Artifact source' })).toBeVisible();
    await pause(250);
    await page.screenshot({ path: join(out, tag + '-source.png'), scale: 'css' });
    // The hardware receiver must come back without opening the software keyboard.
    if (gpui) {
      await expect
        .poll(() => page.evaluate(() => document.activeElement?.getAttribute('inputmode')))
        .toBe('none');
    }
    if (gpui) await page.keyboard.press('Home');
    else await controls.source.press('Home');
    await expect(opened.getByRole('tab', { name: 'Preview', selected: true })).toBeVisible();
    if (gpui) await page.keyboard.press('End');
    else await controls.preview.press('End');
    await expect(opened.getByRole('tab', { name: 'Source', selected: true })).toBeVisible();
    if (gpui) {
      await page.keyboard.press('ArrowLeft');
      await expect(controls.preview).toHaveAttribute('aria-selected', 'true');
      await page.keyboard.press('ArrowRight');
      await expect(controls.source).toHaveAttribute('aria-selected', 'true');
      await page.keyboard.press('Home');
      await expect(controls.preview).toHaveAttribute('aria-selected', 'true');
      const download = page.waitForEvent('download');
      const tap = ({ x, y, width, height }) => page.touchscreen.tap(x + width / 2, y + height / 2);
      await tap(rects.download);
      await download;
      await expect(surface).toHaveCSS('border-bottom-left-radius', '0px');
      await tap(rects.source);
      await expect(controls.source).toHaveAttribute('aria-selected', 'true');

      for (const key of ['Home', 'End', 'ArrowLeft', 'ArrowRight']) {
        await page.keyboard.press(key);
        await expect(
          ['Home', 'ArrowLeft'].includes(key) ? controls.preview : controls.source,
        ).toHaveAttribute('aria-selected', 'true');
      }
    }
    await page.keyboard.press('Escape');
    await expect(opened).toHaveCount(0);

    // A separate keyboard-only opening must return to the original chat
    // action even after switching tabs and rerendering the dialog.
    const card = page.getByRole('button', { name: title + ' Open HTML', exact: true });
    await card.focus();
    await expect(card).toBeFocused();
    await page.keyboard.press('Enter');
    await expect(opened).toBeVisible();
    await expect(controls.close).toBeFocused();
    if (gpui) {
      await keyboardRing(page, controls.close, 'Close on entry');
      await page.screenshot({ path: join(out, tag + '-keyboard.png'), scale: 'css' });
      await page.keyboard.press('Tab');
      await expect(controls.preview).toBeFocused();
      await keyboardRing(page, controls.preview, 'Preview');
      await page.keyboard.press('End');
      await expect(controls.source).toBeFocused();
      await keyboardRing(page, controls.source, 'Source');
      await page.keyboard.press('Shift+Tab');
      await expect(controls.close).toBeFocused();
      await keyboardRing(page, controls.close, 'Close after reverse Tab');
    } else {
      await controls.preview.press('End');
      await expect(controls.source).toBeFocused();
    }
    await page.keyboard.press('Escape');
    await expect(opened).toHaveCount(0);
    await expect(card).toBeFocused();
    if (gpui) await keyboardRing(page, card, 'Card on return');
    if (width === 320) {
      await documentKeys({
        page,
        title,
        chat: chat.title,
        card,
        opened,
        controls,
        gpui,
        width,
        height,
      });
    }
    assert.deepEqual(errors, []);
    return rects;
  } catch (error) {
    const focus = await page
      .evaluate(() => ({
        target: document.activeElement?.tagName,
        role: document.activeElement?.getAttribute('role'),
        mode: document.activeElement?.getAttribute('inputmode'),
        selected: document.activeElement?.getAttribute('aria-selected'),
        active: document.hasFocus(),
        modal: window.studioFrame?.viewer?.modal,
        source: window.studioFrame?.viewer?.source,
        rows: window.studioFrame?.viewer?.sourceView?.rows,
      }))
      .catch(() => null);
    console.log(tag, 'focus', JSON.stringify(focus));
    if (
      await page
        .getByRole('dialog', { name: title, exact: true })
        .isVisible()
        .catch(() => false)
    )
      await page
        .screenshot({ path: join(out, tag + '-failure.png'), scale: 'css' })
        .catch(() => {});
    throw error;
  } finally {
    await profile.close();
    await relay.close();
  }
}

for (const engine of [chromium, webkit]) {
  if (process.env.STUDIO_TEST_WEB && process.env.STUDIO_TEST_WEB !== engine.name()) continue;
  const browser = await launch(engine);
  try {
    for (const [width, height, reduce] of [
      [390, 844, false],
      [320, 568, true],
    ]) {
      const before = await capture(browser, false, width, height, reduce);
      const after = await capture(browser, true, width, height, reduce);
      writeFileSync(
        join(out, engine.name() + '-' + width + '.json'),
        JSON.stringify({ before, after }, null, 2),
      );
      for (const dim of ['x', 'y', 'width', 'height']) {
        for (const item of ['viewer', 'preview', 'source', 'close', 'download']) {
          const tolerance = item === 'source' || item === 'preview' ? 5 : 2;
          assert(
            Math.abs(before[item][dim] - after[item][dim]) <= tolerance,
            dim + ' of ' + item + ' at ' + width,
          );
        }
      }
      console.log(engine.name(), width, 'compared preview, source, keyboard and close');
    }
  } finally {
    await browser.close();
  }
}
