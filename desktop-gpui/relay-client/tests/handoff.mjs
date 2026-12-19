// Populate the old Viewer's exact public record shapes in a *fresh* Playwright
// context served on a disposable loopback port. Never open an installed profile.
import { randomUUID } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import assert from 'node:assert/strict';
import { testDevice } from './fixture.mjs';

const session = 'agent-studio.browser-session-change';
// Exercise the production Svelte store and serializer without bundling
// application startup, side effects or real workspace data.
export function oldSource() {
  const script = (file) =>
    readFileSync(new URL('../../../src/lib/' + file, import.meta.url), 'utf8');
  const section = (source, first, after) => {
    const begin = source.indexOf(first);
    const end = source.indexOf(after, begin);
    assert(begin >= 0 && end > begin, 'Find the 1.x storage implementation');
    return source.slice(begin, end);
  };
  const workspace = script('browser-workspace.ts');
  return stripTypeScriptTypes(
    [
      script('browser-store.ts'),
      section(workspace, 'const scopePrefix =', '// The unscoped copy'),
      section(workspace, 'const indexKey =', 'export const browserChatOrder'),
      section(
        workspace,
        'export async function saveBrowserWorkspace(',
        '// A saved browser snapshot',
      ),
      section(script('light-chats.ts'), 'const heavy =', 'export function restoreMessage('),
    ].join('\n'),
  );
}
async function rows(page, origin, entries, mode) {
  return page.evaluate(
    async ({ origin, entries, mode }) => {
      if (location.origin !== origin || location.hostname !== '127.0.0.1')
        throw Error('Expected disposable loopback origin');
      const database = await new Promise((resolve, reject) => {
        const open = indexedDB.open('agent-studio', 1);
        open.onupgradeneeded = () => open.result.createObjectStore('private-workspaces');
        open.onsuccess = () => resolve(open.result);
        open.onerror = () => reject(open.error);
      });
      try {
        return await new Promise((resolve, reject) => {
          const tx = database.transaction(
            'private-workspaces',
            mode === 'check' ? 'readonly' : 'readwrite',
          );
          const store = tx.objectStore('private-workspaces');
          const reads = [];
          for (const [key, expected] of entries) {
            if (mode === 'put') store.put(expected, key);
            else if (mode === 'drop') store.delete(key);
            else reads.push([store.get(key), expected]);
          }
          tx.oncomplete = () =>
            resolve(reads.every(([request, value]) => request.result === value));
          tx.onabort = () => reject(tx.error);
        });
      } finally {
        database.close();
      }
    },
    { origin, entries, mode },
  );
}

export async function oldViewer(
  page,
  server,
  id,
  label = 'Saved in 1.x',
  reference = false,
  adapt = null,
) {
  const host = testDevice(server);
  const read = async () => (await host.call('v1/state/chats', { ids: [id], full: [id] })).chats[0];
  const [{ instanceId, workspaceId, revision }, { meta }, base] = await Promise.all([
    host.call('v1/state/revision'),
    host.call('v1/state/meta'),
    read(),
  ]);
  assert.equal(base.id, id);
  assert.equal(workspaceId, 'owner');
  const key =
    'agent-studio.private-workspace.v1:' +
    encodeURIComponent(JSON.stringify([server.origin, workspaceId, instanceId]));
  const active = JSON.stringify({ workspaceId, nonce: randomUUID() });
  const draft = 'Unpublished draft ' + label;
  const draftFile = JSON.stringify({
    version: 1,
    drafts: [{ key: 'chat:' + id, text: draft, updatedAt: Date.now() }],
  });
  const index = {
    version: 3,
    ...meta,
    codexInstructions: 'Updated ' + label,
    queuedMessages: [{ id: randomUUID(), conversationId: id, text: 'Never submit' }],
    chats: [id],
    unpublished: { meta: true, chats: [id] },
    pages: true,
  };
  const previous = {
    url: server.origin,
    instanceId,
    base: { ...meta, conversations: [structuredClone(base)] },
    revisions: { revision },
  };
  const local = { ...structuredClone(base), title: label };
  adapt?.(previous.base.conversations[0], local);
  const entries = [
    [key + ':index', JSON.stringify(index)],
    [key + ':chat:' + id, JSON.stringify(local)],
    [key + ':sync', JSON.stringify(previous)],
  ];
  const signal = async (different = false) =>
    page.evaluate(
      ([key, value]) => localStorage.setItem(key, value),
      [
        session,
        different ? JSON.stringify({ workspaceId: randomUUID(), nonce: randomUUID() }) : active,
      ],
    );
  const seed = async () => {
    await signal();
    if (reference) {
      const actual = await page.evaluate(
        async ({ local, previous, workspaceId, index, key }) => {
          if (location.origin !== previous.url || location.hostname !== '127.0.0.1')
            throw new Error('Expected disposable loopback origin');
          const {
            saveBrowserWorkspace,
            browserWorkspaceStore: store,
            browserScopeKey,
            lightChat,
          } = await import('/legacy.js');
          if (browserScopeKey({ ...previous, workspaceId }) !== key)
            throw new Error('Wrong legacy scope');
          const { chats, unpublished, pages, ...meta } = index;
          const light = (c) => lightChat(c, undefined, pages);
          await saveBrowserWorkspace(
            store,
            key,
            { ...meta, conversations: [local] },
            undefined,
            () => true,
            light,
            unpublished,
            pages,
          );
          previous.base.conversations = previous.base.conversations.map(light);
          await store.put([[key + ':sync', JSON.stringify(previous)]]);
          return [JSON.stringify(light(local)), JSON.stringify(previous)];
        },
        { local, previous, workspaceId, index, key },
      );
      entries[1][1] = actual[0];
      entries[2][1] = actual[1];
    } else await rows(page, server.origin, entries, 'put');
    await page.evaluate(
      ([key, value]) => localStorage.setItem(key, value),
      [key + ':drafts', draftFile],
    );
  };
  const unchanged = async () => {
    assert(await rows(page, server.origin, entries, 'check'));
    assert(
      await page.evaluate(
        ([session, signal, key, expected]) =>
          localStorage.getItem(session) === signal && localStorage.getItem(key) === expected,
        [session, active, key + ':drafts', draftFile],
      ),
    );
  };
  const change = async () =>
    rows(
      page,
      server.origin,
      [[key + ':chat:' + id, JSON.stringify({ ...local, title: 'Another tab' })]],
      'put',
    );
  const quota = async () =>
    page.evaluate(() => {
      const put = IDBObjectStore.prototype.put;
      IDBObjectStore.prototype.put = function (value, key) {
        if (this.transaction.db.name === 'studio-gpui.relay' && key === ':index') {
          IDBObjectStore.prototype.put = put;
          throw new DOMException('Synthetic rollback', 'QuotaExceededError');
        }
        return put.call(this, value, key);
      };
    });
  return { seed, signal, unchanged, change, quota, read, label, draft, base };
}

