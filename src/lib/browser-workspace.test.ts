import { expect, it } from 'vitest';
import { initialWorkspace, type Conversation } from './domain';
import { sharedWorkspace } from './sync';
import {
  BrowserWorkspaceStorageError,
  adoptBrowserStorage,
  browserScopeKey,
  browserWorkspaceFromServer,
  clearBrowserWorkspace,
  discardOtherBrowserWorkspaces,
  keepDraftImage,
  pruneDraftImages,
  readBrowserIndex,
  readBrowserWorkspace,
  readDraftImage,
  saveBrowserWorkspace,
  type BrowserWorkspaceStore,
} from './browser-workspace';

export function memoryStorage(): Storage {
  const data = new Map<string, string>();
  return {
    get length() {
      return data.size;
    },
    clear: () => data.clear(),
    getItem: (key) => data.get(key) ?? null,
    key: (index) => [...data.keys()][index] ?? null,
    removeItem: (key) => {
      data.delete(key);
    },
    setItem: (key, value) => {
      data.set(key, String(value));
    },
  };
}
function memoryStore() {
  const data = new Map<string, any>();
  const store: BrowserWorkspaceStore = {
    get: async (keys) => keys.map((key) => data.get(key)),
    snapshot: async (keys, prefix) => ({
      values: keys.map((key) => data.get(key)),
      entries: [...data].filter(([key]) => key.startsWith(prefix)),
    }),
    put: async (entries, current = () => true) => {
      if (!current()) return false;
      for (const [key, value] of entries) data.set(key, value);
      return true;
    },
    update: async (change, current = () => true) => {
      if (!current()) return;
      const { put = [], remove = [] } = change([...data.keys()]);
      for (const key of remove) data.delete(key);
      for (const [key, value] of put) data.set(key, value);
    },
  };
  return { store, data };
}
const scope = { url: 'https://relay.example.com', workspaceId: 'owner', instanceId: 'original' };
const key = browserScopeKey(scope);
const checkpoint = (workspace = initialWorkspace()) =>
  JSON.stringify({ ...scope, base: sharedWorkspace(workspace) });

it('moves caches that earlier releases kept in localStorage into the store, keeping drafts there', async () => {
  const storage = memoryStorage();
  const { store, data } = memoryStore();
  const workspace = initialWorkspace();
  workspace.fleet.computers.push({ id: crypto.randomUUID(), name: 'Saved computer' });
  storage.setItem(key, JSON.stringify(workspace));
  storage.setItem(`${key}:sync`, checkpoint(workspace));
  storage.setItem(`${key}:backup`, 'backup');
  storage.setItem(`${key}:drafts`, 'drafts');
  storage.setItem(`${key}:usage`, 'usage');
  storage.setItem('agent-studio.installation', 'installation');
  await adoptBrowserStorage(store, storage);
  expect([...data.keys()].sort()).toEqual([key, `${key}:backup`, `${key}:sync`]);
  expect(data.get(`${key}:backup`)).toBe('backup');
  expect(
    [`${key}:drafts`, `${key}:usage`, 'agent-studio.installation'].map((item) =>
      storage.getItem(item),
    ),
  ).toEqual(['drafts', 'usage', 'installation']);
  expect(storage.length).toBe(3);
  expect((await readBrowserWorkspace(store, scope))?.workspace.fleet.computers[0].name).toBe(
    'Saved computer',
  );
});

it('never replaces stored data with an older localStorage copy or splits a snapshot from its checkpoint', async () => {
  const storage = memoryStorage();
  const { store, data } = memoryStore();
  data.set(`${key}:sync`, 'newer checkpoint');
  storage.setItem(key, 'older workspace');
  storage.setItem(`${key}:sync`, 'older checkpoint');
  storage.setItem(`${key}:backup`, 'older backup');
  await adoptBrowserStorage(store, storage);
  expect(Object.fromEntries(data)).toEqual({
    [`${key}:sync`]: 'newer checkpoint',
    [`${key}:backup`]: 'older backup',
  });
  expect(storage.length).toBe(0);
});

