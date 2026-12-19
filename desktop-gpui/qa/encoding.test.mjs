// Includes direct HTTP assertions because browser automation transparently
// decompresses responses and blocks editing Accept-Encoding in some engines.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { get } from 'node:http';
import { gunzipSync, brotliDecompressSync } from 'node:zlib';
import { representations } from '../web/encoding.mjs';
import { listen } from '../web/serve.mjs';

test('encoding preference, exclusions and older installations', () => {
  const cases = [
    [undefined, ['identity']],
    ['gzip, deflate, br, zstd', ['br', 'gzip', 'identity']],
    ['BR; q=0.9, gzip;Q=1.0', ['gzip', 'br', 'identity']],
    ['*;q=0, br;q=1', ['br']],
    ['gzip;q=0.0, *;q=0.8', ['br', 'identity']],
    ['identity;q=0, br;q=0, gzip;q=0', []],
    ['identity, gzip; q=0.75', ['identity', 'gzip']],
    ['gzip; q=2, br;q=-1', ['identity']],
  ];
  for (const [name, expected] of cases) {
    assert.deepEqual(representations(name, true), expected);
  }
  assert.deepEqual(representations('br, identity;q=0', false), []);
});

test('shell body and length correspond to the selected encoding', async (t) => {
  const server = await listen();
  t.after(() => new Promise((resolve) => server.close(resolve)));
  const fetchOne = (file, coding, method = 'GET') =>
    new Promise((resolve, reject) => {
      const options = {
        hostname: '127.0.0.1',
        port: server.address().port,
        path: '/' + file,
        method,
        headers: { 'Accept-Encoding': coding },
      };
      get(options, (res) => {
        const chunks = [];
        res.on('data', (c) => chunks.push(c));
        res.on('error', reject);
        res.once('end', () =>
          resolve({ ...res.headers, status: res.statusCode, bytes: Buffer.concat(chunks) }),
        );
      }).once('error', reject);
    });
  const sha = (data) => createHash('sha256').update(data).digest('hex');
  for (const file of ['studio_bg.wasm', 'app.js', 'sw.js']) {
    const original = readFileSync(new URL('../target/web/' + file, import.meta.url));
    for (const [header, coding, decode] of [
      ['br, gzip', 'br', brotliDecompressSync],
      ['gzip, br;q=0.5', 'gzip', gunzipSync],
      ['identity', undefined, (x) => x],
    ]) {
      const r = await fetchOne(file, header);
      assert.equal(r.status, 200);
      assert.equal(r['content-encoding'], coding);
      assert.equal(r.vary, 'Accept-Encoding');
      assert.equal(Number(r['content-length']), r.bytes.length);
      assert.equal(sha(decode(r.bytes)), sha(original));
      const head = await fetchOne(file, header, 'HEAD');
      assert.equal(head.status, 200);
      assert.equal(head['content-length'], r['content-length']);
      assert.equal(head.bytes.length, 0);
    }
  }
  assert.equal((await fetchOne('app.js', '*;q=0')).status, 406);
  assert.equal((await fetchOne('index.html', 'br'))['content-encoding'], undefined);
  assert.equal((await fetchOne('studio_bg.wasm.br', 'br')).status, 404);
  assert.equal((await fetchOne('studio_bg.wasm.gz', 'gzip')).status, 404);
  assert.equal((await fetchOne('not-a-file.js', 'gzip')).status, 404);
});
