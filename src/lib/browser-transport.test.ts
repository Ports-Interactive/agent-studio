import { afterEach, beforeEach, expect, it, onTestFinished, vi } from 'vitest';
import { createChangeMarks, type ChangeSet } from './change-marks';
import { initialWorkspace, type Conversation, type Workspace } from './domain';
import { sharedChatSchema, sharedMeta, sharedWorkspace, type SharedMeta } from './sync';
import { browserScopeKey, browserSessionSignal, saveBrowserWorkspace } from './browser-workspace';
import { browserWorkspaceStore } from './browser-store';
import { createHash } from 'node:crypto';

// What changed on this device since the last sync, tracked as the page tracks it. Like a
// window that has just synced, it starts with nothing waiting.
function chatMarks() {
  const changes = createChangeMarks();
  changes.takeUnsaved();
  changes.takeUnsynced();
  return { changes, mark: (chatId?: string) => changes.chat(chatId) };
}
// The per-conversation runtime members, which every device provides the same way.
function chatRuntime(get: () => Workspace, marks = chatMarks()) {
  return {
    chat: (id: string) => {
      const conversation = get().conversations.find((c) => c.id === id);
      return conversation && sharedChatSchema.parse(conversation);
    },
    chatIds: () => get().conversations.map((c) => c.id),
    meta: () => sharedMeta(get()),
    takeUnsynced: () => marks.changes.takeUnsynced(),
    restoreUnsynced: (changes: ChangeSet) => marks.changes.restoreUnsynced(changes),
    applyChats: async (upsert: Conversation[], remove: string[], meta?: SharedMeta) => {
      const workspace = get();
      if (meta) Object.assign(workspace, meta);
      const gone = new Set(remove);
      workspace.conversations = workspace.conversations.filter((c) => !gone.has(c.id));
      for (const incoming of upsert) {
        const at = workspace.conversations.findIndex((c) => c.id === incoming.id);
        if (at >= 0) workspace.conversations[at] = incoming;
        else workspace.conversations.push(incoming);
      }
    },
  };
}

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(),
  isTauri: () => false,
  Channel: class {},
}));
// Stands in for the Viewer's IndexedDB workspace store.
const cache = vi.hoisted(() => new Map<string, any>());
vi.mock('./browser-store', () => ({
  browserWorkspaceStore: {
    get: async (keys: string[]) => keys.map((key) => cache.get(key)),
    snapshot: async (keys: string[], prefix: string) => ({
      values: keys.map((key) => cache.get(key)),
      entries: [...cache].filter(([key]) => key.startsWith(prefix)),
    }),
    put: async (entries: [string, string][], current = () => true) => {
      await Promise.resolve();
      if (!current()) return false;
      for (const [key, value] of entries) cache.set(key, value);
      return true;
    },
    update: async (change: (keys: string[]) => { put?: [string, string][]; remove?: string[] }) => {
      const { put = [], remove = [] } = change([...cache.keys()]);
      for (const key of remove) cache.delete(key);
      for (const [key, value] of put) cache.set(key, value);
    },
  },
}));