it('moves legacy browser data only into the owner scope of the same relay instance', async () => {
  const storage = memoryStorage();
  const { store, data } = memoryStore();
  const workspace = initialWorkspace();
  workspace.fleet.computers.push({ id: crypto.randomUUID(), name: 'Owner computer' });
  storage.setItem('agent-studio.browser.v1', JSON.stringify(workspace));
  storage.setItem('agent-studio.browser-sync', checkpoint(workspace));
  storage.setItem('agent-studio.browser-backup', 'backup');
  await adoptBrowserStorage(store, storage);
  expect(storage.length).toBe(0);
  for (const other of [
    { ...scope, workspaceId: crypto.randomUUID() },
    { ...scope, instanceId: 'replaced' },
    { ...scope, url: 'https://another.example.com' },
  ])
    expect(await readBrowserWorkspace(store, other)).toBeUndefined();
  expect((await readBrowserWorkspace(store, scope))?.workspace.fleet.computers[0].name).toBe(
    'Owner computer',
  );
  // Damaged legacy data stays unmoved until an accepted identity discards it.
  data.clear();
  storage.setItem('agent-studio.browser.v1', '{damaged');
  storage.setItem('agent-studio.browser-sync', checkpoint(workspace));
  await adoptBrowserStorage(store, storage);
  expect(data.size).toBe(0);
  await discardOtherBrowserWorkspaces(store, storage, scope);
  expect(storage.length).toBe(0);
});

it('clears previous private caches, backups and drafts without clearing browser installation identity', async () => {
  const storage = memoryStorage();
  const { store, data } = memoryStore();
  const other = { ...scope, workspaceId: crypto.randomUUID() };
  for (const current of [scope, other]) {
    for (const suffix of ['', ':sync', ':backup'])
      data.set(`${browserScopeKey(current)}${suffix}`, '{}');
    storage.setItem(`${browserScopeKey(current)}:drafts`, '{}');
    storage.setItem(`${browserScopeKey(current)}:usage`, '{}');
  }
  // A copy an earlier release saved in localStorage leaves with its workspace too.
  storage.setItem(browserScopeKey(scope), '{}');
  storage.setItem('agent-studio.installation', 'installation');
  await discardOtherBrowserWorkspaces(store, storage, other);
  expect([...data.keys()]).toEqual(
    ['', ':sync', ':backup'].map((suffix) => `${browserScopeKey(other)}${suffix}`),
  );
  expect(storage.getItem(browserScopeKey(scope))).toBeNull();
  for (const suffix of [':drafts', ':usage']) {
    expect(storage.getItem(`${browserScopeKey(scope)}${suffix}`)).toBeNull();
    expect(storage.getItem(`${browserScopeKey(other)}${suffix}`)).toBe('{}');
  }
  await clearBrowserWorkspace(store, storage, other);
  expect(data.size).toBe(0);
  expect(storage.length).toBe(1);
  expect(storage.getItem('agent-studio.installation')).toBe('installation');
});

