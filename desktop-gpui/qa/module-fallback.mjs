// A second writer may race the installing page. Exercise the actual service
// worker with a cache entry whose URL and metadata match but whose bytes
// belong to another build. Also cover eviction and a private response.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { chromium, webkit } from 'playwright';
import { launch } from './phone.mjs';
import { integrity } from '../alerts/build.mjs';

const moduleName = 'studio_bg.wasm';
const bytes = Buffer.from([0, 97, 115, 109, 1, 0, 0, 0]);
const digest = createHash('sha256').update(bytes).digest('hex');
const asset = moduleName + '?v=' + digest;
const worker = readFileSync(new URL('../web/sw.js', import.meta.url), 'utf8')
  .replace('__STUDIO_WASM_ID__', digest)
  .replace('__FONT_FILES__', '[]')
  .replace('__VERSION__', digest)
  .replace('__RESOURCES__', JSON.stringify({ [moduleName]: integrity(moduleName, bytes) }));
for (const engine of [chromium, webkit]) {
  const browser = await launch(engine);
  const seen = new Map();
  const server = createServer((req, res) => {
    const [, mode, resource] = req.url.split('/');
    if (resource === '')
      return res.writeHead(200, { 'Content-Type': 'text/html' }).end('<!doctype html>');
    if (resource === 'sw.js')
      return res.writeHead(200, { 'Content-Type': 'text/javascript' }).end(worker);
    if (resource !== asset) return res.writeHead(404).end();
    const stage = !seen.has(mode) && mode !== 'missing';
    seen.set(mode, (seen.get(mode) ?? 0) + 1);
    res
      .writeHead(200, {
        'Cache-Control': stage && mode === 'restricted' ? 'private' : 'no-cache',
        'Content-Type': 'application/wasm',
      })
      .end(stage && mode === 'stale' ? Buffer.from('stale') : bytes);
  });
  try {
    await new Promise((resolve, reject) =>
      server.once('error', reject).listen(0, '127.0.0.1', resolve),
    );
    for (const variant of ['stale', 'missing', 'restricted', 'current']) {
      const origin = 'http://127.0.0.1:' + server.address().port + '/' + variant + '/';
      const page = await browser.newPage();
      await page.goto(origin);
      const installed = await page.evaluate(
        async ({ variant, asset, moduleName, digest }) => {
          const key = 'studio-bootstrap-' + location.href;
          if (variant !== 'missing') {
            const entry = await fetch(asset, { credentials: 'omit' });
            if (entry.url !== new URL(asset, location.href).href) throw Error('Wrong cache entry');
            await (await caches.open(key)).put(asset, entry);
          }
          const registration = await navigator.serviceWorker.register('./sw.js');
          await new Promise((resolve, reject) => {
            const worker = registration.installing ?? registration.waiting ?? registration.active;
            const timer = setTimeout(() => reject(Error('Install stalled: ' + variant)), 30000);
            function check() {
              if (worker.state === 'activated' || worker.state === 'redundant') {
                clearTimeout(timer);
                worker.removeEventListener('statechange', check);
                if (worker.state === 'activated') resolve();
                else reject(Error('Installer rejected ' + variant));
              }
            }
            worker.addEventListener('statechange', check);
            check();
          });
          const final = 'studio-gpui-' + location.href + '-' + digest;
          const result = await caches.match(moduleName, { cacheName: final });
          return {
            entry: result ? [...new Uint8Array(await result.arrayBuffer())] : [],
            transient: await caches.has(key),
            public: !/private/i.test(result?.headers.get('cache-control') ?? ''),
          };
        },
        { variant, asset, moduleName, digest },
      );
      assert.deepEqual(installed, { entry: [...bytes], transient: false, public: true }, variant);
      assert.equal(seen.get(variant), ['missing', 'current'].includes(variant) ? 1 : 2, variant);
      await page.close();
    }
    console.log(
      engine.name(),
      'installer validated, replaced or recovered the exact public binary',
    );
  } finally {
    await browser.close();
    server.closeAllConnections();
    await new Promise((resolve) => server.close(resolve));
  }
}