function memoryStorage(): Storage {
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

beforeEach(() => {
  vi.resetModules();
  cache.clear();
  vi.stubGlobal('localStorage', memoryStorage());
  vi.stubGlobal('navigator', {});
  vi.stubGlobal(
    'window',
    Object.assign(new EventTarget(), { location: { origin: 'https://relay.example.com' } }),
  );
});
afterEach(() => vi.unstubAllGlobals());

async function fixture() {
  const transport = await import('./transport');
  let workspace = initialWorkspace();
  const installation = {
    id: crypto.randomUUID(),
    computerId: crypto.randomUUID(),
    name: 'Browser',
    platform: 'preview' as const,
  };
  const data: Record<string, Workspace> = {};
  for (const id of ['alice', 'bob']) {
    data[id] = initialWorkspace();
    data[id].fleet.computers.push({ id: crypto.randomUUID(), name: `${id} private computer` });
  }
  let session: string | undefined;
  const response = (body: unknown, status = 200) =>
    new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });
  const fetcher = vi.fn(async (path: string, options: RequestInit) => {
    const headers = options.headers as Record<string, string>;
    if (path === '/v1/browser-session' && options.method === 'POST') {
      session = JSON.parse(String(options.body)).token;
      return response({ workspaceId: session, environmentId: installation.id });
    }
    if (!session) return response({ error: 'Unauthorized' }, 401);
    if (headers['X-Workspace-Id'] && headers['X-Workspace-Id'] !== session)
      return response({ code: 'workspace_changed', error: 'Changed' }, 409);
    if (path === '/v1/browser-session') {
      if (options.method === 'DELETE') session = undefined;
      return response({ workspaceId: session, environmentId: installation.id });
    }
    if (path === '/v1/state') {
      if (options.method === 'PUT')
        data[session] = { ...data[session], ...JSON.parse(String(options.body)).workspace };
      return response({
        workspaceId: session,
        instanceId: `instance-${session}`,
        revision: 0,
        workspace: sharedWorkspace(data[session]),
      });
    }
    return response([]);
  });
  vi.stubGlobal('fetch', fetcher);
  const replace = vi.fn(async (value: Workspace) => {
    workspace = value;
  });
  transport.configureRuntime({
    installation,
    workspace: () => workspace,
    shared: () => sharedWorkspace(workspace),
    ...chatRuntime(() => workspace),
    fleet: () => workspace.fleet,
    statuses: () => ({}),
    localRuns: () => [],
    apply: async (shared) => {
      workspace = { ...workspace, ...shared };
    },
    replaceBrowserWorkspace: replace,
    checkpointRun: async () => {},
  });
  return {
    transport,
    workspace: () => workspace,
    shared: () => sharedWorkspace(workspace),
    ...chatRuntime(() => workspace),
    data,
    fetcher,
    replace,
    session: (value?: string) => {
      session = value;
    },
  };
}

it('does not expose or overwrite unscoped cached chats before authentication', async () => {
  const { transport, fetcher } = await fixture();
  const previous = initialWorkspace();
  previous.fleet.computers.push({ id: crypto.randomUUID(), name: 'Previous private computer' });
  localStorage.setItem('agent-studio.browser.v1', JSON.stringify(previous));
  expect((await transport.loadWorkspace()).fleet.computers).toEqual([]);
  await transport.saveWorkspace(previous);
  expect(await transport.resumeBrowserRelay()).toBe(false);
  expect(fetcher.mock.calls.some(([path]) => path === '/v1/state')).toBe(false);
});

it('pins browser requests to the authenticated workspace and switches without merging or retaining the old cache', async () => {
  const { transport, workspace, data, fetcher } = await fixture();
  await transport.connectRelay(window.location.origin, 'alice');
  await transport.pollRelay();
  await transport.saveWorkspace(workspace());
  const oldScope = transport.workspaceStorageScope()!;
  // The Viewer keeps an index beside one entry per conversation; this workspace has none.
  const saved = [':sync', ':sent', ':index'].map((name) => `${oldScope}${name}`);
  expect([...cache.keys()]).toEqual(saved);
  const oldWorkspace = structuredClone(workspace());
  await transport.connectRelay(window.location.origin, 'bob');
  await transport.saveWorkspace(oldWorkspace, oldScope);
  await transport.pollRelay();
  expect(workspace().fleet.computers.map((computer) => computer.name)).toEqual([
    'bob private computer',
  ]);
  expect(data.bob.fleet.computers.map((computer) => computer.name)).toEqual([
    'bob private computer',
  ]);
  expect([...cache.keys()].filter((key) => key.startsWith(oldScope))).toEqual([]);
  for (const [path, options] of fetcher.mock.calls) {
    if (path !== '/v1/browser-session')
      expect((options.headers as Record<string, string>)['X-Workspace-Id']).toMatch(/alice|bob/);
  }
  await transport.disconnectRelay();
  expect(workspace().fleet.computers).toEqual([]);
  expect(transport.workspaceStorageScope()).toBeNull();
});