it('keeps the images unsent drafts name beside the workspace, and lets go of the others', async () => {
  const storage = memoryStorage();
  const { store, data } = memoryStore();
  const other = { ...scope, workspaceId: crypto.randomUUID() };
  const image = (digit: string) => ({
    id: crypto.randomUUID(),
    name: 'photo.jpg',
    mediaType: 'image/jpeg',
    hash: digit.repeat(64),
    bytes: 3,
  });
  const [typed, alone, sent] = ['a', 'b', 'c'].map(image);
  const drafts = [
    { key: 'chat:a', text: 'Look at this', images: [typed], updatedAt: 2 },
    { key: 'chat:b', text: '', images: [alone, typed], updatedAt: 1 },
  ];
  const name = (list: unknown[]) =>
    storage.setItem(`${key}:drafts`, JSON.stringify({ version: 1, drafts: list }));
  const bytes = new Uint8Array([1, 2, 3]).buffer;
  const keep = (hash: string, to = scope, current = true) =>
    keepDraftImage(store, browserScopeKey(to), hash, bytes, () => current);
  const kept = (to = scope) =>
    [typed, alone, sent].map(
      ({ hash }) => data.has(`${browserScopeKey(to)}:draft-image:${hash}`),
    );
  name([...drafts, { key: 'chat:c', text: 'Sent', images: [sent], updatedAt: 3 }]);
  data.set(`${key}:sync`, checkpoint());
  for (const { hash } of [typed, alone, sent]) expect(await keep(hash)).toBe(true);
  expect(await readDraftImage(store, key, typed.hash)).toEqual(bytes);
  await pruneDraftImages(store, storage, key);
  expect(kept()).toEqual([true, true, true]);
  // Sent, its draft is gone, and the image with it. Another draft's copy of one stays.
  name(drafts);
  await pruneDraftImages(store, storage, key);
  expect(kept()).toEqual([true, true, false]);
  expect(await readDraftImage(store, key, sent.hash)).toBeUndefined();
  name(drafts.slice(1));
  await pruneDraftImages(store, storage, key);
  expect(kept()).toEqual([true, true, false]);
  // Drafts that cannot be read may name any of them.
  storage.setItem(`${key}:drafts`, '{damaged');
  await pruneDraftImages(store, storage, key);
  expect(kept()).toEqual([true, true, false]);
  // Nothing else of the workspace goes, nor does another's image with this one's.
  expect(data.has(`${key}:sync`)).toBe(true);
  await keep(sent.hash, other);
  storage.removeItem(`${key}:drafts`);
  await pruneDraftImages(store, storage, key);
  expect([kept(), kept(other)]).toEqual([
    [false, false, false],
    [false, false, true],
  ]);

  // A session that ended keeps nothing more, the next start lets go of what a closed page left,
  // and signing out takes all of it.
  expect(await keep(typed.hash, scope, false)).toBe(false);
  name(drafts.slice(0, 1));
  for (const { hash } of [typed, alone]) await keep(hash);
  await discardOtherBrowserWorkspaces(store, storage, scope);
  expect([kept(), kept(other)]).toEqual([
    [true, false, false],
    [false, false, false],
  ]);
  await clearBrowserWorkspace(store, storage, scope);
  expect(data.size).toBe(0);
});

it('preserves damaged authenticated snapshots and checkpoints instead of overwriting local data', async () => {
  for (const broken of ['workspace', 'checkpoint', 'missing-checkpoint']) {
    const { store, data } = memoryStore();
    data.set(key, broken === 'workspace' ? '{damaged' : JSON.stringify(initialWorkspace()));
    if (broken !== 'missing-checkpoint')
      data.set(`${key}:sync`, broken === 'checkpoint' ? '{damaged' : checkpoint());
    const before = new Map(data);
    await expect(readBrowserWorkspace(store, scope)).rejects.toThrow(BrowserWorkspaceStorageError);
    expect(data).toEqual(before);
  }
});

const chat = (title: string) => ({
  id: crypto.randomUUID(),
  title,
  createdAt: '2026-09-26',
  updatedAt: '2026-09-26',
  settings: { provider: 'codex' as const, model: '', reasoning: '' as const, instructions: '' },
  messages: [],
});

