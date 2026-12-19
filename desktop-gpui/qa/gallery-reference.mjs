// Isolated visual reference. This uses the Svelte production build and
// the project's desktop transport double at desktop and narrow widths.
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { mkdirSync, mkdtempSync, readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium, webkit } from 'playwright';
import { createRelay } from '../../relay/server.ts';
import { mockDesktop } from '../../tests/desktop-helper.ts';
import { chooseTestFolder } from '../../tests/folder-helper.ts';
import { scenery } from './gallery-data.mjs';

const root = fileURLToPath(new URL('../../', import.meta.url));
const artifacts = resolve(root, 'artifacts/gpui');
mkdirSync(artifacts, { recursive: true });
const out = mkdtempSync(join(artifacts, 'reference-gallery-'));
console.log(out);
const sizes = scenery(out);
const files = sizes.map((file, index) => ({ ...file, index, mediaType: 'image/png' }));
const images = files.map(({ name, ...image }) => ({
  ...image,
  data: readFileSync(join(out, name)).toString('base64'),
}));
const relay = createRelay({
  token: randomUUID(),
  directory: join(out, 'profile'),
  webDirectory: join(root, 'build'),
});
await new Promise((resolve, reject) => relay.once('error', reject).listen(0, '127.0.0.1', resolve));
const url = 'http://127.0.0.1:' + relay.address().port + '/';
try {
  for (const [engine, width, height, dpr] of [
    [chromium, 1200, 760, 1.5],
    [chromium, 390, 844, 2],
    [webkit, 390, 844, 2],
  ]) {
    const browser = await engine.launch(engine === chromium ? {args:['--enable-unsafe-swiftshader']} : {});
    const prefix = engine.name() + '-' + width + '-';
    try {
      if (process.argv.includes('--media')) {
        const { comparison } = await import('./media-reference.mjs');
        await comparison({browser, width,height,dpr,prefix,out,url,files,images});
        continue;
      }
      const page = await browser.newPage({ viewport: { width, height }, deviceScaleFactor: dpr });
      await mockDesktop(page, 'capabilities');
      await page.goto(url);
      const editor = page.getByLabel('Message', { exact: true });
      await editor.waitFor();
      if (width > 600) await chooseTestFolder(page);
      await editor.fill('[gallery] ' + (width > 600 ? 'desktop' : engine.name()));
      await page.getByRole('button', { name: 'Send message' }).click();
      await page.waitForFunction(() => Object.keys(window.capabilityRuns ?? {}).length > 0);
      await page.evaluate(
        ({ files, images }) => {
          const runId = Object.keys(window.capabilityRuns).at(-1);
          const toolId = 'fixture_landscapes';
          window.toolOutputs = { [toolId]: { images } };
          window.emitCapability({ kind: 'text', text: 'Ready.\n\n<!-- files:landscapes -->' });
          window.emitCapability({
            kind: 'sentfiles',
            sentFiles: {
              id: 'landscapes',
              revision: 1,
              runId,
              toolId,
              caption: 'Views along the trail',
              files,
            },
          });
          window.finishCapabilities('complete');
        },
        { files, images },
      );
      const box = page.getByRole('group', { name: '48 images' });
      await box.waitFor();
      const tiles = box.locator('.gallery-tile');
      const shot = async (suffix) => {
        await page.evaluate(() => document.fonts.ready);
        await page.waitForTimeout(450);
        await page.screenshot({
          path: join(out, prefix + suffix + '.png'),
          scale: width === 1200 ? 'device' : 'css',
        });
      };
      await tiles.last().scrollIntoViewIfNeeded();
      await tiles.last().locator('img').waitFor();
      await shot('end');
      await box.evaluate((box) =>
        box
          .closest('[data-testid=message]')
          .previousElementSibling?.scrollIntoView({ block: 'start' }),
      );
      await tiles.first().scrollIntoViewIfNeeded();
      await tiles.first().locator('img').waitFor();
      const bounds = await tiles.evaluateAll((tiles) =>
        tiles.map((t) => {
          const r = t.getBoundingClientRect();
          return [r.x, r.y, r.width, r.height].map(Math.round);
        }),
      );
      assert.equal(bounds.length, 48);
      console.log(prefix, JSON.stringify(bounds.slice(0, 6)));
      await shot('first');
      await tiles.first().getByRole('button', { name: /^Open image/ }).click();
      await page.getByRole('button', { name: 'Next file' }).waitFor();
      await shot('enlarged');
    } catch (error) {
      for (const context of browser.contexts())
        for (const page of context.pages()) {
          await page.screenshot({ path: join(out, prefix + 'failure.png'), scale: 'css' });
        }
      throw error;
    } finally {
      await browser.close();
    }
  }
} finally {
  relay.close();
}