it('clears an expired or mismatched session and never adopts the new cookie automatically', async () => {
  const { transport, workspace, session, fetcher } = await fixture();
  await transport.connectRelay(window.location.origin, 'alice');
  session('bob');
  await expect(transport.pollRelay()).rejects.toThrow('Changed');
  expect(workspace().fleet.computers).toEqual([]);
  const requestCount = fetcher.mock.calls.length;
  expect(await transport.resumeBrowserRelay()).toBe(false);
  expect(await transport.pollRelay()).toBeNull();
  expect(fetcher).toHaveBeenCalledTimes(requestCount);
});

it('clears visible state in a stale tab as soon as another tab switches workspaces', async () => {
  const { transport, workspace } = await fixture();
  await transport.connectRelay(window.location.origin, 'alice');
  const stop = transport.watchBrowserSession();
  const event = Object.assign(new Event('storage'), {
    key: browserSessionSignal,
    newValue: JSON.stringify({ workspaceId: 'bob' }),
  });
  window.dispatchEvent(event);
  expect(workspace().fleet.computers).toEqual([]);
  expect(await transport.resumeBrowserRelay()).toBe(false);
  expect(await transport.pollRelay()).toBeNull();
  stop();
});

it('preserves an initial notification target only while restoring an authenticated session', async () => {
  const { transport, session, replace } = await fixture();
  session('alice');
  expect(await transport.resumeBrowserRelay()).toBe(true);
  // A copy downloaded now holds nothing this device changed, and none of it is saved yet.
  const fresh = { chats: [], meta: false };
  expect(replace).toHaveBeenLastCalledWith(expect.anything(), undefined, true, fresh, undefined);
  await transport.connectRelay(window.location.origin, 'bob');
  expect(replace).toHaveBeenLastCalledWith(expect.anything(), undefined, false, fresh, undefined);
});

/** A relay of alice's that keeps the images of drafts, beside what the fixture's answers. */
async function withImageStore(f: Awaited<ReturnType<typeof fixture>>) {
  const held = new Map<string, Buffer>();
  const puts: { hash: string; workspace: string }[] = [];
  const store = { status: 200, arrives: async () => {}, asked: 0 };
  const json = (body: unknown, status = 200) =>
    new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });
  const original = f.fetcher.getMockImplementation()!;
  f.fetcher.mockImplementation(async (path: string, options: RequestInit) => {
    const workspace = (options.headers as Record<string, string>)?.['X-Workspace-Id'];
    const drafts = { id: 'drafts', revision: 4 };
    if (path === '/v1/state/revision' && workspace === 'alice')
      return json({ instanceId: 'instance-alice', revision: 0, images: 1, drafts, draftImages: 1 });
    if (path === '/v1/drafts/read') return json({ ...drafts, revision: 5, drafts: [] });
    if (path === '/v1/images/missing') {
      store.asked++;
      const { hashes } = JSON.parse(String(options.body)) as { hashes: string[] };
      return json({ missing: hashes.filter((hash) => !held.has(hash)) });
    }
    const hash = /^\/v1\/images\/([0-9a-f]{64})$/.exec(path)?.[1];
    if (!hash) return original(path, options);
    if (options.method !== 'PUT')
      return held.has(hash) ? new Response(new Uint8Array(held.get(hash)!)) : json({}, 404);
    puts.push({ hash, workspace });
    await store.arrives();
    if (store.status !== 200) return json({ error: 'Not now.' }, store.status);
    held.set(hash, Buffer.from(await (options.body as Blob).arrayBuffer()));
    return json({ hash });
  });
  await f.transport.connectRelay(window.location.origin, 'alice');
  const picture = (name: string) => {
    const bytes = Buffer.from(name);
    return {
      id: crypto.randomUUID(),
      name,
      mediaType: 'image/png' as const,
      hash: createHash('sha256').update(bytes).digest('hex'),
      bytes: bytes.length,
      blob: new Blob([bytes], { type: 'image/png' }),
    };
  };
  return { held, puts, store, picture };
}
const contents = async (blob: Blob) => Buffer.from(await blob.arrayBuffer()).toString();

