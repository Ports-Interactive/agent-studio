// Capture actual 1.x Viewer layouts for the widths exercised by --drawer.
// The relay, key, synthetic workspace and browser profile only live in this lab.
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { mkdirSync, mkdtempSync, existsSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium, webkit } from 'playwright';
import { createRelay } from '../../../../relay/server.ts';
import { largeWorkspace, installation } from '../../../../tests/large-workspace.ts';
import { launch, phone } from '../../../qa/phone.mjs';

const root = fileURLToPath(new URL('../../../../', import.meta.url));
const webDirectory = resolve(root, 'build');
assert(existsSync(join(webDirectory, 'service-worker.js')), 'Build the Svelte reference first.');
const lab = resolve(root, 'artifacts/gpui');
mkdirSync(lab, { recursive: true });
const out = mkdtempSync(join(lab, 'reference-drawer-'));
console.log(out);
const { fleet, conversations } = largeWorkspace();

async function reference(browser, width) {
  const token = randomUUID(),
    directory = mkdtempSync(join(out, 'isolated-'));
  const server = createRelay({ token, directory, webDirectory });
  await new Promise((yes, no) => server.once('error', no).listen(0, '127.0.0.1', yes));
  const url = 'http://127.0.0.1:' + server.address().port + '/';
  const height = width === 844 ? 390 : 844;
  const compact = width <= 650;
  try {
    const response = await fetch(url + 'v1/state', {
      method: 'PUT',
      headers: {
        authorization: 'Bearer ' + token,
        'x-environment-id': installation.id,
        'content-type': 'application/json',
      },
      body: JSON.stringify({ revision: 0, workspace: { fleet, conversations } }),
    });
    assert.equal(response.status, 200);
    const context = await browser.newContext({ ...phone, viewport: { width, height } });
    const page = await context.newPage();
    const name = browser.browserType().name();
    const errors = [];
    page.on('pageerror', (e) => errors.push(e.message.replaceAll(token, '[fixture]')));
    const shot = async (stage) => {
      await page.evaluate(() => document.fonts.ready);
      await page.waitForTimeout(350);
      await page.screenshot({
        path: join(out, name + '-' + width + '-' + stage + '.png'),
        scale: 'css',
      });
    };
    const action = (name) => page.getByRole('button', { name, exact: true });
    try {
      await page.goto(url);
      await page.getByLabel('Workspace key', { exact: true }).fill(token);
      await action('Sign in').click();
      await page.getByLabel('Message', { exact: true }).waitFor();
      await shot('welcome');
      const open = action('Open conversations');
      assert.equal(await open.isVisible(), compact);
      if (compact) await open.click();
      const chat = page.locator('.conversation-item', { hasText: 'Long performance chat' });
      await chat.waitFor();
      await shot('sidebar');
      const sidebar = page.locator('.sidebar');
      if (compact) assert.equal((await sidebar.boundingBox()).width, Math.min(width - 44, 320));
      await chat.click();
      await page.waitForFunction(
        () => document.querySelectorAll('[data-testid=message]').length === 34,
      );
      await shot('chat');
      const rects = await page.evaluate(() =>
        Object.fromEntries(
          [
            '.sidebar',
            '.chat-layout',
            '.chat-scroll',
            '.chat-toolbar',
            '.action-items',
            '.composer',
            '.folder-setting',
          ].map((selector) => {
            const b = document.querySelector(selector)?.getBoundingClientRect();
            return [selector, b && [b.left, b.top, b.width, b.height]];
          }),
        ),
      );
      assert.equal(rects['.chat-layout'][1], compact ? 48 : 44);
      assert.equal(rects['.action-items'][2] > 0, (width > 650 && width <= 760) || width === 844);
      console.log(name, width, JSON.stringify(rects));
      if (compact && name === 'chromium') {
        const session = await context.newCDPSession(page);
        const touch = (type, x) =>
          session.send('Input.dispatchTouchEvent', { type, touchPoints: x ? [{ x, y: 520 }] : [] });
        await touch('touchStart', 6);
        for (let i = 1; i <= 6; i++) await touch('touchMove', 6 + (244 * i) / 6);
        await shot('partial');
        await touch('touchEnd');
        await shot('released');
        assert.equal((await sidebar.boundingBox()).x, 0);
        await session.detach();
      }
      assert.deepEqual(errors, []);
    } finally {
      await context.close();
    }
  } finally {
    server.closeAllConnections();
    await new Promise((done) => server.close(done));
  }
}
for (const engine of [chromium, webkit]) {
  const browser = await launch(engine);
  try {
    for (const width of [320, 390, 650, 651, 760, 761, 844]) await reference(browser, width);
  } finally {
    await browser.close();
  }
}