it('writes one conversation per save and reads the workspace back whole', async () => {
  const { store, data } = memoryStore();
  const workspace = initialWorkspace();
  workspace.conversations.push(chat('First'), chat('Second'));
  const [first, second] = workspace.conversations;
  data.set(`${key}:sync`, checkpoint());
  await saveBrowserWorkspace(store, key, workspace, undefined, () => true);
  expect([...data.keys()].sort()).toEqual(
    [`${key}:index`, `${key}:chat:${first.id}`, `${key}:chat:${second.id}`, `${key}:sync`].sort(),
  );
  // A streamed reply's checkpoint rewrites its own conversation, and nothing else.
  const untouched = data.get(`${key}:chat:${second.id}`);
  first.title = 'Renamed';
  await saveBrowserWorkspace(store, key, workspace, [first], () => true);
  expect(JSON.parse(data.get(`${key}:chat:${first.id}`)!).title).toBe('Renamed');
  expect(data.get(`${key}:chat:${second.id}`)).toBe(untouched);
  // The index never carries the conversations themselves.
  expect(data.get(`${key}:index`)).not.toContain('Renamed');
  const read = await readBrowserWorkspace(store, scope);
  expect(read?.workspace.conversations.map((c) => c.title)).toEqual(['Renamed', 'Second']);
  expect(read?.workspace).not.toHaveProperty('chats');
});

it('saves what this device has not published with its copy, and reads it back', async () => {
  const { store, data } = memoryStore();
  const workspace = initialWorkspace();
  workspace.conversations.push(chat('Edited here'), chat('Received'));
  const [edited] = workspace.conversations;
  data.set(`${key}:sync`, checkpoint());
  // Not known, it is left out, and the next start counts every conversation as changed.
  await saveBrowserWorkspace(store, key, workspace, undefined, () => true);
  expect((await readBrowserWorkspace(store, scope))?.unpublished).toBeUndefined();
  // Written with the conversation it names, in one transaction.
  await saveBrowserWorkspace(store, key, workspace, [edited], () => true, undefined, {
    chats: [edited.id],
    meta: false,
  });
  const read = await readBrowserWorkspace(store, scope);
  expect(read?.unpublished).toEqual({ chats: [edited.id], meta: false });
  expect(read?.workspace).not.toHaveProperty('unpublished');
  expect(read?.workspace.conversations.map((c) => c.title)).toEqual(['Edited here', 'Received']);
  // A damaged record counts as not known, never as nothing changed.
  const index = JSON.parse(data.get(`${key}:index`)!);
  data.set(`${key}:index`, JSON.stringify({ ...index, unpublished: { chats: 'all' } }));
  expect((await readBrowserWorkspace(store, scope))?.unpublished).toBeUndefined();
});

it('removes a deleted conversation and never writes past a changed session', async () => {
  const { store, data } = memoryStore();
  const workspace = initialWorkspace();
  workspace.conversations.push(chat('First'), chat('Second'));
  const [first, second] = workspace.conversations;
  data.set(`${key}:sync`, checkpoint());
  await saveBrowserWorkspace(store, key, workspace, undefined, () => true);
  workspace.conversations = [first];
  await saveBrowserWorkspace(store, key, workspace, [], () => true);
  expect(data.has(`${key}:chat:${second.id}`)).toBe(false);
  expect((await readBrowserWorkspace(store, scope))?.workspace.conversations).toHaveLength(1);
  // A save queued by a session that has ended writes nothing.
  workspace.conversations = [];
  await saveBrowserWorkspace(store, key, workspace, undefined, () => false);
  expect(data.has(`${key}:chat:${first.id}`)).toBe(true);
});

it('reads a copy an earlier release wrote whole and replaces it on the next save', async () => {
  const { store, data } = memoryStore();
  const workspace = initialWorkspace();
  workspace.conversations.push(chat('From the old cache'));
  data.set(key, JSON.stringify(workspace));
  data.set(`${key}:sync`, checkpoint());
  const read = await readBrowserWorkspace(store, scope);
  expect(read?.workspace.conversations.map((c) => c.title)).toEqual(['From the old cache']);
  await saveBrowserWorkspace(store, key, read!.workspace, undefined, () => true);
  expect(data.has(key)).toBe(false);
  expect((await readBrowserWorkspace(store, scope))?.workspace.conversations).toHaveLength(1);
});

