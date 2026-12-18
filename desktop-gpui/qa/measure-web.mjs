// Measure only in a reserved performance window. Browser emulation on this
// computer cannot reproduce mobile hardware, a user's network, or iOS memory limits.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { chromium, webkit } from 'playwright';
import { listen } from '../web/serve.mjs';
import { launch, phone } from './phone.mjs';

const turns = JSON.parse(readFileSync(new URL('../assets/snapshot.json', import.meta.url))).length;
const bytes = (file) => readFileSync(new URL('../target/web/' + file, import.meta.url)).length;
console.log({ wasm: bytes('studio_bg.wasm'), gzip: bytes('studio_bg.wasm.gz') });

async function sample(browser) {
  const server = await listen();
  const close = async () => {
    if (!server.listening) return;
    server.closeAllConnections();
    await new Promise((resolve) => server.close(resolve));
  };
  const url = 'http://127.0.0.1:' + server.address().port + '/?qa=1&demo=1';
  const ctx = await browser.newContext(phone);
  try {
    const page = await ctx.newPage();
    await page.addInitScript(() => {
      const observer = new MutationObserver(() => {
        if (document.documentElement?.dataset.ready) {
          window.readyMs = Math.round(performance.now());
          observer.disconnect();
        }
      });
      observer.observe(document, {
        subtree: true,
        attributes: true,
        attributeFilter: ['data-ready'],
      });
    });
    const load = async () => {
      const response = await page.goto(url, { waitUntil: 'commit' });
      assert.equal(response.status(), 200);
      await page.waitForFunction(() => window.readyMs && window.studioFrame?.items === 1);
      return page.evaluate(() => window.readyMs);
    };
    const firstMs = await load();
    await page.waitForFunction(() => navigator.serviceWorker.controller?.state === 'activated');
    // A successful second launch with no listener proves the worker supplied it.
    await close();
    const warmMs = await load();
    const initialBytes = await page.evaluate(() => window.wasmMemory());
    await page.touchscreen.tap(24, 24);
    await page.waitForFunction(() => window.studioFrame.drawer);
    // Count from the actual touch event to the next frame after GPUI paints.
    await page.evaluate((count) => {
      window.opened = new Promise((resolve) => {
        document.addEventListener(
          'touchstart',
          () => {
            const start = performance.now();
            const check = () => {
              if (window.studioFrame.items === count && window.studioFrame.max > 0)
                resolve(Math.round(performance.now() - start));
              else requestAnimationFrame(check);
            };
            requestAnimationFrame(check);
          },
          { once: true, capture: true, passive: true },
        );
      });
    }, turns);
    await page.touchscreen.tap(110, 464);
    await page.waitForFunction((count) => window.studioFrame?.items === count, turns);
    const longMs = await page.evaluate(() => window.opened);
    const longBytes = await page.evaluate(() => window.wasmMemory());
    return { firstMs, warmMs, longMs, initialBytes, longBytes };
  } finally {
    await ctx.close();
    await close();
  }
}

for (const engine of [chromium, webkit]) {
  const browser = await launch(engine);
  try {
    const runs = [];
    for (let n = 0; n < 3; n++) {
      runs.push(await sample(browser));
      console.log(engine.name(), browser.version(), runs.at(-1));
    }
    const medians = Object.fromEntries(
      Object.keys(runs[0]).map((k) => [k, runs.map((r) => r[k]).sort((a, b) => a - b)[1]]),
    );
    console.log(engine.name(), 'median', medians);
  } finally {
    await browser.close();
  }
}
