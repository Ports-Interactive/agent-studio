// Instrument only the private source-index transfer. The first request is
// deliberately held, then a real worker must restart after leaving Preview.
// No source text or profile fields leave the isolated page.
import assert from 'node:assert/strict';
import { expect } from '@playwright/test';

export async function trackSourceWorker(page) {
  let shellRequests = 0;
  const watch = (req) => {
    if (new URL(req.url()).pathname.endsWith('/studio_bg.wasm')) shellRequests++;
  };
  page.on('request', watch);
  await page.evaluate(() => {
    const post = Worker.prototype.postMessage;
    const terminate = Worker.prototype.terminate;
    const seen = new WeakSet();
    const stats = { launches: 0, closed: 0, invalid: false, mode: 'hold' };
    Worker.prototype.postMessage = function (data, transfers) {
      if (!Array.isArray(data) || !(data[0] instanceof Uint8Array))
        return post.apply(this, arguments);
      seen.add(this);
      stats.launches++;
      stats.invalid ||=
        data.length !== 2 ||
        data[1] !== 'html' ||
        transfers?.length !== 1 ||
        transfers[0] !== data[0].buffer;
      const prev = stats.mode;
      stats.mode = 'real';
      if (prev === 'hold') return;
      if (prev === 'stale') {
        queueMicrotask(() =>
          this.dispatchEvent(new MessageEvent('message', { data: new Uint32Array([0]) })),
        );
        return;
      }
      const answer = post.apply(this, arguments);
      stats.invalid ||= data[0].byteLength !== 0;
      return answer;
    };
    Worker.prototype.terminate = function () {
      if (seen.has(this)) stats.closed++;
      return terminate.apply(this, arguments);
    };
    window.indexProbe = {
      stats,
      restore: () => {
        Worker.prototype.postMessage = post;
        Worker.prototype.terminate = terminate;
        delete window.indexProbe;
      },
    };
  });
  const read = () => page.evaluate(() => window.indexProbe.stats);
  const count = async (launches, closed) =>
    await expect.poll(read, { timeout: 35000 }).toMatchObject({ launches, closed, invalid: false });
  return {
    async small() {
      await count(0, 0);
    },
    async cancel(press, until) {
      await count(1, 0);
      await press('document-preview');
      await until(
        (s) => !s.viewer.source && s.viewer.visible && s.viewer.loaded === 1,
        'Preview while source indexing is pending',
      );
      await count(1, 1);
      await press('document-source');
    },
    async done(expected) {
      await count(expected, expected);
    },
    async stale() {
      await page.evaluate(() => (window.indexProbe.stats.mode = 'stale'));
    },
    async finish() {
      await count(4, 4);
      await page.evaluate(() => window.indexProbe.restore());
      page.off('request', watch);
      assert.equal(
        shellRequests,
        0,
        'Source workers must never transfer the application module again',
      );
    },
  };
}

// Exercise the installed module in a real worker after the fixture listener
// has gone away. A cross-row HTML comment should still have one role span.
export async function offlineSourceWorker(page) {
  const result = await page.evaluate(async () => {
    const source = '<p>東京</p>\r\n<!--' + '🌐\n'.repeat(9000) + '-->\n';
    const bytes = new TextEncoder().encode(source);
    const expected = bytes.length;
    const worker = new Worker('source-worker.js', { type: 'module', credentials: 'omit' });
    let timer;
    try {
      const ready = new Promise((resolve, reject) => {
        timer = setTimeout(() => reject(new Error('Offline source worker did not answer')), 30000);
        worker.onerror = () => reject(new Error('Offline source worker unavailable'));
        worker.onmessage = (event) => resolve(event.data);
      });
      worker.postMessage([bytes, 'html'], [bytes.buffer]);
      const index = await ready;
      if (!(index instanceof Uint32Array)) return null;
      const n = index[2];
      return {
        current: index[0],
        byteLength: index[1] === expected && index[3 + n] === expected && bytes.byteLength === 0,
        lines: n - 1,
        comment: Array.from(index.slice(-3)),
        through: expected - 1,
      };
    } finally {
      clearTimeout(timer);
      worker.terminate();
    }
  });
  assert(result, 'The offline worker must return an index');
  assert.equal(result.current, 1);
  assert(result.byteLength);
  assert.equal(result.lines, 9003);
  assert.deepEqual(result.comment, [15, result.through, 0]);
}
