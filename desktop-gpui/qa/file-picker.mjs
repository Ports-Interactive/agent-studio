// Exercise actual browser chooser requests, including a delayed selection.
// Only generated files go through this isolated page.
import assert from 'node:assert/strict';
import { chromium, webkit } from 'playwright';
import { setTimeout as pause } from 'node:timers/promises';
import { launch, phone } from './phone.mjs';
import { listen } from '../web/serve.mjs';

for (const engine of [chromium, webkit]) {
  const server = await listen();
  const browser = await launch(engine);
  try {
    const page = await browser.newPage(phone);
    await page.goto('http://127.0.0.1:' + server.address().port + '/?qa=1&demo=1');
    await page.waitForFunction(() => window.studioFrame?.items === 1);
    const path = 'input[type="file"]';
    const next = async (kind) => {
      const choosing = page.waitForEvent('filechooser');
      await page.evaluate((kind) => {
        window.received = undefined;
        document.addEventListener('click', () => {
          window.studioHost[kind]().then((answer) => {
            window.received = Array.isArray(answer) ? answer.map((f) => f.name) : answer;
          });
        }, { once: true });
      }, kind);
      await page.mouse.click(203, 24);
      const picker = await choosing;
      const multiple = kind === 'choose_images';
      assert.equal(picker.isMultiple(), multiple);
      const info = await picker.element().evaluate((element) => ({
        accept: element.accept, connected: element.isConnected,
      }));
      assert.equal(info.accept, multiple ? 'image/png,image/jpeg,image/webp' : '.json,application/json');
      assert(info.connected, 'Keep the file input mounted until the browser finishes');
      assert.equal(await page.locator(path).count(), 1);
      return picker;
    };
    const check = async (expected) => {
      await page.waitForFunction(() => window.received !== undefined);
      assert.deepEqual(await page.evaluate(() => window.received), expected);
      assert.equal(await page.locator(path).count(), 0, 'Release the input after this selection');
    };
    const text = JSON.stringify({ text: 'São Paulo · 測定 🧵' });
    const json = { name: 'test.json', mimeType: 'application/json', buffer: Buffer.from(text) };
    for (const type of ['open_transcript', 'choose_images']) {
      const picker = await next(type);
      await picker.element().dispatchEvent('cancel');
      await check(type === 'choose_images' ? [] : null);
    }
    for (const delay of [0, 350, 0]) {
      const picker = await next('open_transcript');
      if (delay) await pause(delay);
      await picker.setFiles(json);
      await check(text);
    }
    const images = await next('choose_images');
    const names = ['First.png', 'First.png', 'Other.png'];
    const buffer = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jR9sAAAAASUVORK5CYII=', 'base64');
    await images.setFiles(names.map((name) => ({ name, mimeType: 'image/png', buffer })));
    await check(names);
    await next('open_transcript');
    await page.evaluate(() => window.dispatchEvent(new Event('pagehide')));
    await check(null);
    console.log(engine.name(), 'picker ownership, Unicode, cancel, repeated files and departure passed');
  } finally {
    await browser.close();
    server.closeAllConnections();
    await new Promise((ok) => server.close(ok));
  }
}
