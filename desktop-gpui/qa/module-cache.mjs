// The same origin supplies both the bootstrap fetch and the offline
// installer. Count deliveries at the server, including worker traffic that
// Playwright's page events omit. Never inspect API requests or auth data.
import { strict as assert } from 'node:assert';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { chromium, webkit } from 'playwright';
import { launch, phone } from './phone.mjs';
import { offlineSourceWorker } from './artifact-worker.mjs';
import { listen } from '../web/serve.mjs';

const source = new URL('../target/web/studio_bg.wasm', import.meta.url);
const tag = createHash('sha256').update(readFileSync(source)).digest('hex');
const filename = 'studio_bg.wasm?v=' + tag;
const base = '/viewer/';
for (const engine of [chromium, webkit]) {
  const server = await listen(0, '127.0.0.1', undefined, base);
  const site = 'http://127.0.0.1:' + server.address().port + base;
  const deliveries = [];
  server.prependListener('request', (req, res) => {
    if (req.url.split('?')[0] !== base + 'studio_bg.wasm') return;
    const exact = req.url === base + filename;
    const anonymous = !req.headers.cookie && !req.headers.authorization;
    res.once('finish', () => deliveries.push({ exact, anonymous, status: res.statusCode }));
  });
  const close = async () => {
    if (!server.listening) return;
    server.closeAllConnections();
    await new Promise((resolve) => server.close(resolve));
  };
  const browser = await launch(engine);
  try {
    const context = await browser.newContext(phone);
    // The relay scopes its HttpOnly cookie to /v1. The unrelated root
    // cookie and browser-specific omit control are in alerts/tests/shell.
    await context.addCookies([
      {
        name: 'qa-relay',
        value: 'marker',
        domain: '127.0.0.1',
        path: '/v1',
        httpOnly: true,
        sameSite: 'Strict',
      },
    ]);
    const page = await context.newPage();
    const errors = [];
    page.on('pageerror', (err) => errors.push(err.message));
    const home = site + '?qa=1&demo=1';
    await page.goto(home, { waitUntil: 'domcontentloaded' });
    const ready = () =>
      page.waitForFunction(
        () =>
          window.studioFrame?.items >= 1 &&
          document.documentElement.dataset.ready === 'true' &&
          navigator.serviceWorker.controller?.state === 'activated',
      );
    await ready();
    const installed = await page.evaluate(async (name) => {
      const request = new URL(name, location.href);
      const response = await caches.match(new URL('studio_bg.wasm', location.href));
      if (await caches.match(request)) throw Error('Unexpected query in the shell cache');
      return response?.status === 200 && response.url === request.href;
    }, filename);
    assert(installed);
    assert.equal(
      await page.evaluate((scope) => caches.has('studio-bootstrap-' + scope), site),
      false,
    );
    assert.equal(deliveries.length, 1, 'The installer must reuse the startup download');
    assert(
      deliveries.length > 0 && deliveries.every((r) => r.exact && r.anonymous && r.status === 200),
    );
    console.log(
      engine.name(),
      'anonymous module requests for launch and install',
      deliveries.length,
    );
    await close();
    await page.goto(home, { waitUntil: 'domcontentloaded' });
    await ready();
    await offlineSourceWorker(page);
    // Unrecognized queries and requests with authorization or ranges may
    // not use the installed copy, even with the correct fingerprint.
    const checks = await page.evaluate(async (name) => {
      async function served(url, headers = {}) {
        try {
          return (await fetch(url, { headers })).ok;
        } catch {
          return false;
        }
      }
      return [
        await served(name),
        await served(name + '&extra=1'),
        await served(name.replace('v=', 'v=bad')),
        await served(name, { Range: 'bytes=0-8' }),
        await served(name, { Authorization: 'Synthetic unavailable' }),
      ];
    }, filename);
    assert.deepEqual(checks, [true, false, false, false, false]);
    assert.deepEqual(errors, []);
    console.log(
      engine.name(),
      'offline launch, credentialless install and strict request matching passed',
    );
  } finally {
    await browser.close();
    await close();
  }
}
