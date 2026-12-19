// Optional --workflow-reference reader. The Svelte release and GPUI view
// share only a disposable loopback relay. No worker executes in this page.
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { existsSync, mkdtempSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { chromium, webkit } from 'playwright';
import { createRelay } from '../../relay/server.ts';
import { launch, phone } from './phone.mjs';

export async function workerReference({ relay, out, name }) {
  const webDirectory = resolve(
    process.env.STUDIO_SVELTE_BUILD || fileURLToPath(new URL('../../build/', import.meta.url)),
  );
  assert(
    existsSync(join(webDirectory, 'service-worker.js')),
    'Build the Svelte reference with npm run build first.',
  );
  assert.match(relay.origin, /^http:\/\/127\.0\.0\.1:\d+$/);
  const directory = mkdtempSync(join(out, 'reference-'));
  const original = createRelay({ token: randomUUID(), directory, webDirectory });
  await new Promise((ok, fail) => original.once('error', fail).listen(0, '127.0.0.1', ok));
  let browser;
  try {
    const engine = name === 'webkit' ? webkit : chromium;
    browser = await launch(engine);
    const context = await browser.newContext({
      ...(name === 'desktop'
        ? { viewport: { width: 1167, height: 731 }, deviceScaleFactor: 1 }
        : { ...phone }),
      serviceWorkers: 'block',
    });
    const page = await context.newPage();
    const errors = [];
    page.on('pageerror', (e) => errors.push(e.name));
    const assets = 'http://127.0.0.1:' + original.address().port;
    await context.route(/^https?:\/\//, async (route) => {
      const req = route.request();
      const u = new URL(req.url());
      if (u.origin !== relay.origin) return route.abort();
      if (u.pathname.startsWith('/v1/')) return route.continue();
      if (req.method() !== 'GET') return route.abort();
      const response = await route.fetch({ url: assets + u.pathname + u.search, maxRedirects: 0 });
      return route.fulfill({ response });
    });
    const shot = async (label) => {
      await page.evaluate(() => document.fonts.ready);
      await pause(350);
      assert.deepEqual(errors, []);
      await page.screenshot({ path: join(out, name + '-1x-' + label + '.png'), scale: 'css' });
    };
    await page.goto(relay.origin);
    await page.getByLabel('Workspace key', { exact: true }).fill(relay.key);
    await page.getByRole('button', { name: 'Sign in', exact: true }).click();
    await page.getByLabel('Message', { exact: true }).waitFor();
    const nav = page.getByRole('button', { name: 'Open conversations', exact: true });
    if (await nav.isVisible()) await nav.click();
    await page.locator('.workflow-run-item').filter({ hasText: 'Questions for the trip' }).click();
    const history = page.getByRole('region', { name: 'Waiting for you' });
    const open = history.getByRole('button', { name: 'Open the chat of Choose a color' });
    await open.waitFor();
    await shot('worker-awaiting-answer');
    await open.click();
    const card = page.locator('.workflow-chat-card');
    await card.locator('.workflow-owned').waitFor();
    assert.equal(await card.getByLabel('Message', { exact: true }).count(), 0);
    for (const label of ['Model', 'Reasoning'])
      assert(await card.getByRole('combobox', { name: label, exact: true }).isDisabled());
    await shot('worker-owned');
    console.log(name, 'Svelte worker reference ready');
  } finally {
    await browser?.close();
    original.closeAllConnections();
    await new Promise((done) => original.close(done));
  }
}