it('puts an image of a draft on the relay once, which its message then waits for', async () => {
  const f = await fixture();
  const { transport } = f;
  const { held, puts, store, picture } = await withImageStore(f);
  // The relay says it keeps the images its drafts name, and goes on saying so.
  expect(transport.relayDrafts()).toEqual({ id: 'drafts', revision: 4, images: true });
  await transport.readRelayDrafts(0);
  expect(transport.relayDrafts()).toEqual({ id: 'drafts', revision: 5, images: true });
  const image = picture('photo');
  expect(await transport.imagesLacking([image.hash])).toEqual([image.hash]);
  let arrive = () => {};
  store.arrives = () => new Promise<void>((done) => (arrive = done));
  const sharing = transport.shareDraftImage(image);
  await vi.waitFor(() => expect(puts).toHaveLength(1));
  let sent: unknown;
  const sending = transport.storeChatImages([image]).then((stored) => (sent = stored));
  await new Promise((done) => setTimeout(done, 20));
  expect(sent).toBeUndefined();
  arrive();
  await Promise.all([sharing, sending]);
  const { blob: _blob, ...reference } = image;
  expect(sent).toEqual([reference]);
  expect(puts).toEqual([{ hash: image.hash, workspace: 'alice' }]);
  expect(held.get(image.hash)?.toString()).toBe('photo');
  expect(store.asked).toBe(1);
  // It is asked about anew for another draft, since the relay lets go of what nothing names.
  held.clear();
  expect(await transport.imagesLacking([image.hash])).toEqual([image.hash]);

  // One whose connection is gone does not keep its message from going.
  vi.useFakeTimers();
  onTestFinished(() => void vi.useRealTimers());
  const lost = picture('lost');
  store.arrives = () => new Promise(() => {});
  void transport.shareDraftImage(lost);
  await vi.advanceTimersByTimeAsync(10);
  store.arrives = async () => {};
  let gone: unknown;
  void transport.storeChatImages([lost]).then((stored) => (gone = stored));
  await vi.advanceTimersByTimeAsync(19_000);
  expect(gone).toBeUndefined();
  await vi.advanceTimersByTimeAsync(2000);
  expect(gone).toHaveLength(1);
  expect(held.has(lost.hash)).toBe(true);
});

it('tells an image the relay refuses or this device lacks from one that can go later', async () => {
  const f = await fixture();
  const { transport } = f;
  const { RefusedImage } = await import('./draft-exchange');
  const { held, puts, store, picture } = await withImageStore(f);
  const share = (image: Parameters<typeof transport.shareDraftImage>[0]) =>
    transport.shareDraftImage(image).then(
      () => 'shared',
      (error) => [error instanceof RefusedImage, error.message],
    );
  store.status = 503;
  expect(await share(picture('busy'))).toEqual([false, 'Not now.']);
  store.status = 413;
  expect(await share(picture('huge'))).toEqual([true, 'Not now.']);
  store.status = 200;
  const { blob: _blob, ...elsewhere } = picture('elsewhere');
  const count = puts.length;
  expect(await share(elsewhere)).toEqual([true, 'elsewhere is not available on this device.']);
  expect(puts).toHaveLength(count);
  // One another device attached is read from the relay, where its own keeps none of it.
  held.set(elsewhere.hash, Buffer.from('elsewhere'));
  expect(await contents(await transport.attachedImage(elsewhere))).toBe('elsewhere');
});

it('keeps the images of drafts in this browser for as long as they name them, and for no other workspace', async () => {
  const f = await fixture();
  const { transport } = f;
  const { puts, picture } = await withImageStore(f);
  const scope = transport.workspaceStorageScope()!;
  const [one, two] = [picture('one'), picture('two')];
  const { blob: _one, ...restored } = one;
  const save = (...images: object[]) => {
    const draft = { key: 'chat:a', text: '', images, updatedAt: 1 };
    return transport.saveDrafts({ version: 1, drafts: images.length ? [draft as never] : [] });
  };
  const kept = () =>
    [...cache.keys()].flatMap((key) => key.split(`${scope}:draft-image:`)[1] ?? []);
  await save(one, two);
  await transport.keepDraftImages([one, two]);
  expect(kept()).toEqual([one.hash, two.hash]);
  expect(await contents(await transport.attachedImage(restored))).toBe('one');
  await save(one);
  await vi.waitFor(() => expect(kept()).toEqual([one.hash]));
  // Attached again, it is kept again.
  await save(one, two);
  await transport.keepDraftImages([one, two]);
  expect(kept()).toEqual([one.hash, two.hash]);

  // The workspace changes while its bytes are read: they go to neither.
  const sharing = transport.shareDraftImage(restored).catch((error) => error.message);
  const connecting = transport.connectRelay(window.location.origin, 'bob');
  expect(await sharing).toMatch(/connection changed|not available/);
  await connecting;
  expect(puts).toEqual([]);
  expect(kept()).toEqual([]);
  // What a former session still keeps reaches no storage, and the next one keeps it anew.
  await transport.keepDraftImages([two], scope);
  expect(kept()).toEqual([]);
});