it('opens a conversation whose entry another tab removed as the checkpoint holds it', async () => {
  const { store, data } = memoryStore();
  const workspace = initialWorkspace();
  const synced = chat('Synced before');
  workspace.conversations.push(synced, chat('Never synced'));
  // The checkpoint holds the first conversation as the relay last had it.
  const base = initialWorkspace();
  base.conversations.push({ ...synced, title: 'Synced before, as the relay had it' });
  data.set(`${key}:sync`, checkpoint(base));
  await saveBrowserWorkspace(store, key, workspace, undefined, () => true);
  // A stale tab of this workspace saved without them, removing both entries.
  for (const conversation of workspace.conversations) data.delete(`${key}:chat:${conversation.id}`);
  const read = await readBrowserWorkspace(store, scope);
  expect(read?.workspace.conversations.map((c) => c.title)).toEqual([
    'Synced before, as the relay had it',
  ]);
  // The next save writes it, which its entry no longer holds.
  expect(read?.changed).toEqual([synced.id]);
});

const recorded = (title: string, status: 'complete' | 'running' = 'complete') => ({
  ...chat(title),
  messages: [
    {
      id: crypto.randomUUID(),
      role: 'assistant' as const,
      status,
      createdAt: '2026-09-26',
      blocks: [
        { type: 'activity' as const, text: 'Ran the tests' },
        { type: 'markdown' as const, text: `${title} done.` },
      ],
      fileChanges: { revision: 1, edits: [], limited: false },
    },
  ],
});

it('keeps a reply saved as running, which a browser never runs, running', async () => {
  const { store, data } = memoryStore();
  const workspace = initialWorkspace();
  workspace.conversations.push(recorded('Running elsewhere', 'running'));
  data.set(`${key}:sync`, checkpoint(workspace));
  await saveBrowserWorkspace(store, key, workspace, undefined, () => true);
  const [message] = (await readBrowserWorkspace(store, scope))!.workspace.conversations[0].messages;
  expect(message.status).toBe('running');
  expect(message.error).toBeUndefined();
});

it('reads a copy saved whole light, keeping whole only the work the relay lacks', async () => {
  const { store, data } = memoryStore();
  const synced = recorded('Synced');
  const fork = recorded('Forked here');
  const base = initialWorkspace();
  base.conversations.push(synced);
  data.set(`${key}:sync`, checkpoint(base));
  const workspace = initialWorkspace();
  workspace.conversations.push(synced, fork);
  await saveBrowserWorkspace(store, key, workspace, undefined, () => true);
  const read = (await readBrowserWorkspace(store, scope, true))!;
  expect(read.lightened).toBe(true);
  // The baseline and what the relay holds lose their recorded work, kept by the relay.
  expect(read.base.conversations[0].messages[0].blocks).toEqual([
    { type: 'markdown', text: 'Synced done.' },
  ]);
  const [light, whole] = read.workspace.conversations;
  expect(light.messages[0]).not.toHaveProperty('fileChanges');
  expect(light.messages[0].blocks).toHaveLength(1);
  // A message only this device holds stays whole until it reaches the relay.
  expect(whole.messages[0]).toEqual(fork.messages[0]);
  expect(read.changed).toEqual([synced.id]);
  // A copy already light reads back unchanged.
  await saveBrowserWorkspace(store, key, read.workspace, undefined, () => true);
  data.set(`${key}:sync`, JSON.stringify({ ...scope, base: read.base }));
  const again = (await readBrowserWorkspace(store, scope, true))!;
  expect(again.lightened).toBe(false);
  expect(again.changed).toEqual([]);
});

