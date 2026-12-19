// Two real same-run renames at an out-of-date revision. Neither a provider
// title nor a second deliberate edit may silently replace a chosen name.
import assert from 'node:assert/strict';
import { setTimeout as pause } from 'node:timers/promises';
import { eventually } from '../../../relay-client/tests/leases.mjs';

export async function renames(
  driver,
  { original, work, copies, read, host, before, settled, runs },
) {
  const { relay, page, desktop, until, press, shot, name, raw } = driver;
  const { id } = original;
  assert(original.messages[1]?.runId);
  const point = async () => {
    const frame = await until((s) => !s.panel && !s.saving, 'Return to conversation list');
    if (page && !frame.drawer) await press('open-nav');
    return until((s) => s.controls['open-' + id], 'Find the same answered conversation');
  };
  const editor = async () => {
    const visible = await point();
    if (visible.controls['actions-' + id]) {
      await press('actions-' + id);
    } else {
      assert(page);
      const [x, y, w, h] = visible.controls['open-' + id];
      await page.mouse.click(x + w / 2, y + h / 2, { button: 'right' });
    }
    await press('rename');
    await until((s) => s.panel && s.controls['save-panel'], 'Edit original title');
  };
  const names = async (suffix, next, generated) => {
    await editor();
    await pause(120);
    await raw(suffix);
    await pause(140);
    const barrier = relay.pauseMetadata(!!page, 'patch');
    try {
      await press('save-panel');
      await until(
        (s) => barrier.pending && !s.saving && !s.panel,
        'Keep the outgoing rename pending',
      );
      const current = await read(id);
      const { revision } = await host.call('v1/state/revision');
      const row = { ...current, title: next, titleStatus: 'generated' };
      if (generated) row.titleSource = { provider: 'codex', model: 'example' };
      else delete row.titleSource;
      await host.call('v1/state/patch', { revision, upsert: [row] });
      assert.equal((await read(id)).title, next);
    } finally {
      barrier.release();
    }
    await until(() => barrier.status === 409, 'Observe a genuine conditional rename conflict');
  };
  const stable = async (count, expected) => {
    // The local title can already be on disk while the 409 is still on its
    // way to the actor. Wait for the retried PATCH on the actual relay too.
    await eventually(async () => {
      const manifest = await host.call('v1/state/manifest');
      return Object.keys(manifest.chats).length === count && (await read(id)).title === expected;
    }, 'Commit the rebased rename on the relay');
    await (desktop?.until ?? until)(
      (s) => settled(s, count) && copies().find((c) => c.id === id)?.title === expected,
      'Persist the selected original title on Windows',
      30000,
    );
    // A completed upload invalidates the visible sync label on Connections.
    // It intentionally does not repaint idle chat rows on the phone.
    await point();
    await press('connections');
    await until(
      (s) => s.page === 'Connections' && settled(s, count),
      'Observe the completed sync on this device',
      30000,
    );
    await press('exit-connections');
    await until((s) => s.page === 'Chats', 'Return from Connections');
    assert.equal(copies().length, count - before + 1);
    const server = await read(id);
    assert.equal(server.title, expected);
    assert.equal(server.titleSource, undefined);
    assert.deepEqual(work(server), work(original));
    assert.deepEqual(runs, []);
  };

  const first = original.title + ' chosen';
  await names(' chosen', 'Provider suggestion ' + name, true);
  await stable(before, first);
  const other = 'Other name ' + name;
  await names(' again', other, false);
  await stable(before + 1, other);
  const copy = copies().find((chat) => chat.id !== id);
  assert(copy);
  assert.equal(copy.title, first + ' again (conflict copy)');
  assert.equal(copy.titleSource, undefined);
  assert.deepEqual(work(copy), work(original));
  const persisted = await read(copy.id);
  assert.equal(persisted.title, copy.title);
  assert.deepEqual(work(persisted), work(original));
  assert.equal(relay.counts.get('GET /v1/state') ?? 0, 0);
  if (page) {
    await page.reload();
    await until(
      (s) => s.ready && s.available === 4 && settled(s, before + 1),
      'Restore both deliberate names and the original reply',
      45000,
    );
  }
  await point();
  await until((s) => s.controls['open-' + copy.id], 'Show the recoverable title copy');
  await shot('renamed-branches');
  await stable(before + 1, other);
  console.log(name, 'passed deliberate rename against generated and competing manual titles');
}