it('reads whole chats so many at a time as a phone can hold, and says which of them lack a part', async () => {
  const f = await fixture();
  const at = '2027-01-01T12:00:00.000Z';
  const hash = (n: number) => String(n).repeat(64);
  // Four chats, each of a reply that showed a page, and how long that is.
  const sizes = [12_000_000, 12_000_000, 12_000_000, 90_000_000];
  const chats = sizes.map((bytes, n) => ({
    id: crypto.randomUUID(),
    title: `Chat ${n}`,
    createdAt: at,
    updatedAt: at,
    settings: { provider: 'codex', model: '', reasoning: '', instructions: '' },
    messages: [
      {
        id: crypto.randomUUID(),
        role: 'assistant',
        blocks: [{ type: 'markdown', text: 'Done.' }],
        status: 'complete',
        createdAt: at,
        artifacts: [
          {
            id: 'page',
            revision: 1,
            title: 'A page',
            language: 'html',
            source: { piece: hash(n), count: 1, bytes },
          },
        ],
      },
    ],
  }));
  const asked: string[][] = [];
  let lost = true;
  const json = (body: unknown) =>
    new Response(JSON.stringify(body), { headers: { 'Content-Type': 'application/json' } });
  const original = f.fetcher.getMockImplementation()!;
  const head = { instanceId: 'instance-alice', revision: 0, metaRevision: 0 };
  f.fetcher.mockImplementation(async (path: string, options: RequestInit) => {
    if (path === '/v1/state/revision') return json({ ...head, pieces: 1 });
    if (path === '/v1/state/chats') return json({ ...head, chats, rest: [] });
    if (!path.startsWith('/v1/pieces')) return original(path, options);
    const { hashes } = JSON.parse(String(options.body)) as { hashes: string[] };
    // The relay lost the page of the second.
    const gone = hashes.filter((h) => lost && h === hash(1));
    if (path === '/v1/pieces/missing') return json({ missing: gone });
    asked.push(hashes);
    const held = hashes.filter((h) => !gone.includes(h));
    const pieces = Object.fromEntries(held.map((h) => [h, `<p>${h[0]}</p>`]));
    return json({ pieces, gone, rest: [] });
  });
  const { transport } = f;
  await transport.connectRelay(window.location.origin, 'alice');
  const ids = chats.map(({ id }) => id);
  const came: [title: string, pages: string[], lost: boolean][][] = [];
  await transport.readWholeChats(ids, (some, lost) => {
    for (const one of some) expect(sharedChatSchema.safeParse(one).error).toBeUndefined();
    const pages = (c: Conversation) => c.messages[0].artifacts!.map(({ source }) => source);
    came.push(some.map((c) => [c.title, pages(c), lost.has(c.id)]));
  });
  expect(asked).toEqual([[hash(0), hash(1)], [hash(2)], [hash(3)]]);
  expect(came).toEqual([
    [
      ['Chat 0', ['<p>0</p>'], false],
      ['Chat 1', [], true],
    ],
    [['Chat 2', ['<p>2</p>'], false]],
    [['Chat 3', ['<p>3</p>'], false]],
  ]);
  // Who shows or forks one gets no chat that only looks whole, and asks for what it lacks alone until then.
  const reads = () => f.fetcher.mock.calls.filter(([path]) => path === '/v1/state/chats').length;
  const before = reads();
  for (let n = 0; n < 2; n++)
    await expect(transport.readWholeChats([ids[1]])).rejects.toThrow(
      'The relay has lost a part of “Chat 1”.',
    );
  expect(reads()).toBe(before);
  lost = false;
  chats.splice(0, 4, chats[1]);
  const [whole] = await transport.readWholeChats([ids[1]]);
  expect(whole.messages[0].artifacts![0].source).toBe('<p>1</p>');
  expect(asked.at(-1)).toEqual([hash(1)]);
});