it('reads a copy saved with its pages without their source, naming what the read changed', async () => {
  const { store, data } = memoryStore();
  const page = {
    id: 'studies',
    revision: 1,
    title: 'Studies',
    language: 'html' as const,
    source: '<!doctype html><title>Studies</title>',
  };
  const shown = (title: string): Conversation => {
    const conversation = recorded(title);
    return { ...conversation, messages: [{ ...conversation.messages[0], artifacts: [page] }] };
  };
  const synced = shown('Synced');
  const fork = shown('Forked here');
  const titled: Conversation = { ...chat('Titled later'), titleStatus: 'pending' };
  const base = initialWorkspace();
  base.conversations.push(synced, titled);
  data.set(`${key}:sync`, checkpoint(base));
  const workspace = initialWorkspace();
  workspace.conversations.push(synced, fork, titled);
  await saveBrowserWorkspace(store, key, workspace, undefined, () => true);
  // Read light alone, as for a relay that keeps no pages, they stay.
  const light = (await readBrowserWorkspace(store, scope, true))!;
  expect(light.workspace.conversations[0].messages[0].artifacts).toEqual([page]);
  // With pages the relay's messages leave them out, and the read names what it changed: those,
  // and a title it no longer waits for.
  const read = (await readBrowserWorkspace(store, scope, true, true))!;
  expect(read.lightened).toBe(true);
  expect(read.base.conversations[0].messages[0]).not.toHaveProperty('artifacts');
  const [left, whole, renamed] = read.workspace.conversations;
  expect(left.messages[0]).not.toHaveProperty('artifacts');
  expect(whole.messages[0].artifacts).toEqual([page]);
  expect(renamed.titleStatus).toBe('fallback');
  expect(read.changed).toEqual([synced.id, titled.id]);
  // What the checkpoint holds as it is saved is one copy, and the rest are the page's own.
  expect(left).toBe(read.base.conversations[0]);
  expect(renamed).not.toBe(read.base.conversations[1]);
  // Saved as it was read, the next read changes nothing.
  await saveBrowserWorkspace(store, key, read.workspace, undefined, () => true);
  data.set(`${key}:sync`, JSON.stringify({ ...scope, base: read.base }));
  expect((await readBrowserWorkspace(store, scope, true, true))!.changed).toEqual([]);
});

it('reads the index alone, and starts from the relay keeping only this device’s own settings', async () => {
  const { store, data } = memoryStore();
  expect(await readBrowserIndex(store, scope)).toBeUndefined();
  data.set(`${key}:sync`, checkpoint());
  const workspace = initialWorkspace();
  workspace.conversations.push(chat('Kept on the relay'));
  workspace.fleet.computers.push({ id: crypto.randomUUID(), name: 'Saved here' });
  workspace.preferences.balanceAccounts = true;
  const nothing = { chats: [], meta: false };
  // A copy saved while chats kept the source of their pages says nothing of them.
  await saveBrowserWorkspace(store, key, workspace, undefined, () => true, undefined, nothing);
  const before = (await readBrowserIndex(store, scope))!;
  expect(before).toMatchObject({ pages: false, unpublished: nothing });
  expect(before.workspace.conversations).toEqual([]);
  expect(before.workspace.preferences.balanceAccounts).toBe(true);
  await saveBrowserWorkspace(
    store,
    key,
    workspace,
    undefined,
    () => true,
    undefined,
    nothing,
    true,
  );
  expect((await readBrowserIndex(store, scope))!.pages).toBe(true);
  expect((await readBrowserWorkspace(store, scope, true, true))!.workspace).not.toHaveProperty(
    'pages',
  );
  // The relay's chats and settings, with this device's own.
  const relay = initialWorkspace();
  relay.fleet.computers.push({ id: crypto.randomUUID(), name: 'On the relay' });
  const started = browserWorkspaceFromServer(sharedWorkspace(relay), before.workspace);
  expect(started.fleet.computers.map((c) => c.name)).toEqual(['On the relay']);
  expect(started.conversations).toEqual([]);
  expect(started.preferences.balanceAccounts).toBe(true);
  expect(browserWorkspaceFromServer(sharedWorkspace(relay)).preferences.balanceAccounts).not.toBe(
    true,
  );
});
