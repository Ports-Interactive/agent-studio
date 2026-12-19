// Exercise a relay without image or draft endpoints, then upgrade it in
// place without changing its identity, pairing key or stored workspace.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { setTimeout as pause } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { testDevice } from '../../../relay-client/tests/fixture.mjs';
import { eventually } from '../../../relay-client/tests/leases.mjs';

const label = (name) => 'Message on an older relay from ' + name;
const target = (saved, name) =>
  saved().chats.find((c) => c.messages[0]?.blocks.some((b) => b.text === label(name)));
const calls = (relay, key) => relay.counts.get(key) ?? 0;
const drafts = (relay) => calls(relay, 'POST /v1/drafts/write');
const writes = (relay, hash) => calls(relay, 'PUT /v1/images/' + hash);

export async function prepareVersions({ relay, press, send, attachments, until }) {
  const empty = async () => {
    await press('nav-add');
    await until((s) => !s.messages && !s.draft && !s.attachments, 'New text conversation');
  };
  if (!process.argv.includes('--web-only')) {
    await attachments();
    await empty();
  }
  for (const name of ['chromium', 'webkit']) {
    if (name === 'webkit') await empty();
    await send(label(name));
    await until(
      (s) => s.messages === 2 && !s.saving && s.outcome === 'complete',
      'Retain text conversation',
    );
  }
  relay.fault = 'old-storage';
}

export async function desktopVersions({ relay, press, saved, shot, until }) {
  const { call } = testDevice(relay);
  const rows = saved().chats;
  const photo = rows.find((c) => c.messages[0]?.images?.length);
  const hash = photo.messages[0].images[0].hash;
  const ids = ['chromium', 'webkit'].map((name) => target(saved, name).id);
  await press('connections');
  await until(
    (s) => s.sync.held && !s.sync.error && !s.saving && s.sync.left === 1,
    'Show one local image hold',
    30000,
  );
  const before = (await call('v1/state/manifest')).chats;
  assert.deepEqual(Object.keys(before).sort(), ids.sort());
  assert(!before[photo.id]);
  assert.equal(writes(relay, hash), 0);
  assert.equal(drafts(relay), 0);
  await shot('desktop-old-images');
  relay.fault = 'normal';
  await until(
    (s) => s.sync.synced && !s.sync.held && !s.sync.error && !s.sync.left && !s.saving,
    'Resume held upload on relay upgrade',
    30000,
  );
  const after = (await call('v1/state/manifest')).chats;
  assert.deepEqual(Object.keys(after).sort(), rows.map((c) => c.id).sort());
  assert.equal(writes(relay, hash), 1);
  assert.deepEqual((await call('v1/images/missing', { hashes: [hash] })).missing, []);
  await press('exit-connections');
  await until((s) => s.page === 'Chats', 'Return to chats');
  console.log('desktop passed image hold with unrelated chat sync and in-place relay upgrade');
}

// Read one synthetic draft row in the disposable browser context. Only a
// boolean crosses the page boundary.
async function stored(page, id, text) {
  return page.evaluate(
    async ({ id, text }) => {
      const cache = await new Promise((resolve, reject) => {
        const open = indexedDB.open('studio-gpui.relay', 1);
        open.onsuccess = () => resolve(open.result);
        open.onerror = () => reject(open.error);
      });
      try {
        return await new Promise((resolve, reject) => {
          const tx = cache.transaction('workspace', 'readonly');
          const item = tx.objectStore('workspace').get(':draft:chat:' + id);
          tx.oncomplete = () =>
            resolve(
              Boolean(item.result) &&
                JSON.parse(new TextDecoder().decode(item.result)).text === text,
            );
          tx.onabort = () => reject(tx.error);
        });
      } finally {
        cache.close();
      }
    },
    { id, text },
  );
}