export async function handoffCase({ page, server, id, call, login, open }) {
  const actor = async (mode = 'review') => JSON.parse(await call(page, 'handoff', mode));
  const old = await oldViewer(page, server, id, 'Saved in 1.x', true);
  const key = 'chat:' + id;
  const original = async () => {
    assert.equal(await call(page, 'title', id), old.base.title);
    assert.equal(await call(page, 'draft', key), undefined);
    assert.equal((await old.read()).title, old.base.title);
    assert.equal(await call(page, 'pending'), false);
  };
  const nothing = { ready: 0, skipped: 0 };
  assert.deepEqual(await actor(), nothing);
  await old.signal();
  assert.deepEqual(await actor(), nothing);
  assert(
    await page.evaluate(
      async () =>
        !indexedDB.databases ||
        !(await indexedDB.databases()).some((entry) => entry.name === 'agent-studio'),
    ),
  );
  await old.seed();
  await old.signal(true);
  assert.deepEqual(await actor(), nothing);
  await old.signal();
  const expected = { ready: 3, skipped: 1 };
  assert.deepEqual(await actor(), expected);
  await original();
  await old.unchanged();
  await old.signal(true);
  await assert.rejects(actor('apply'), /Conflict/);
  await original();
  await old.signal();
  assert.deepEqual(await actor(), expected);
  await old.change();
  await assert.rejects(actor('apply'), /Conflict/);
  await original();
  await old.seed();
  // A second GPUI tab can durably write a draft without reaching the
  // server yet. Refuse an obsolete review, follow the cache transaction
  // and allow the user to review again without a sign-out or page reload.
  const peer = await open(page.context(), server);
  try {
    assert.equal(await login(peer), 'ready');
    const scratch = 'scratch:' + randomUUID();
    const edit = 'Keep the newer tab';
    assert.deepEqual(await actor(), expected);
    await call(peer, 'edit', scratch, edit);
    await call(peer, 'save');
    await assert.rejects(actor('apply'), /Conflict/);
    await old.unchanged();
    await original();
    await call(page, 'poll');
    assert.equal(await call(page, 'draft', scratch), edit);
    assert.deepEqual(await actor(), expected);
    await original();
  } finally {
    await peer.close();
  }
  for (const [mode, reason] of [
    ['cancel', /Conflict/],
    ['reject', /InvalidResponse/],
  ]) {
    assert.deepEqual(await actor(), expected);
    await assert.rejects(actor(mode), reason);
    await original();
    await old.unchanged();
  }
  assert.deepEqual(await actor(), expected);
  await old.quota();
  await assert.rejects(actor('apply'), /Storage/);
  await original();
  assert.equal(await login(page), 'ready');
  await call(page, 'poll');
  await call(page, 'save');
  await original();
  assert.deepEqual(await actor(), expected);
  assert.deepEqual(await actor('apply'), { chats: 1, drafts: 1, meta: true });
  assert.equal(await call(page, 'pending'), true);
  assert.equal(await call(page, 'title', id), old.label);
  assert.equal(await call(page, 'draft', key), old.draft);
  // A restart after the local transaction must resume the pending edit.
  assert.equal(await login(page), 'ready');
  assert.equal(await call(page, 'pending'), true);
  await call(page, 'poll');
  await call(page, 'save');
  assert.equal((await old.read()).title, old.label);
  assert.deepEqual((await old.read()).messages, old.base.messages);
  const { meta } = await testDevice(server).call('v1/state/meta');
  assert.equal(meta.codexInstructions, 'Updated ' + old.label);
  assert.equal(meta.queuedMessages?.length ?? 0, 0);
  assert.equal((await actor()).ready, 0);
  await old.unchanged();
  assert.equal(server.counts.get('POST /v1/jobs'), undefined);
}
