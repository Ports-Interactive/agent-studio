// Force an IndexedDB stamp conflict while a chat page is in flight, on
// the actual paired browser. Requests continue against the real 1.x relay.
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { setTimeout as pause } from 'node:timers/promises';
import { testDevice } from './fixture.mjs';

export async function pagingRace({ page, server, call, login, chat, open }) {
  const host = testDevice(server);
  const base = await call(page, 'count');
  const next = () => Array.from({ length: 3 }, (_, i) => chat('Relay page ' + i));
  const add = async (remove = []) => {
    const more = next();
    const { revision } = await host.call('v1/state/revision');
    await host.call('v1/state/patch', { revision, upsert: more, remove });
    return more;
  };
  const count = () => server.counts.get('POST /v1/state/chats') ?? 0;
  const full = () => server.counts.get('GET /v1/state') ?? 0;
  const prior = full();
  const peer = await open(page.context(), server);
  const first = await add();
  try {
    const one = async () => JSON.parse(await call(page, 'one_page'));
    const overlap = async (other) => {
      const gate = server.pauseMetadata(true, 'chats');
      const response = one();
      try {
        const start = Date.now();
        while (!gate.pending) {
          assert(Date.now() - start < 12000, 'Hold one incoming page');
          await pause(12);
        }
        await other();
      } finally {
        gate.release();
      }
      return response;
    };
    const draft = 'scratch:' + randomUUID();
    const save = async (text) => {
      await call(peer, 'edit', draft, text);
      await call(peer, 'save');
    };
    const requests = count();
    const seen = await one();
    assert.equal(seen.more, true);
    assert.equal(seen.upsert.length, 1);
    assert.equal(await call(page, 'count'), base + 1);
    assert.equal(await login(peer), 'ready');
    assert.equal(await call(peer, 'count'), base + 1);
    const result = await overlap(() => save('Other tab'));
    assert.deepEqual(result.remove, [], 'Unobserved page 2 was mistaken for a removal');
    assert.equal(result.more, true);
    assert.equal(result.upsert.length, 1);
    assert.equal(await call(page, 'count'), base + 2);
    assert.equal(await call(page, 'draft', draft), 'Other tab');
    assert.equal(await login(peer), 'ready');
    assert.equal(await call(peer, 'count'), base + 2);
    assert.equal(await call(page, 'poll'), 1);
    assert.equal(count() - requests, 3, 'Each of three pages should arrive once');
    assert.equal(await call(page, 'count'), base + 3);
    assert.equal(await login(peer), 'ready');
    const gone = first[0].id;
    const second = await add([gone]);
    const after = await overlap(() => save('Another edit'));
    assert.deepEqual(after.remove, [gone], 'A real deletion must win over a stale page cache');
    assert.equal(after.upsert.length, 1);
    assert.equal(await call(page, 'title', gone), undefined);
    assert.equal(await login(peer), 'ready');
    assert.equal(await call(peer, 'title', gone), undefined);
    assert.equal(await call(page, 'poll'), 2);
    assert.equal(await call(page, 'count'), base + 5);
    for (const row of second) assert.equal(await call(page, 'title', row.id), row.title);
    assert.equal(await call(page, 'draft', draft), 'Another edit');
    // The writer of a stale draft also must not erase a newer, unpublished
    // title on a chat it has never seen or turn it into a conflict copy.
    assert.equal(await login(peer), 'ready');
    const third = await add();
    const incoming = await one();
    const staged = third.find((v) => v.id === incoming.upsert[0]);
    assert(staged);
    staged.title = 'Edited on the latest page';
    await call(page, 'put', JSON.stringify(staged));
    await call(page, 'save');
    await save('From an older page');
    assert.equal(await call(peer, 'title', staged.id), staged.title);
    assert.equal(await call(peer, 'count'), base + 6);
    assert.equal(await login(page), 'ready');
    assert.equal(await call(page, 'title', staged.id), staged.title);
    assert.equal(await call(page, 'draft', draft), 'From an older page');
    assert.equal(await call(page, 'poll'), 2);
    assert.equal(await call(page, 'count'), base + 8);
    assert.equal(await call(page, 'pending'), false);
    assert.equal(await login(peer), 'ready');
    assert.equal(await call(peer, 'title', staged.id), staged.title);
    assert.equal(await call(peer, 'count'), base + 8);
    // Saving a different draft must not make the tab's very own previous
    // unpublished title look like a concurrent edit to the same chat.
    const own = { ...staged, title: 'First local title' };
    await call(page, 'put', JSON.stringify(own));
    await call(page, 'save');
    assert.equal(await login(peer), 'ready');
    await save('Still editing a draft');
    own.title = 'Second local title';
    await call(page, 'put', JSON.stringify(own));
    await call(page, 'save');
    assert.equal(
      await call(page, 'title', own.id),
      own.title,
      'Do not roll back to the earlier local edit',
    );
    assert.equal(
      await call(page, 'count'),
      base + 8,
      'A draft-only stamp change is not a chat conflict',
    );
    assert.equal(await call(page, 'draft', draft), 'Still editing a draft');
    await call(page, 'poll');
    // Positive control: independent edits to the same pending title must
    // still create a recoverable copy of the losing branch.
    const common = { ...own, title: 'Shared offline title' };
    const put = (p, value) => call(p, 'put', JSON.stringify(value));
    const persist = async (p, value) => {
      await put(p, value);
      await call(p, 'save');
    };
    await persist(page, common);
    assert.equal(await login(peer), 'ready');
    const left = { ...common, title: 'Original tab' };
    const right = { ...common, title: 'Other tab' };
    await put(page, left);
    await persist(peer, right);
    await call(page, 'save');
    assert.equal(await call(page, 'title', common.id), right.title);
    const copyTitle = left.title + ' (conflict copy)';
    const copy = await call(page, 'find_title', copyTitle);
    assert(copy && copy !== common.id);
    assert.equal(await call(page, 'count'), base + 9);
    assert.equal(await login(peer), 'ready');
    assert.equal(await call(peer, 'title', copy), copyTitle);
    await call(page, 'poll');
    assert.equal(await call(page, 'pending'), false);
    for (const [id, title] of [
      [copy, copyTitle],
      [common.id, right.title],
    ]) {
      const { chats } = await host.call('v1/state/chats', { ids: [id], full: [id] });
      assert.equal(chats[0].title, title);
      assert.equal(chats[0].messages[0].id, common.messages[0].id);
    }

    // An unpublished creation is cancelled before it can be sent. Neither
    // an older tab's scratch draft nor an online retry may resurrect it.
    const transient = chat('Removed offline');
    const edited = 'chat:' + transient.id;
    await put(page, transient);
    await call(page, 'edit', edited, 'Not for publication');
    await call(page, 'save');
    assert.equal(await login(peer), 'ready');
    assert.equal(await call(peer, 'draft', edited), 'Not for publication');
    await call(page, 'remove', transient.id);
    await call(page, 'save');
    await save('Deletion observed');
    assert.equal(await call(peer, 'title', transient.id), undefined);
    assert.equal(await call(peer, 'draft', edited), undefined);
    assert.equal(await call(peer, 'count'), base + 9);
    await call(peer, 'poll');
    assert.equal(await login(page), 'ready');
    assert.equal(await call(page, 'draft', edited), undefined);
    assert.equal(await call(page, 'title', transient.id), undefined);
    assert(!(transient.id in (await host.call('v1/state/manifest')).chats));

    // A saved tombstone for an already-published chat also stays pending
    // through concurrent writes and a logout-free restart.
    const remove = second[0].id;
    await call(page, 'remove', remove);
    await call(page, 'save');
    await save('Updated while deleting');
    assert.equal(await call(peer, 'title', remove), undefined);
    assert.equal(await call(peer, 'pending'), true);
    assert.equal(await login(page), 'ready');
    assert.equal(await call(page, 'title', remove), undefined);
    assert.equal(await call(page, 'pending'), true);
    await call(page, 'poll');
    assert.equal(await call(page, 'pending'), false);
    assert(!(remove in (await host.call('v1/state/manifest')).chats));

    // Validate independent and successive edits to the shared settings as
    // well. The relay still holds an earlier ancestor while both tabs edit.
    const instructions = async (p, claude, text) => {
      await call(p, 'update_instructions', claude, text);
      await call(p, 'save');
    };
    await instructions(page, false, 'Earlier guidance');
    assert.equal(await login(peer), 'ready');
    await instructions(page, false, 'Latest guidance');
    await save('Already cached metadata');
    assert.equal(await call(peer, 'instructions', false), 'Latest guidance');
    await instructions(page, false, 'Final guidance');
    await instructions(peer, true, 'Independent guidance');
    assert.equal(await login(page), 'ready');
    assert.equal(await call(page, 'instructions', false), 'Final guidance');
    assert.equal(await call(page, 'instructions', true), 'Independent guidance');
    await call(page, 'poll');
    const { meta } = await host.call('v1/state/meta');
    assert.equal(meta.codexInstructions, 'Final guidance');
    assert.equal(meta.claudeInstructions, 'Independent guidance');
    assert.equal(await call(page, 'pending'), false);
    // Also edit a real answered chat. The shared run ID must not turn
    // two independent renames into a silent last-write-wins update.
    const answered = { ...chat('Answered'), titleStatus: 'generated' };
    answered.messages[0].runId = randomUUID();
    await persist(page, answered);
    await call(page, 'poll');
    assert.equal(await login(peer), 'ready');
    const tabCount = await call(page, 'count');
    const localName = 'First deliberate rename';
    const otherName = 'Other deliberate rename';
    await put(page, { ...answered, title: localName });
    await persist(peer, { ...answered, title: otherName });
    await call(page, 'save');
    assert.equal(await call(page, 'title', answered.id), otherName);
    const recovered = await call(page, 'find_title', localName + ' (conflict copy)');
    assert(recovered && recovered !== answered.id);
    assert.equal(await call(page, 'count'), tabCount + 1);
    await call(page, 'poll');
    assert.equal(await login(peer), 'ready');
    assert.equal(await call(peer, 'title', recovered), localName + ' (conflict copy)');
    const restored = await host.call('v1/state/chats', { ids: [recovered], full: [recovered] });
    assert.equal(restored.chats[0].messages[0].runId, answered.messages[0].runId);
    assert.equal(restored.chats[0].messages[0].status, 'complete');
    assert.equal(full(), prior);
  } finally {
    await peer.close();
  }
}
