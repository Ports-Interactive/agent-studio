// Old Viewer photos must survive review, upload rejection and a restart.
// Use only pictures from this repository and a disposable loopback service.
import assert from 'node:assert/strict';
import { createHash, randomUUID } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { testDevice } from './fixture.mjs';
import { oldViewer } from './handoff.mjs';

export function photo(name) {
  const bytes = readFileSync(new URL('../../../static/icons/' + name, import.meta.url));
  const common = { id: randomUUID(), name, mediaType: 'image/png' };
  const hash = createHash('sha256').update(bytes).digest('hex');
  return {
    inline: { ...common, data: bytes.toString('base64') },
    reference: { ...common, hash, bytes: bytes.length },
    hash,
  };
}
export function photoMessage(images) {
  return {
    id: randomUUID(),
    role: 'user',
    status: 'complete',
    createdAt: new Date().toISOString(),
    blocks: [{ type: 'markdown', text: 'Uploaded from the earlier Viewer' }],
    images,
  };
}

async function cached(page, id, first, second, ready) {
  return page.evaluate(
    async ({ id, first, second, ready }) => {
      if (location.hostname !== '127.0.0.1') throw Error('Expected disposable relay');
      const db = await new Promise((resolve, reject) => {
        const r = indexedDB.open('studio-gpui.relay', 1);
        r.onsuccess = () => resolve(r.result);
        r.onerror = () => reject(r.error);
      });
      try {
        const tx = db.transaction('workspace', 'readonly');
        const op = tx.objectStore('workspace').get(':chat:' + id);
        const bytes = await new Promise((resolve, reject) => {
          tx.oncomplete = () => resolve(op.result);
          tx.onabort = () => reject(tx.error);
        });
        if (!bytes) return false;
        const { base, local } = JSON.parse(new TextDecoder().decode(bytes));
        if (base.messages[0].images[0].hash !== first || (ready && local)) return false;
        const [a, b, c] = (local ?? base).messages.at(-1).images;
        return (
          a.hash === first &&
          !a.data &&
          (ready
            ? b.hash === second.hash && c.hash === second.hash && !b.data && !c.data
            : b.data === second.inline.data && c.data === second.inline.data && !b.hash && !c.hash)
        );
      } finally {
        db.close();
      }
    },
    { id, first: first.hash, second, ready },
  );
}

export async function photoCase({ page, server, call, login, chat }) {
  const host = testDevice(server);
  const first = photo('icon-192.png');
  const second = photo('apple-touch-icon.png');
  const current = chat('Legacy photo');
  current.messages.unshift(photoMessage([first.inline]));
  const { revision } = await host.call('v1/state/revision');
  await host.call('v1/state/patch', { revision, upsert: [current] });
  await call(page, 'poll');
  const prior = await oldViewer(
    page,
    server,
    current.id,
    'Legacy photo edited',
    true,
    (checkpoint, local) => {
      for (const row of [checkpoint, local]) {
        assert.deepEqual(row.messages[0].images[0], first.reference);
        row.messages[0].images = [first.inline];
      }
      local.messages.push(
        photoMessage([
          { ...first.inline, id: randomUUID() },
          second.inline,
          { ...second.inline, id: randomUUID(), name: 'Repeat.png' },
        ]),
      );
    },
  );
  const uploads = (photo) => server.counts.get('PUT /v1/images/' + photo.hash) ?? 0;
  const actor = async (mode = 'review') => JSON.parse(await call(page, 'handoff', mode));
  await prior.seed();
  const review = { ready: 3, skipped: 1 };
  assert.deepEqual(await actor(), review);
  await assert.rejects(actor('cancel'), /Conflict/);
  assert.equal(uploads(second), 0);
  assert.deepEqual(await actor(), review);
  assert.deepEqual(await actor('apply'), { chats: 1, drafts: 1, meta: true });
  await prior.unchanged();
  assert.equal(uploads(second), 0);
  assert.equal(await call(page, 'pending'), true);
  server.fault = 'refuse-picture-cache';
  try {
    await assert.rejects(call(page, 'poll'), /503/);
    assert.equal(uploads(first), 0);
    assert.equal(uploads(second), 1);
    assert.equal(await call(page, 'pending'), true);
    assert(
      await cached(page, current.id, first, second, false),
      'An unacknowledged photo must remain inline',
    );
    await prior.unchanged();
  } finally {
    server.fault = '';
  }
  assert.equal(await login(page), 'ready');
  await call(page, 'poll');
  await call(page, 'save');
  assert.equal(await call(page, 'pending'), false);
  assert(
    await cached(page, current.id, first, second, true),
    'A successful upload must convert all copies',
  );
  const saved = await prior.read();
  assert.equal(saved.title, prior.label);
  const [a, b, c] = saved.messages.at(-1).images;
  assert.equal(a.hash, first.hash);
  assert.deepEqual(b, second.reference);
  assert.equal(c.hash, second.hash);
  assert.equal(c.name, 'Repeat.png');
  assert.notEqual(b.id, c.id);
  assert(!a.data && !b.data && !c.data);
  assert.equal(await login(page), 'ready');
  await call(page, 'poll');
  assert.equal((await actor()).ready, 0);
  assert.equal(uploads(first), 0);
  assert.equal(uploads(second), 2);
  await prior.unchanged();
  assert.equal(server.counts.get('POST /v1/jobs'), undefined);
}