export async function viewerVersions({
  relay,
  name,
  page,
  desktop,
  press,
  shot,
  until,
  state,
  type,
}) {
  const { call } = testDevice(relay);
  const chat = target(desktop.saved, name);
  assert(chat && chat.messages.length === 2);
  await desktop.press('open-' + chat.id);
  await desktop.until(
    (s) => !s.saving && s.messages === 2 && !s.draft,
    'Select corresponding native chat',
  );
  const open = async () => {
    await until(
      (s) => s.ready && s.models > 0 && s.available === 4 && s.chats >= 2 && s.controls['open-nav'],
      'Receive text on legacy relay',
      45000,
    );
    await press('open-nav');
    await until((s) => s.drawer && s.controls['open-' + chat.id], 'Show shared text chat');
    await press('open-' + chat.id);
    await until((s) => !s.drawer && s.messages === 2 && s.models > 0, 'Read shared text chat');
  };
  await open();
  const prior = drafts(relay);
  const text = 'Local draft from ' + name;
  await type(text);
  const end = Date.now() + 15000;
  while (!(await stored(page, chat.id, text))) {
    assert(Date.now() < end, 'Save a local draft while the server lacks draft support');
    await pause(80);
  }
  await page.reload();
  await open();
  await until((s) => s.draft === text.length && !s.failedSave, 'Reload unpublished draft');
  assert.equal(drafts(relay), prior);
  const asset = name === 'chromium' ? 'icon-512.png' : 'apple-touch-icon.png';
  const path = fileURLToPath(new URL('../../../../static/icons/' + asset, import.meta.url));
  const hash = createHash('sha256').update(readFileSync(path)).digest('hex');
  if ((await state()).controls.expand) await press('expand');
  const picker = page.waitForEvent('filechooser', { timeout: 8500 });
  await press('attach-image');
  await (await picker).setFiles(path);
  await until((s) => s.attachments === 1 && !s.uploads, 'Attach one local image');
  const missing = calls(relay, 'POST /v1/images/missing');
  await press('submit');
  await until(
    (s) =>
      s.warning &&
      !s.uploads &&
      s.attachments === 1 &&
      s.draft === text.length &&
      !s.running &&
      s.messages === 2,
    'Keep draft and attachment after unavailable image storage',
  );
  assert.equal(writes(relay, hash), 0);
  assert.equal(calls(relay, 'POST /v1/images/missing'), missing);
  assert.equal(drafts(relay), prior);
  await shot('old-images');
  relay.fault = 'normal';
  await desktop.until(
    (s) => s.draft === text.length && !s.saving,
    'Publish the recovered draft on upgrade',
    30000,
  );
  assert(drafts(relay) > prior);
  const restore = process.argv.includes('--draft-store');
  if (restore) relay.snapshotDrafts();
  await press('submit');
  await until(
    (s) =>
      s.outcome === 'complete' &&
      s.messages === 4 &&
      !s.running &&
      !s.saving &&
      !s.attachments &&
      !s.draft,
    'Send the same attachment after upgrade',
    30000,
  );
  await desktop.until(
    (s) => s.messages === 4 && !s.running && !s.draft && !s.saving && s.outcome === 'complete',
    'Receive exactly one reply',
    30000,
  );
  assert.equal(writes(relay, hash), 1);
  const row = target(desktop.saved, name);
  assert.equal(row.messages[2].blocks[0].text, text);
  assert.equal(row.messages[2].images[0].hash, hash);
  assert.deepEqual((await call('v1/images/missing', { hashes: [hash] })).missing, []);
  await shot('upgraded-images');
  if (restore) {
    const key = 'chat:' + chat.id;
    const read = async () =>
      (await call('v1/drafts/read', { since: 0 })).drafts.find((d) => d.key === key);
    const receipt = await eventually(async () => {
      const draft = await read();
      return draft?.cleared && draft;
    }, 'Receive the sent draft clear');
    assert.equal(receipt.text, undefined);
    for (const scenario of ['backup', 'empty']) {
      const start = drafts(relay);
      await relay.resetDrafts(scenario);
      await eventually(async () => {
        const draft = await read();
        return draft?.cleared && draft.updatedAt === receipt.updatedAt;
      }, 'Restore the acknowledged clear after a draft store ' + scenario);
      // Either writer can restore the old store. Let both devices observe
      // the receipt and then prove that ordinary polls stop writing.
      const idle = async () => {
        const current = calls(relay, 'GET /v1/state/revision');
        await eventually(
          () => calls(relay, 'GET /v1/state/revision') >= current + 5,
          'Receive later relay polls on the reopened store',
        );
      };
      await idle();
      const after = drafts(relay);
      assert(after > start);
      await desktop.until(
        (s) => !s.draft && !s.saving && s.outcome === 'complete',
        'Keep desktop clear',
      );
      await until((s) => !s.draft && !s.failedSave && s.messages === 4, 'Keep phone clear');
      await idle();
      assert.equal(drafts(relay), after, 'Acknowledged clears must stop publishing');
      assert.deepEqual(await read(), receipt);
      assert.equal(await stored(page, chat.id, text), false);
      assert.equal((await state()).draft, 0);
      assert.equal(target(desktop.saved, name).messages.length, 4);
    }
    console.log(name, 'passed draft backup rollback, replacement, clear and idle polls');
  }
  console.log(
    name,
    'passed draft reload, image retention and remote execution after in-place upgrade',
  );
}