it('turns images a Viewer copy saved inline into the references the relay keeps', async () => {
  const { transport, session, replace, fetcher } = await fixture();
  const png = Buffer.from(
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+aX1sAAAAASUVORK5CYII=',
    'base64',
  );
  // One image the relay moved into its store, one only this browser has, and one it refuses.
  const [kept, local, refused] = [0, 1, 2].map((n) => Buffer.concat([png, Buffer.from([n])]));
  const sha = (bytes: Buffer) => createHash('sha256').update(bytes).digest('hex');
  const relayImages = new Map([[sha(kept), kept]]);
  const inline = (bytes: Buffer) => ({
    id: crypto.randomUUID(),
    name: 'shot.png',
    mediaType: 'image/png' as const,
    data: bytes.toString('base64'),
  });
  const images = [inline(kept), inline(local), inline(refused)];
  const saved = initialWorkspace();
  const chat: Conversation = {
    id: crypto.randomUUID(),
    title: 'Legacy',
    createdAt: '2026-09-27',
    updatedAt: '2026-09-27',
    settings: { provider: 'codex', model: '', reasoning: '', instructions: '' },
    messages: [
      {
        id: crypto.randomUUID(),
        role: 'user',
        blocks: [],
        images,
        status: 'complete',
        createdAt: '2026-09-27',
      },
    ],
  };
  saved.conversations.push(chat);
  // The copy and checkpoint an earlier release of the Viewer saved.
  const scope = {
    url: 'https://relay.example.com',
    workspaceId: 'alice',
    instanceId: 'instance-alice',
  };
  const key = browserScopeKey(scope);
  await saveBrowserWorkspace(browserWorkspaceStore, key, saved, undefined, () => true);
  const revisions = { revision: 3, chats: { [chat.id]: 3 }, metaRevision: 3 };
  cache.set(
    `${key}:sync`,
    JSON.stringify({
      url: scope.url,
      instanceId: scope.instanceId,
      base: sharedWorkspace(saved),
      revisions,
    }),
  );
  const json = (body: unknown, status = 200) =>
    new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });
  const original = fetcher.getMockImplementation()!;
  fetcher.mockImplementation(async (path: string, options: RequestInit) => {
    if (path === '/v1/state/revision')
      return json({ instanceId: 'instance-alice', workspaceId: 'alice', revision: 3, images: 1 });
    if (path === '/v1/images/missing') {
      const { hashes } = JSON.parse(String(options.body)) as { hashes: string[] };
      return json({ missing: hashes.filter((hash) => !relayImages.has(hash)) });
    }
    const hash = /^\/v1\/images\/([0-9a-f]{64})$/.exec(path)?.[1];
    if (hash && options.method === 'PUT') {
      if (hash === sha(refused)) return json({ error: 'Refused.' }, 400);
      relayImages.set(hash, Buffer.from(await (options.body as Blob).arrayBuffer()));
      return json({ hash });
    }
    return original(path, options);
  });
  session('alice');
  expect(await transport.resumeBrowserRelay()).toBe(true);
  // The relay now holds the image only this browser had, as its bytes.
  expect(relayImages.get(sha(local))).toEqual(local);
  expect(relayImages.has(sha(refused))).toBe(false);
  const reference = (image: (typeof images)[number], bytes: Buffer) => ({
    id: image.id,
    name: 'shot.png',
    mediaType: 'image/png',
    hash: sha(bytes),
    bytes: bytes.length,
  });
  // Both the copy and the checkpoint name the images as the relay does; the refused one stays
  // inline, and the checkpoint keeps its revisions.
  const expected = [reference(images[0], kept), reference(images[1], local), images[2]];
  expect(replace.mock.calls.at(-1)![0].conversations[0].messages[0].images).toEqual(expected);
  const checkpoint = JSON.parse(cache.get(`${key}:sync`)!);
  expect(checkpoint.base.conversations[0].messages[0].images).toEqual(expected);
  expect(checkpoint.revisions).toEqual(revisions);
});
