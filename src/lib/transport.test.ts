import { createHash } from 'node:crypto';
import { afterEach, beforeEach, expect, it, onTestFinished, vi } from 'vitest';
import { createChangeMarks, type ChangeSet } from './change-marks';
import {
  initialWorkspace,
  interruptedReplyError,
  restoreWorkspace,
  settingsFor,
  type Conversation,
  type Message,
  type Workspace,
} from './domain';
import {
  emptyShared,
  sharedChatSchema,
  sharedMeta,
  sharedWorkspace,
  type SharedMeta,
  type SharedWorkspace,
} from './sync';
import { choiceTime, goesWith } from './queue';
import { modelViewsRenderer } from './tool-output';

// What changed on this device since the last sync, tracked as the page tracks it. Like a
// window that has just synced, it starts with nothing waiting.
function chatMarks(started = false) {
  const changes = createChangeMarks();
  changes.takeUnsaved();
  // A window that has just started counts everything as changed until its first sync.
  if (!started) changes.takeUnsynced();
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

const native = vi.hoisted(() => ({ invoke: vi.fn(), phone: false }));
// A call that carries conversations sends its arguments as the bytes of their JSON
// (src/lib/chat-bytes.ts), which the app reads as it reads plain arguments.
const sent = vi.hoisted(() => (args: unknown) => {
  if (!(args instanceof Uint8Array)) return args;
  try {
    return JSON.parse(new TextDecoder().decode(args));
  } catch {
    return args;
  }
});
vi.mock('@tauri-apps/api/core', () => ({
  // The page names each call in its options (window-answers.ts); these tests compare the rest.
  invoke: (command: string, args?: unknown) =>
    args === undefined ? native.invoke(command) : native.invoke(command, sent(args)),
  isTauri: () => !native.phone,
  Channel: class {},
}));
// What a phone's page saved, which outlives it (IndexedDB), and what each write of it goes through.
const phone = vi.hoisted(() => ({
  data: new Map<string, any>(),
  writes: async (write: () => void, _keys: string[]) => write(),
}));
vi.mock('./browser-store', () => ({
  browserWorkspaceStore: {
    get: async (keys: string[]) => keys.map((key) => phone.data.get(key)),
    snapshot: async (keys: string[], prefix: string) => ({
      values: keys.map((key) => phone.data.get(key)),
      entries: [...phone.data].filter(([key]) => key.startsWith(prefix)),
    }),
    put: async (entries: [string, string][], current = () => true) => {
      if (!current()) return false;
      const write = () => entries.forEach(([key, value]) => phone.data.set(key, value));
      await phone.writes(
        write,
        entries.map(([key]) => key),
      );
      return true;
    },
    update: async (change: (keys: string[]) => { put?: [string, string][]; remove?: string[] }) => {
      const { put = [], remove = [] } = change([...phone.data.keys()]);
      const write = () => {
        for (const key of remove) phone.data.delete(key);
        for (const [key, value] of put) phone.data.set(key, value);
      };
      await phone.writes(
        write,
        put.map(([key]) => key),
      );
    },
  },
}));
// How much one call to the app carries of a saved file (src/lib/saved-parts.ts), which the tests
// of files read and written in parts make small.
const parts = vi.hoisted(() => ({ budget: undefined as number | undefined }));
vi.mock('./saved-parts', async (original) => {
  const actual = await original<typeof import('./saved-parts')>();
  return {
    ...actual,
    chatChunks: (chats: Iterable<Conversation>, options?: { keep?: boolean }) =>
      actual.chatChunks(chats, { ...options, budget: parts.budget }),
    readChats: (
      chats: [string, number][],
      read: (ids: string[]) => Promise<unknown>,
      take: (list: unknown[]) => unknown,
    ) => actual.readChats(chats, read, take, parts.budget),
  };
});
// A sync sends conversations in uploads of some 48 MB, which the tests of several have hold one each.
const uploads = vi.hoisted(() => ({ single: false }));
vi.mock('./incremental-sync', async (original) => {
  const actual = await original<typeof import('./incremental-sync')>();
  const uploadBatches: typeof actual.uploadBatches = (send, sizes, budget) =>
    actual.uploadBatches(send, sizes, uploads.single ? 0 : budget);
  return { ...actual, uploadBatches };
});
// Views of a model are drawn with WebGL in a real window; here the drawing is counted.
const scene = vi.hoisted(() => ({ renderModelViews: vi.fn() }));
vi.mock('./model-scene', () => ({ renderModelViews: scene.renderModelViews }));

beforeEach(() => {
  vi.resetModules();
  parts.budget = undefined;
  uploads.single = false;
  native.invoke.mockReset();
  native.phone = false;
  vi.unstubAllGlobals();
});
afterEach(() => {
  vi.useRealTimers();
});
// Moves the clock past the interval between checkpoint writes, so the next sync writes one.
const later = () => vi.setSystemTime(Date.now() + 61_000);
function memoryStorage(): Storage {
  const data = new Map<string, string>();
  return {
    get length() {
      return data.size;
    },
    clear: () => data.clear(),
    getItem: (key) => data.get(key) ?? null,
    key: (index) => [...data.keys()][index] ?? null,
    removeItem: (key) => void data.delete(key),
    setItem: (key, value) => void data.set(key, String(value)),
  };
}
/**
 * The checkpoint the host holds after a save: the value it was sent whole, or that value with
 * the conversations `order` names, each as sent in `upsert` or else as the checkpoint before
 * held it (src-tauri/core/src/sync_state.rs).
 */
function writtenCheckpoint(
  before: unknown,
  args: { value: any; order?: string[]; upsert?: Conversation[] },
) {
  if (!args.order) return args.value;
  const held = (before as { base?: SharedWorkspace } | null)?.base?.conversations ?? [];
  const kept = new Map<string, Conversation>(held.map((c) => [c.id, c]));
  const sent = new Map((args.upsert ?? []).map((c) => [c.id, c]));
  if ([...sent.keys()].some((id) => !args.order!.includes(id)))
    throw new Error('The whole sync checkpoint is needed to save this change.');
  const conversations = args.order.map((id) => {
    const conversation = sent.get(id) ?? kept.get(id);
    if (!conversation) throw new Error('The whole sync checkpoint is needed to save this change.');
    return conversation;
  });
  return { ...args.value, base: { ...args.value.base, conversations } };
}

it('invalidates host skill inventories after Viewer plugin mutations, including uncertain failures', async () => {
  const transport = await fixture();
  const workspace = initialWorkspace();
  const host = crypto.randomUUID(),
    computerId = crypto.randomUUID();
  const connectionId = crypto.randomUUID(),
    accountId = crypto.randomUUID();
  workspace.fleet.computers.push({ id: computerId, name: 'QA' });
  workspace.fleet.environments.push({ id: host, computerId, name: 'QA', platform: 'windows' });
  workspace.fleet.accounts.push({
    id: accountId,
    provider: 'codex',
    name: 'QA',
    purpose: 'personal',
  });
  workspace.fleet.connections.push({
    id: connectionId,
    accountId,
    environmentId: host,
    profile: 'existing',
  });
  transport.configureRuntime({
    installation: { id: host, computerId, name: 'QA', platform: 'windows' },
    workspace: () => workspace,
    shared: () => sharedWorkspace(workspace),
    ...chatRuntime(() => workspace),
    fleet: () => workspace.fleet,
    statuses: () => ({}),
    localRuns: () => [],
    apply: async () => {},
    checkpointRun: async () => {},
  });
  const changed = vi.fn();
  const events = new EventTarget();
  events.addEventListener('studio-skills-changed', changed);
  vi.stubGlobal('window', events);
  const clear = vi.spyOn(transport.contextCache, 'clear');
  const job = {
    id: crypto.randomUUID(),
    method: 'plugins',
    args: {
      provider: 'codex',
      connectionId,
      action: { kind: 'skill', path: '/fixture/SKILL.md', enabled: false },
    },
  };
  let claimed = false;
  const original = native.invoke.getMockImplementation()!;
  native.invoke.mockImplementation(async (command, args) => {
    if (command === 'manage_plugins') throw new Error('Unconfirmed CLI result');
    if (command === 'relay_request' && args.path === 'v1/state')
      return {
        status: 200,
        body: { instanceId: 'same-relay', workspace: sharedWorkspace(workspace), revision: 0 },
      };
    if (command === 'relay_request' && args.path === 'v1/jobs') {
      const jobs = claimed ? [] : [job];
      claimed = true;
      return { status: 200, body: jobs };
    }
    if (command === 'relay_request' && args.path === `v1/jobs/${job.id}`)
      return { status: 200, body: { status: 'error' } };
    return original(command, args);
  });
  await transport.resumeRelay();
  clear.mockClear();
  await transport.pollRelay();
  await vi.waitFor(() => expect(changed).toHaveBeenCalledOnce());
  expect(clear).toHaveBeenCalledOnce();
  expect(native.invoke).toHaveBeenCalledWith('manage_plugins', job.args);
  await vi.waitFor(() =>
    expect(
      native.invoke.mock.calls.some(
        ([command, args]) =>
          command === 'relay_request' &&
          args.path === `v1/jobs/${job.id}` &&
          args.body.status === 'error',
      ),
    ).toBe(true),
  );
  await transport.disconnectRelay();
});

// This computer, paired with a relay that hands it `job` once and answers its updates with
// `update`, which records each one.
async function hostOf(
  job: { id: string; method: string; args: Record<string, unknown> },
  update: (body: any) => { status: number; body: unknown } = () => ({ status: 200, body: {} }),
  followReply?: (runId: string) => void,
) {
  const transport = await import('./transport');
  const workspace = initialWorkspace();
  const host = crypto.randomUUID(),
    computerId = crypto.randomUUID(),
    accountId = crypto.randomUUID();
  workspace.fleet.computers.push({ id: computerId, name: 'QA' });
  workspace.fleet.environments.push({ id: host, computerId, name: 'QA', platform: 'windows' });
  workspace.fleet.accounts.push({
    id: accountId,
    provider: 'claude',
    name: 'QA',
    purpose: 'personal',
  });
  workspace.fleet.connections.push({
    id: job.args.connectionId as string,
    accountId,
    environmentId: host,
    profile: 'existing',
  });
  transport.configureRuntime({
    installation: { id: host, computerId, name: 'QA', platform: 'windows' },
    workspace: () => workspace,
    shared: () => sharedWorkspace(workspace),
    ...chatRuntime(() => workspace),
    fleet: () => workspace.fleet,
    statuses: () => ({}),
    localRuns: () => [],
    apply: async () => {},
    checkpointRun: async () => {},
    followReply,
  });
  const updates: any[] = [];
  let claimed = false;
  native.invoke.mockImplementation(async (command, args) => {
    if (command === 'relay_resume') return 'https://relay.example.com/';
    if (command === 'open_sync_state')
      return {
        whole: {
          url: 'https://relay.example.com',
          instanceId: 'same-relay',
          base: sharedWorkspace(workspace),
        },
      };
    if (command !== 'relay_request') return null;
    if (args.path === 'v1/state')
      return {
        status: 200,
        body: { instanceId: 'same-relay', workspace: sharedWorkspace(workspace), revision: 0 },
      };
    if (args.path === 'v1/jobs') {
      const jobs = claimed ? [] : [job];
      claimed = true;
      return { status: 200, body: jobs };
    }
    if (args.path === `v1/jobs/${job.id}` && args.method === 'PUT') {
      updates.push(structuredClone(args.body));
      return update(args.body);
    }
    return { status: 200, body: [] };
  });
  await transport.resumeRelay();
  return { transport, updates, host, workspace };
}

it('ends a read whose result the relay refuses with the reason, not an expiry', async () => {
  const connectionId = crypto.randomUUID();
  const job = {
    id: crypto.randomUUID(),
    method: 'toolOutputImage',
    args: { runId: crypto.randomUUID(), toolId: 'claude:shot', index: 0, connectionId },
  };
  const { transport, updates } = await hostOf(job, (body) =>
    body.status === 'complete'
      ? { status: 413, body: { code: 'too_large', error: 'Request exceeds its size limit.' } }
      : { status: 200, body: {} },
  );
  const original = native.invoke.getMockImplementation()!;
  native.invoke.mockImplementation(async (command, args) =>
    command === 'read_tool_output_image'
      ? { mediaType: 'image/png', data: 'AAAA', bytes: 3 }
      : original(command, args),
  );
  await transport.pollRelay();
  await vi.waitFor(() => expect(updates.at(-1)?.status).toBe('error'));
  expect(updates.at(-2)).toMatchObject({ status: 'complete', result: { bytes: 3 } });
  expect(updates.at(-1)).toMatchObject({
    error: 'The result is larger than the relay accepts.',
  });
  expect(updates.at(-1).result).toBeUndefined();
  await transport.disconnectRelay();
});

it('answers reads of the tables, documents and videos it keeps for other devices from its store', async () => {
  const connectionId = crypto.randomUUID();
  const shown = { runId: crypto.randomUUID(), toolId: 'codex:call_01', index: 0, connectionId };
  const answers: Record<string, unknown> = {
    read_tool_output_table: {
      sheets: [{ name: 'Sales', rows: 5001, columns: 4, firstRow: 0, firstColumn: 0 }],
      sheet: 0,
      lengths: [6, 7, 9, 6],
      start: 200,
      rows: [['North', 'Q1', '27500,00', '8%']],
    },
    read_tool_output_document: { text: '# Quarterly report\n', bytes: 2582, complete: false },
    read_tool_output_file: { mediaType: 'video/mp4', data: 'AAAA', bytes: 3 },
  };
  for (const [method, command, args] of [
    ['toolOutputTable', 'read_tool_output_table', { ...shown, sheet: 0, start: 200, count: 200 }],
    ['toolOutputDocument', 'read_tool_output_document', { ...shown, head: 16_384 }],
    ['toolOutputFile', 'read_tool_output_file', shown],
  ] as const) {
    const job = { id: crypto.randomUUID(), method, args };
    const { transport, updates } = await hostOf(job);
    const original = native.invoke.getMockImplementation()!;
    native.invoke.mockImplementation(async (name, sent) =>
      name in answers ? answers[name] : original(name, sent),
    );
    await transport.pollRelay();
    await vi.waitFor(() => expect(updates.at(-1)?.status).toBe('complete'));
    expect(updates.at(-1).result).toEqual(answers[command]);
    // The computer reads the file its own call kept, named by the request's call alone.
    expect(native.invoke.mock.calls.filter(([name]) => name in answers)).toEqual([[command, args]]);
    await transport.disconnectRelay();
    native.invoke.mockReset();
    vi.resetModules();
  }
});

it('draws the views of a model it keeps once for other devices, and answers later requests with them', async () => {
  const connectionId = crypto.randomUUID();
  const runId = crypto.randomUUID();
  const request = { runId, toolId: 'claude:figure', index: 0 };
  const job = {
    id: crypto.randomUUID(),
    method: 'toolOutputModelViews',
    args: { ...request, connectionId },
  };
  const { transport, updates } = await hostOf(job);
  const view = { mediaType: 'image/webp', data: 'UklGRg==', bytes: 4, width: 1600, height: 1600 };
  let kept: (typeof view)[] = [];
  const stored: unknown[] = [];
  const original = native.invoke.getMockImplementation()!;
  native.invoke.mockImplementation(async (command, args) => {
    if (command === 'read_tool_output_model_views')
      return {
        format: 'glb',
        bytes: 40 * 1024 ** 2,
        ...(kept.length ? { renderer: modelViewsRenderer } : {}),
        views: kept,
      };
    if (command === 'read_tool_output_model_file') return new ArrayBuffer(16);
    if (command === 'store_tool_output_model_views') {
      stored.push(args);
      kept = (args.views as string[]).map((data) => ({ ...view, data }));
      return;
    }
    return original(command, args);
  });
  let drawn = () => {};
  scene.renderModelViews.mockReset();
  scene.renderModelViews.mockImplementation(
    () => new Promise((resolve) => (drawn = () => resolve(Array(8).fill(view)))),
  );
  await transport.pollRelay();
  // A request from this computer's own window for the same model shares the drawing.
  const same = transport.readToolOutputModelViews(runId, 'claude:figure', 0, connectionId);
  await vi.waitFor(() => expect(scene.renderModelViews).toHaveBeenCalledOnce());
  expect(scene.renderModelViews.mock.calls[0][1]).toBe('glb');
  drawn();
  await vi.waitFor(() => expect(updates.at(-1)?.status).toBe('complete'));
  expect(updates.at(-1).result.views).toEqual(Array(8).fill(view));
  expect((await same).views).toHaveLength(8);
  expect(scene.renderModelViews).toHaveBeenCalledOnce();
  expect(stored).toEqual([
    { ...request, renderer: modelViewsRenderer, views: Array(8).fill('UklGRg==') },
  ]);
  // Kept views answer the next request without reading the model again.
  const reads = () =>
    native.invoke.mock.calls.filter(([command]) => command === 'read_tool_output_model_file')
      .length;
  expect(reads()).toBe(1);
  expect(
    (await transport.readToolOutputModelViews(runId, 'claude:figure', 0, connectionId)).views,
  ).toHaveLength(8);
  expect(reads()).toBe(1);
  expect(scene.renderModelViews).toHaveBeenCalledOnce();
  // Views an earlier renderer kept are drawn again.
  native.invoke.mockImplementation(async (command, args) =>
    command === 'read_tool_output_model_views'
      ? { format: 'glb', bytes: 40 * 1024 ** 2, renderer: 0, views: kept }
      : command === 'read_tool_output_model_file'
        ? new ArrayBuffer(16)
        : command === 'store_tool_output_model_views'
          ? undefined
          : original(command, args),
  );
  scene.renderModelViews.mockResolvedValue(Array(8).fill(view));
  await transport.readToolOutputModelViews(runId, 'claude:figure', 0, connectionId);
  expect(scene.renderModelViews).toHaveBeenCalledTimes(2);
  // A model this computer keeps opens whole here, as raw bytes.
  expect(transport.modelFromAnotherComputer(connectionId)).toBe(false);
  const model = await transport.readToolOutputModel(runId, 'claude:figure', 0, 'glb', connectionId);
  expect(model.format).toBe('glb');
  expect(model.bytes.byteLength).toBe(16);
  await transport.disconnectRelay();
});

it('reads another computer’s model through the relay, whatever its size', async () => {
  const remote = crypto.randomUUID();
  const transport = await fixture(remote);
  expect(transport.modelFromAnotherComputer(remote)).toBe(true);
});

it("sends a job's question at once and its other events shortly after they arrive", async () => {
  const connectionId = crypto.randomUUID();
  const id = crypto.randomUUID();
  const job = {
    id,
    method: 'run',
    args: { connectionId, request: { runId: id, agent: { provider: 'claude' } } },
  };
  const { transport, updates } = await hostOf(job);
  let channel: { onmessage: (event: unknown) => void } | undefined;
  let finish = (_: unknown) => {};
  const original = native.invoke.getMockImplementation()!;
  native.invoke.mockImplementation(async (command, args) => {
    if (command !== 'run_agent') return original(command, args);
    channel = args.onEvent;
    return new Promise((resolve) => (finish = resolve));
  });
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'setInterval', 'clearInterval'] });
  await transport.pollRelay();
  for (let i = 0; i < 20 && !channel; i++) await vi.advanceTimersByTimeAsync(0);
  const sent = (kind: string) => updates.some((u) => u.events.some((e: any) => e.kind === kind));
  // The app sends events in numbered messages (src-tauri/src/reply_feed.rs).
  channel!.onmessage({ events: [{ kind: 'text', text: 'Checking the files' }], seq: 1 });
  await vi.advanceTimersByTimeAsync(0);
  expect(sent('text')).toBe(false);
  await vi.advanceTimersByTimeAsync(700);
  expect(sent('text')).toBe(true);
  channel!.onmessage({
    events: [
      {
        kind: 'question',
        question: {
          id: crypto.randomUUID(),
          revision: 1,
          status: 'pending',
          questions: [
            {
              id: 'scope',
              header: 'Scope',
              question: 'Which folder?',
              options: [{ label: 'src', description: '' }],
              multiSelect: false,
            },
          ],
        },
      },
    ],
    seq: 2,
  });
  // Sent without waiting for any timer, which a hidden window runs about once a minute.
  await vi.advanceTimersByTimeAsync(0);
  expect(sent('question')).toBe(true);
  finish('complete');
  vi.useRealTimers();
  await vi.waitFor(() => expect(updates.at(-1)?.status).toBe('complete'));
  await vi.waitFor(() => transport.disconnectRelay());
});

// A reply another device asked for runs on here while this window reloads
// (src-tauri/core/src/reply_feed.rs). `held` is how the relay answers for its request now.
async function reloadedHost(
  held: (job: Record<string, unknown>) => unknown,
  followReply?: (runId: string) => void,
) {
  const connectionId = crypto.randomUUID();
  const id = crypto.randomUUID();
  const job = {
    id,
    method: 'run',
    args: { connectionId, request: { runId: id, agent: { provider: 'claude' } } },
  };
  const { transport, updates, host } = await hostOf(job, undefined, followReply);
  const followed: string[] = [];
  const heartbeats: string[][] = [];
  let channel: { onmessage: (event: unknown) => void } | undefined;
  let emitted = 0;
  let finish = (_: unknown) => {};
  const original = native.invoke.getMockImplementation()!;
  native.invoke.mockImplementation(async (command, args) => {
    if (command === 'run_agent') throw new Error('The reply runs already.');
    if (command === 'follow_run') {
      followed.push(args.runId);
      channel = args.onEvent;
      return new Promise((resolve) => (finish = resolve));
    }
    if (command === 'relay_request' && args.path === 'v1/heartbeat')
      heartbeats.push(args.body.running);
    if (command === 'relay_request' && args.path === 'v1/jobs') return { status: 200, body: [] };
    if (command === 'relay_request' && args.path === `v1/jobs/${id}` && args.method === 'GET')
      return held({
        ...job,
        source: crypto.randomUUID(),
        target: host,
        status: 'running',
        events: [],
        cancel: false,
      });
    return original(command, args);
  });
  return {
    transport,
    updates,
    id,
    followed,
    heartbeats,
    emit: (event: unknown) => channel?.onmessage({ events: [event], seq: ++emitted }),
    finish: (end: unknown) => finish(end),
  };
}

it('goes on publishing a reply another device asked for after this window reloaded', async () => {
  const host = await reloadedHost((job) => ({ status: 200, body: job }));
  host.transport.resumeJobs([host.id]);
  await host.transport.pollRelay();
  // The relay keeps the request alive meanwhile, and the window follows the reply already
  // running instead of starting it again.
  expect(host.heartbeats[0]).toContain(host.id);
  await vi.waitFor(() => expect(host.followed).toEqual([host.id]));
  host.emit({ kind: 'text', text: 'Still checking the files' });
  await vi.waitFor(() =>
    expect(host.updates.at(-1)?.events).toContainEqual({
      kind: 'text',
      text: 'Still checking the files',
    }),
  );
  host.finish('complete');
  await vi.waitFor(() => expect(host.updates.at(-1)?.status).toBe('complete'));
  expect(host.transport.unresumedJobs()).toEqual([]);
  await vi.waitFor(() => host.transport.disconnectRelay());
});

it('ends a reply here once the relay no longer holds the request it answers', async () => {
  // The page follows such a reply like one of its own.
  const followReply = vi.fn();
  const host = await reloadedHost(
    () => ({ status: 404, body: { error: 'Request is gone.' } }),
    followReply,
  );
  host.transport.resumeJobs([host.id]);
  await host.transport.pollRelay();
  await vi.waitFor(() => expect(followReply).toHaveBeenCalledWith(host.id));
  expect(host.followed).toEqual([]);
  expect(host.updates).toEqual([]);
  expect(host.transport.unresumedJobs()).toEqual([]);
  await vi.waitFor(() => host.transport.disconnectRelay());
});

it('hands back the replies the relay never took up again, for the window to end itself', async () => {
  const host = await reloadedHost((job) => ({ status: 200, body: job }));
  host.transport.resumeJobs([host.id]);
  expect(host.transport.unresumedJobs()).toEqual([host.id]);
  await host.transport.pollRelay();
  expect(host.followed).toEqual([]);
  await vi.waitFor(() => host.transport.disconnectRelay());
});

it('keeps running the replies a reloaded window follows again, and interrupts the rest', async () => {
  const transport = await import('./transport');
  const workspace = initialWorkspace();
  const stillRunning = crypto.randomUUID();
  const reply = (runId: string) => ({
    id: crypto.randomUUID(),
    runId,
    role: 'assistant' as const,
    createdAt: '2026-10-19T12:25:27.485Z',
    status: 'running' as const,
    settings: settingsFor(workspace.preferences),
    blocks: [{ type: 'markdown' as const, text: 'Saving the updated screen now' }],
  });
  // A chat runs one reply at a time, so each reply is another chat's.
  for (const runId of [stillRunning, crypto.randomUUID()])
    workspace.conversations.push({
      id: crypto.randomUUID(),
      title: 'Edvisor PR Tracking',
      titleStatus: 'generated',
      createdAt: '2026-10-19T12:25:27.485Z',
      updatedAt: '2026-10-19T12:25:27.485Z',
      settings: settingsFor(workspace.preferences),
      messages: [reply(runId)],
    });
  native.invoke.mockImplementation(async (command) =>
    command === 'open_workspace' ? { whole: structuredClone(workspace) } : null,
  );
  const live = [{ runId: stillRunning, job: false, ended: false }];
  const [following, gone] = (await transport.loadWorkspace(undefined, live)).conversations.map(
    (c) => c.messages[0],
  );
  expect(following).toMatchObject({ status: 'running' });
  expect(following.error).toBeUndefined();
  expect(gone).toMatchObject({ status: 'cancelled', error: interruptedReplyError });
});

it('tells a page after the first one of the app process that the window reloaded', async () => {
  const transport = await import('./transport');
  native.invoke.mockImplementation(async (command) =>
    command === 'app_session'
      ? { id: crypto.randomUUID(), startedAt: 1_790_000_000_000, reloaded: true }
      : null,
  );
  expect(await transport.appSession()).toMatchObject({ reloaded: true });
  native.invoke.mockImplementation(async (command) =>
    command === 'app_session' ? { id: crypto.randomUUID(), startedAt: 1_790_000_000_000 } : null,
  );
  expect(await transport.appSession()).toMatchObject({ reloaded: false });
});

it('routes MCP management and OAuth polling to the exact selected host', async () => {
  const connectionId = crypto.randomUUID();
  const transport = await fixture(connectionId);
  await transport.resumeRelay();
  const original = native.invoke.getMockImplementation()!;
  native.invoke.mockImplementation(async (command, args) => {
    if (command === 'relay_request' && args.path.startsWith('v1/jobs/'))
      return {
        status: 200,
        body: {
          status: 'complete',
          events: [],
          result: { status: 'pending', servers: [], message: 'Waiting', operationId: 'synthetic' },
        },
      };
    return original(command, args);
  });
  const action = { kind: 'authenticate' as const, name: 'docs' };
  await transport.manageMcp({ provider: 'codex', connectionId }, undefined, undefined, action);
  const call = native.invoke.mock.calls.find(
    ([command, args]) =>
      command === 'relay_request' && args.method === 'POST' && args.path === 'v1/jobs',
  );
  expect(call?.[1].body).toMatchObject({
    method: 'mcp',
    args: { provider: 'codex', connectionId, action },
  });
  expect(native.invoke.mock.calls.some(([command]) => command === 'manage_mcp')).toBe(false);
  await transport.disconnectRelay();
  await expect(
    transport.manageMcp({ provider: 'codex', connectionId }, undefined, undefined, action),
  ).rejects.toThrow();
  expect(native.invoke.mock.calls.some(([command]) => command === 'manage_mcp')).toBe(false);
});

it('routes bounded mention discovery to its selected host and rejects offline fallback', async () => {
  const connectionId = crypto.randomUUID();
  const transport = await fixture(connectionId);
  await transport.resumeRelay();
  const original = native.invoke.getMockImplementation()!;
  const result = {
    entries: [{ kind: 'file', name: 'file.ts', path: '/remote/file.ts', token: '@file.ts' }],
    truncated: false,
    notice: '',
  };
  native.invoke.mockImplementation(async (command, args) => {
    if (command === 'relay_request' && args.path.startsWith('v1/jobs/'))
      return { status: 200, body: { status: 'complete', events: [], result } };
    return original(command, args);
  });
  const location = {
    computerId: crypto.randomUUID(),
    environmentId: crypto.randomUUID(),
    path: '/remote',
  };
  expect(
    await transport.searchMentions({ provider: 'codex', connectionId }, location, 'file', 'fi'),
  ).toEqual(result);
  const call = native.invoke.mock.calls.find(
    ([command, args]) =>
      command === 'relay_request' && args.method === 'POST' && args.path === 'v1/jobs',
  );
  expect(call?.[1].body).toMatchObject({
    method: 'mentions',
    args: { provider: 'codex', connectionId, location, kind: 'file', query: 'fi' },
  });
  expect(native.invoke.mock.calls.some(([command]) => command === 'search_mentions')).toBe(false);
  await transport.disconnectRelay();
  await expect(
    transport.searchMentions({ provider: 'codex', connectionId }, location, 'file', 'fi'),
  ).rejects.toThrow();
  expect(native.invoke.mock.calls.some(([command]) => command === 'search_mentions')).toBe(false);
});

// A reply was streaming when power was lost. The relay kept a later checkpoint than the
// last sync; the restarted app restored its own saved copy as interrupted.
async function restartedDevice(ownsRun: boolean) {
  const transport = await import('./transport');
  const workspace = initialWorkspace();
  const host = crypto.randomUUID(),
    computerId = crypto.randomUUID(),
    connectionId = crypto.randomUUID(),
    accountId = crypto.randomUUID();
  workspace.fleet.computers.push({ id: computerId, name: 'Host' });
  workspace.fleet.environments.push({ id: host, computerId, name: 'Host', platform: 'windows' });
  workspace.fleet.accounts.push({
    id: accountId,
    provider: 'claude',
    name: 'Host',
    purpose: 'personal',
  });
  workspace.fleet.connections.push({
    id: connectionId,
    accountId,
    environmentId: host,
    profile: 'existing',
  });
  const settings = { ...settingsFor(workspace.preferences, 'claude'), connectionId };
  const runId = crypto.randomUUID();
  workspace.conversations.push({
    id: crypto.randomUUID(),
    settings,
    title: 'Outage',
    createdAt: '2026-09-21',
    updatedAt: '2026-09-21',
    location: { computerId, environmentId: host, path: '' },
    messages: [
      {
        id: crypto.randomUUID(),
        role: 'user',
        createdAt: '2026-09-21',
        status: 'complete',
        blocks: [{ type: 'markdown', text: 'Build it' }],
      },
      {
        id: crypto.randomUUID(),
        runId,
        role: 'assistant',
        createdAt: '2026-09-21',
        status: 'running',
        settings,
        blocks: [{ type: 'markdown', text: 'Working' }],
      },
    ],
  });
  const base = sharedWorkspace(workspace);
  const remote = structuredClone(base);
  remote.conversations[0].messages[1].blocks = [{ type: 'markdown', text: 'Working on it' }];
  const restored = restoreWorkspace(structuredClone(workspace));
  expect(restored.conversations[0].messages[1]).toMatchObject({
    status: 'cancelled',
    error: interruptedReplyError,
  });
  const applied: SharedWorkspace[] = [];
  transport.configureRuntime({
    installation: {
      id: ownsRun ? host : crypto.randomUUID(),
      computerId: ownsRun ? computerId : crypto.randomUUID(),
      name: 'QA',
      platform: 'windows',
    },
    workspace: () => restored,
    shared: () => sharedWorkspace(restored),
    ...chatRuntime(() => restored),
    fleet: () => restored.fleet,
    statuses: () => ({}),
    localRuns: () => [],
    apply: async (value) => {
      applied.push(value);
    },
    checkpointRun: async () => {},
  });
  const puts: SharedWorkspace[] = [];
  native.invoke.mockImplementation(async (command, args) => {
    if (command === 'relay_resume') return 'https://relay.example.com/';
    if (command === 'open_sync_state')
      return { whole: { url: 'https://relay.example.com', instanceId: 'same-relay', base } };
    if (command !== 'relay_request') return null;
    if (args.path === 'v1/state' && args.method === 'GET')
      return { status: 200, body: { instanceId: 'same-relay', workspace: remote, revision: 1 } };
    if (args.path === 'v1/state' && args.method === 'PUT') {
      puts.push(args.body.workspace);
      return {
        status: 200,
        body: { instanceId: 'same-relay', workspace: args.body.workspace, revision: 2 },
      };
    }
    return { status: 200, body: [] };
  });
  expect(await transport.resumeRelay()).toBe(true);
  expect(await transport.pollRelay()).toEqual([]);
  return { puts, applied };
}

it('publishes the restarted execution host’s interrupted reply over a newer running checkpoint', async () => {
  const { puts, applied } = await restartedDevice(true);
  expect(puts).toHaveLength(1);
  const reply = puts[0].conversations[0].messages[1];
  expect(reply).toMatchObject({ status: 'cancelled', error: interruptedReplyError });
  expect(reply.blocks).toEqual([{ type: 'markdown', text: 'Working on it' }]);
  expect(applied.at(-1)?.conversations[0].messages[1]).toMatchObject({
    status: 'cancelled',
    error: interruptedReplyError,
  });
});

it('ends a reply this computer runs without its run once the relay holds no request for it', async () => {
  // A conflict copy an earlier release made kept its reply running, while the run went on in the
  // original chat: Stop changed nothing and the chat waited for good (2026-10-15).
  const transport = await import('./transport');
  const workspace = initialWorkspace();
  const ids = () => ({
    environment: crypto.randomUUID(),
    computer: crypto.randomUUID(),
    account: crypto.randomUUID(),
    connection: crypto.randomUUID(),
  });
  const here = ids(),
    there = ids();
  for (const [computer, name] of [
    [here, 'Desktop'],
    [there, 'VPS'],
  ] as const) {
    workspace.fleet.computers.push({ id: computer.computer, name });
    workspace.fleet.environments.push({
      id: computer.environment,
      computerId: computer.computer,
      name,
      platform: 'windows',
    });
    workspace.fleet.accounts.push({
      id: computer.account,
      provider: 'claude',
      name,
      purpose: 'personal',
    });
    workspace.fleet.connections.push({
      id: computer.connection,
      accountId: computer.account,
      environmentId: computer.environment,
      profile: 'existing',
    });
  }
  const chat = (title: string, on: typeof here, status: 'running' | 'complete' = 'running') => {
    const settings = {
      ...settingsFor(workspace.preferences, 'claude'),
      connectionId: on.connection,
    };
    const conversation: Conversation = {
      id: crypto.randomUUID(),
      settings,
      title,
      createdAt: '2026-10-15',
      updatedAt: '2026-10-15',
      location: { computerId: on.computer, environmentId: on.environment, path: '' },
      messages: [
        {
          id: crypto.randomUUID(),
          role: 'user',
          createdAt: '2026-10-15',
          status: 'complete',
          blocks: [{ type: 'markdown', text: 'Install Chunky' }],
        },
        {
          id: crypto.randomUUID(),
          runId: crypto.randomUUID(),
          role: 'assistant',
          createdAt: '2026-10-15',
          status,
          settings,
          blocks: [{ type: 'markdown', text: 'Configuring Chunky' }],
        },
      ],
    };
    workspace.conversations.push(conversation);
    return { conversationId: conversation.id, messageId: conversation.messages[1].id };
  };
  const copied = chat('Copied', here);
  // Another device's request, which this computer takes with its next poll.
  const requested = chat('Requested', here);
  const live = chat('Live', here);
  chat('Elsewhere', there);
  chat('Finished', here, 'complete');
  const run = (reply: { messageId: string }) =>
    workspace.conversations.flatMap((c) => c.messages).find((m) => m.id === reply.messageId)!
      .runId!;
  transport.configureRuntime({
    installation: {
      id: here.environment,
      computerId: here.computer,
      name: 'Desktop',
      platform: 'windows',
    },
    workspace: () => workspace,
    shared: () => sharedWorkspace(workspace),
    ...chatRuntime(() => workspace),
    fleet: () => workspace.fleet,
    statuses: () => ({}),
    localRuns: () => [run(live)],
    apply: async () => {},
    checkpointRun: async () => {},
  });
  const asked: string[] = [];
  native.invoke.mockImplementation(async (command, args) => {
    if (command === 'relay_resume') return 'https://relay.example.com/';
    if (command === 'open_sync_state') return { whole: null };
    if (command !== 'relay_request') return null;
    if (args.path === 'v1/state/revision')
      return { status: 200, body: { instanceId: 'same-relay', revision: 1 } };
    if (args.path.startsWith('v1/jobs/')) {
      asked.push(args.path.slice('v1/jobs/'.length));
      return args.path.endsWith(run(requested))
        ? { status: 200, body: { id: run(requested), status: 'queued' } }
        : { status: 404, body: { error: 'Request is no longer available.' } };
    }
    return { status: 200, body: [] };
  });
  // Without the relay this computer cannot tell another device's request from an abandoned reply.
  expect(await transport.abandonedReplies(workspace.conversations)).toEqual([]);
  expect(asked).toEqual([]);
  expect(await transport.resumeRelay()).toBe(true);
  // Found, then ended by a check 20 seconds on.
  vi.setSystemTime(new Date('2026-10-15T16:00:00Z'));
  expect(await transport.abandonedReplies(workspace.conversations)).toEqual([]);
  expect(asked.sort()).toEqual([run(copied), run(requested)].sort());
  vi.setSystemTime(new Date('2026-10-15T16:00:19Z'));
  expect(await transport.abandonedReplies(workspace.conversations)).toEqual([]);
  vi.setSystemTime(new Date('2026-10-15T16:00:21Z'));
  expect(await transport.abandonedReplies(workspace.conversations)).toEqual([copied]);
  expect(asked.every((runId) => [run(copied), run(requested)].includes(runId))).toBe(true);
  // A reply the user stops ends at the first check; one with a request waiting never does.
  const stopped = chat('Stopped', here);
  expect(await transport.abandonedReplies(workspace.conversations, stopped.conversationId)).toEqual(
    [copied, stopped],
  );
  expect(
    await transport.abandonedReplies(workspace.conversations, requested.conversationId),
  ).toEqual([copied]);
  // The other computer's reply, the live run and the finished reply are never asked about.
  expect(new Set(asked)).toEqual(new Set([run(copied), run(requested), run(stopped)]));
});

it('keeps following a run another computer still executes after this device restarts', async () => {
  const { puts, applied } = await restartedDevice(false);
  expect(puts).toHaveLength(0);
  const reply = applied.at(-1)?.conversations[0].messages[1];
  expect(reply).toMatchObject({ status: 'running' });
  expect(reply?.error).toBeUndefined();
  expect(reply?.blocks).toEqual([{ type: 'markdown', text: 'Working on it' }]);
});

// A server and a desktop each with a chat whose reply was running when the server stopped.
function serverAndDesktop() {
  const workspace = initialWorkspace();
  const ids = () => ({
    environment: crypto.randomUUID(),
    computer: crypto.randomUUID(),
    account: crypto.randomUUID(),
    connection: crypto.randomUUID(),
  });
  const server = ids(),
    desktop = ids();
  for (const [host, platform] of [
    [server, 'linux'],
    [desktop, 'windows'],
  ] as const) {
    workspace.fleet.computers.push({ id: host.computer, name: platform });
    workspace.fleet.environments.push({
      id: host.environment,
      computerId: host.computer,
      name: platform,
      platform,
    });
    workspace.fleet.accounts.push({
      id: host.account,
      provider: 'claude',
      name: platform,
      purpose: 'personal',
    });
    workspace.fleet.connections.push({
      id: host.connection,
      accountId: host.account,
      environmentId: host.environment,
      profile: 'existing',
    });
    const settings = { ...settingsFor(workspace.preferences, 'claude'), connectionId: host.connection };
    workspace.conversations.push({
      id: crypto.randomUUID(),
      settings,
      title: platform,
      createdAt: '2026-10-10',
      updatedAt: '2026-10-10',
      location: { computerId: host.computer, environmentId: host.environment, path: '' },
      messages: [
        {
          id: crypto.randomUUID(),
          role: 'user',
          createdAt: '2026-10-10',
          status: 'complete',
          blocks: [{ type: 'markdown', text: 'Build it' }],
        },
        {
          id: crypto.randomUUID(),
          runId: crypto.randomUUID(),
          role: 'assistant',
          createdAt: '2026-10-10',
          status: 'running',
          settings,
          backgroundWait: 1,
          blocks: [{ type: 'markdown', text: 'Working' }],
        },
      ],
    });
  }
  const installation = (isServer: boolean) => ({
    id: server.environment,
    computerId: server.computer,
    name: 'VPS',
    platform: 'linux' as const,
    ...(isServer ? { server: true } : {}),
  });
  return { workspace, installation };
}

it('interrupts only the replies a restarted server ran, leaving other computers’ replies running', async () => {
  const transport = await import('./transport');
  const { workspace, installation } = serverAndDesktop();
  native.invoke.mockImplementation(async (command) =>
    command === 'open_workspace' ? { whole: structuredClone(workspace) } : null,
  );
  const replies = (loaded: Workspace) => loaded.conversations.map((c) => c.messages[1]);
  const [own, other] = replies(await transport.loadWorkspace(installation(true)));
  expect(own).toMatchObject({ status: 'cancelled', error: interruptedReplyError });
  expect(own.backgroundWait).toBeUndefined();
  expect(other).toMatchObject({ status: 'running', backgroundWait: 1 });
  expect(other.error).toBeUndefined();
  // A desktop app that restarts still reads every reply it saved as running as interrupted.
  expect(replies(await transport.loadWorkspace(installation(false))).map((m) => m.status)).toEqual(
    ['cancelled', 'cancelled'],
  );
});

it('never reports a chat a server shows as read, so phone alerts keep coming', async () => {
  for (const isServer of [true, false]) {
    vi.resetModules();
    const transport = await import('./transport');
    const { workspace, installation } = serverAndDesktop();
    transport.configureRuntime({
      installation: installation(isServer),
      workspace: () => workspace,
      shared: () => sharedWorkspace(workspace),
      ...chatRuntime(() => workspace),
      fleet: () => workspace.fleet,
      statuses: () => ({}),
      localRuns: () => [],
      apply: async () => {},
      checkpointRun: async () => {},
    });
    const shared = sharedWorkspace(workspace);
    const views: unknown[] = [];
    native.invoke.mockImplementation(async (command, args) => {
      if (command === 'relay_resume') return 'https://relay.example.com/';
      if (command === 'open_sync_state')
        return {
          whole: { url: 'https://relay.example.com', instanceId: 'same-relay', base: shared },
        };
      if (command !== 'relay_request') return null;
      if (args.path === 'v1/notification-view') views.push(args.body.conversationId);
      return {
        status: 200,
        body:
          args.path === 'v1/state'
            ? { instanceId: 'same-relay', workspace: shared, revision: 0 }
            : [],
      };
    });
    // Its window is shown and has focus, as a window on a virtual display may.
    vi.stubGlobal('window', new EventTarget());
    vi.stubGlobal(
      'document',
      Object.assign(new EventTarget(), { visibilityState: 'visible', hasFocus: () => true }),
    );
    const open = workspace.conversations[0].id;
    const stop = transport.watchNotificationView(() => open);
    expect(await transport.resumeRelay()).toBe(true);
    await transport.publishNotificationView();
    expect(views.length).toBeGreaterThan(0);
    expect(new Set(views)).toEqual(new Set([isServer ? null : open]));
    stop();
    await transport.disconnectRelay();
  }
});

it('saves a host Undo receipt into the live workspace once, including requests from a Viewer', async () => {
  const transport = await import('./transport');
  const workspace = initialWorkspace();
  const runId = crypto.randomUUID(),
    conversationId = crypto.randomUUID();
  workspace.conversations.push({
    id: conversationId,
    title: 'Undo',
    createdAt: '2026-09-19',
    updatedAt: '2026-09-19',
    settings: { provider: 'codex', model: '', reasoning: '', instructions: '' },
    messages: [
      {
        id: crypto.randomUUID(),
        runId,
        role: 'assistant',
        status: 'complete',
        createdAt: '2026-09-19',
        blocks: [],
      },
    ],
  });
  const apply = vi.fn(async (shared) => {
    workspace.conversations = shared.conversations;
  });
  transport.configureRuntime({
    installation: {
      id: crypto.randomUUID(),
      computerId: crypto.randomUUID(),
      name: 'QA',
      platform: 'windows',
    },
    workspace: () => workspace,
    shared: () => sharedWorkspace(workspace),
    ...chatRuntime(() => workspace),
    fleet: () => workspace.fleet,
    statuses: () => ({}),
    localRuns: () => [],
    apply,
    checkpointRun: async () => {},
  });
  native.invoke.mockResolvedValue({ files: ['example.txt'], undone: true });
  await transport.undoFiles(conversationId, runId, undefined, true);
  await transport.undoFiles(conversationId, runId, undefined, true);
  expect(apply).toHaveBeenCalledTimes(1);
  expect(workspace.conversations[0].historyRevision).toBe(1);
  expect(workspace.conversations[0].messages[0].filesUndone).toBe(true);
  expect(native.invoke).toHaveBeenCalledWith('undo_files', {
    conversationId,
    runId,
    connectionId: undefined,
    commit: true,
  });
});

async function fixture(remoteConnection?: string) {
  const transport = await import('./transport');
  const workspace = initialWorkspace();
  if (remoteConnection) {
    const host = crypto.randomUUID(),
      computer = crypto.randomUUID(),
      account = crypto.randomUUID();
    workspace.fleet.computers.push({ id: computer, name: 'Remote' });
    workspace.fleet.environments.push({
      id: host,
      computerId: computer,
      name: 'Remote',
      platform: 'linux',
    });
    workspace.fleet.accounts.push({
      id: account,
      name: 'Remote Gemini',
      provider: 'gemini',
      purpose: 'personal',
    });
    workspace.fleet.connections.push({
      id: remoteConnection,
      accountId: account,
      environmentId: host,
      profile: 'existing',
    });
  }
  const shared = sharedWorkspace(workspace);
  transport.configureRuntime({
    installation: {
      id: crypto.randomUUID(),
      computerId: crypto.randomUUID(),
      name: 'QA',
      platform: 'windows',
    },
    workspace: () => workspace,
    shared: () => sharedWorkspace(workspace),
    ...chatRuntime(() => workspace),
    fleet: () => workspace.fleet,
    statuses: () => ({}),
    localRuns: () => [],
    apply: async () => {},
    checkpointRun: async () => {},
  });
  native.invoke.mockImplementation(async (command, args) => {
    if (command === 'relay_resume') return 'https://relay.example.com/';
    if (command === 'open_sync_state')
      return {
        whole: { url: 'https://relay.example.com', instanceId: 'same-relay', base: shared },
      };
    if (command === 'relay_request')
      return {
        status: 200,
        body:
          args.path === 'v1/state'
            ? { instanceId: 'same-relay', workspace: shared, revision: 0 }
            : [],
      };
    return null;
  });
  return transport;
}

it('restores native pairing without sending its key through IPC and resumes heartbeats', async () => {
  const transport = await fixture();
  expect(await transport.resumeRelay()).toBe(true);
  expect(await transport.pollRelay()).toEqual([]);
  expect(native.invoke).toHaveBeenCalledWith('relay_resume');
  expect(native.invoke.mock.calls.some(([command]) => command === 'relay_connect')).toBe(false);
  expect(
    native.invoke.mock.calls.some(
      ([command, args]) => command === 'relay_request' && args.path === 'v1/heartbeat',
    ),
  ).toBe(true);
});

it('has chats a stop cut off go on through the computer of each, and says which could not', async () => {
  const connection = crypto.randomUUID();
  const transport = await fixture(connection);
  await transport.resumeRelay();
  const [here, there, other] = [crypto.randomUUID(), crypto.randomUUID(), crypto.randomUUID()];
  const reply = crypto.randomUUID();
  const original = native.invoke.getMockImplementation()!;
  let ended: unknown = {
    status: 'complete',
    events: [],
    result: [{ chat: other, error: 'Busy.' }],
  };
  native.invoke.mockImplementation(async (command, args) => {
    if (command === 'relay_request' && args.path.startsWith('v1/jobs/'))
      return { status: 200, body: ended };
    if (command === 'go_on_after_stop') return [];
    return original(command, args);
  });
  const requestId = crypto.randomUUID();
  const answer = { requestId, answers: [{ id: 'where', values: ['Disk'] }], skipped: false };
  const settings = {
    provider: 'claude' as const,
    model: 'opus',
    reasoning: '' as const,
    instructions: '',
  };
  const far = { ...settings, connectionId: connection };
  const chats = [
    { chat: here, reply, settings },
    { chat: there, reply, settings: far, answer },
    { chat: other, reply, settings: { ...far, model: 'sonnet' } },
  ];
  expect(await transport.goOnAfterStop(chats)).toEqual([{ chat: other, error: 'Busy.' }]);
  expect(native.invoke).toHaveBeenCalledWith('go_on_after_stop', {
    connectionId: undefined,
    chats: [{ chat: here, reply, settings }],
  });
  const asked = native.invoke.mock.calls.find(
    ([, args]) => args?.path === 'v1/jobs' && args.method === 'POST',
  )?.[1].body;
  expect(asked.method).toBe('goOn');
  expect(asked.args).toEqual({
    connectionId: connection,
    chats: [
      { chat: there, reply, settings: far, answer },
      { chat: other, reply, settings: { ...far, model: 'sonnet' } },
    ],
  });
  // A computer that cannot be asked leaves its own chats where they are, and no other.
  ended = { status: 'error', events: [], error: 'That computer is offline.' };
  expect(await transport.goOnAfterStop(chats)).toEqual([
    { chat: there, error: 'That computer is offline.' },
    { chat: other, error: 'That computer is offline.' },
  ]);
});

it('routes steering to the original remote connection without starting or falling back to a local run', async () => {
  const connection = crypto.randomUUID(),
    runId = crypto.randomUUID();
  const transport = await fixture(connection);
  await transport.resumeRelay();
  const input = { id: crypto.randomUUID(), text: 'Check the tests first' };
  const original = native.invoke.getMockImplementation()!;
  native.invoke.mockImplementation(async (command, args) => {
    if (command === 'relay_request' && args.path.startsWith('v1/jobs/'))
      return { status: 200, body: { status: 'complete', events: [] } };
    return original(command, args);
  });
  await transport.steerRun(runId, input, connection);
  const call = native.invoke.mock.calls.find(([, args]) => args?.path === 'v1/jobs');
  expect(call?.[1].body.args).toEqual({ runId, input, connectionId: connection });
  expect(call?.[1].body.method).toBe('steer');
  expect(
    native.invoke.mock.calls.some(
      ([command]) => command === 'steer_run' || command === 'run_agent',
    ),
  ).toBe(false);
});

it('keeps a pending question when an older relay drops it from a successful save', async () => {
  const transport = await fixture();
  const workspace = initialWorkspace();
  const now = new Date().toISOString();
  const question = {
    id: crypto.randomUUID(),
    revision: 1,
    status: 'pending' as const,
    questions: [
      { id: 'color', header: 'Color', question: 'Choose a color', options: [], multiSelect: false },
    ],
  };
  workspace.conversations.push({
    id: crypto.randomUUID(),
    title: 'Waiting for input',
    createdAt: now,
    updatedAt: now,
    settings: { provider: 'claude', model: 'opus', reasoning: '', instructions: '' },
    messages: [
      {
        id: crypto.randomUUID(),
        role: 'assistant',
        createdAt: now,
        runId: crypto.randomUUID(),
        status: 'running',
        blocks: [],
        questions: [question],
      },
    ],
  });
  let current: Workspace = workspace;
  transport.configureRuntime({
    installation: {
      id: crypto.randomUUID(),
      computerId: crypto.randomUUID(),
      name: 'QA',
      platform: 'windows',
    },
    workspace: () => current,
    shared: () => sharedWorkspace(current),
    ...chatRuntime(() => current),
    fleet: () => current.fleet,
    statuses: () => ({}),
    localRuns: () => [],
    apply: async (value) => {
      current = { ...current, ...value };
    },
    checkpointRun: async () => {},
  });
  const original = native.invoke.getMockImplementation()!;
  let remote = emptyShared();
  native.invoke.mockImplementation(async (command, args) => {
    if (command === 'relay_request' && args.path === 'v1/state') {
      if (args.method === 'PUT') {
        remote = structuredClone(args.body.workspace);
        for (const chat of remote.conversations)
          for (const message of chat.messages) delete message.questions;
      }
      return { status: 200, body: { instanceId: 'same-relay', revision: 0, workspace: remote } };
    }
    return original(command, args);
  });
  await transport.resumeRelay();
  for (let i = 0; i < 3; i++) {
    await transport.pollRelay();
    expect(current.conversations[0].messages[0].questions).toEqual([question]);
    expect(current.conversations[0].messages[0].status).toBe('running');
  }
});

it('keeps a compaction’s place in the work when an older relay drops it from a successful save', async () => {
  const transport = await fixture();
  const workspace = initialWorkspace();
  const now = new Date().toISOString();
  const compaction = {
    id: 'compaction-1',
    revision: 2,
    status: 'complete' as const,
    trigger: 'auto' as const,
    preTokens: 967265,
    postTokens: 8081,
    after: 3,
  };
  workspace.conversations.push({
    id: crypto.randomUUID(),
    title: 'Compacted on the way',
    createdAt: now,
    updatedAt: now,
    settings: { provider: 'claude', model: 'opus', reasoning: '', instructions: '' },
    messages: [
      {
        id: crypto.randomUUID(),
        role: 'assistant',
        createdAt: now,
        runId: crypto.randomUUID(),
        status: 'complete',
        blocks: [{ type: 'markdown', text: 'Done.' }],
        compactions: [compaction],
      },
    ],
  });
  let current: Workspace = workspace;
  transport.configureRuntime({
    installation: {
      id: crypto.randomUUID(),
      computerId: crypto.randomUUID(),
      name: 'QA',
      platform: 'windows',
    },
    workspace: () => current,
    shared: () => sharedWorkspace(current),
    ...chatRuntime(() => current),
    fleet: () => current.fleet,
    statuses: () => ({}),
    localRuns: () => [],
    apply: async (value) => {
      current = { ...current, ...value };
    },
    checkpointRun: async () => {},
  });
  const original = native.invoke.getMockImplementation()!;
  let remote = emptyShared();
  native.invoke.mockImplementation(async (command, args) => {
    if (command === 'relay_request' && args.path === 'v1/state') {
      if (args.method === 'PUT') {
        remote = structuredClone(args.body.workspace);
        // An older relay's schema knows the marker, not its place.
        for (const chat of remote.conversations)
          for (const message of chat.messages)
            for (const marker of message.compactions ?? []) delete marker.after;
      }
      return { status: 200, body: { instanceId: 'same-relay', revision: 0, workspace: remote } };
    }
    return original(command, args);
  });
  await transport.resumeRelay();
  for (let i = 0; i < 3; i++) {
    await transport.pollRelay();
    expect(current.conversations[0].messages[0].compactions).toEqual([compaction]);
  }
});

it('keeps a steer’s place in the work when an older relay drops it from a successful save', async () => {
  const transport = await fixture();
  const workspace = initialWorkspace();
  const now = new Date().toISOString();
  const runId = crypto.randomUUID();
  const steering = [{ id: crypto.randomUUID(), runId, sequence: 1, text: 'Keep the old colors' }];
  const steeringPlaces = [{ id: steering[0].id, after: 3, at: now }];
  workspace.conversations.push({
    id: crypto.randomUUID(),
    title: 'Steered on the way',
    createdAt: now,
    updatedAt: now,
    settings: { provider: 'claude', model: 'opus', reasoning: '', instructions: '' },
    messages: [
      {
        id: crypto.randomUUID(),
        role: 'assistant',
        createdAt: now,
        runId,
        status: 'complete',
        blocks: [{ type: 'markdown', text: 'Done.' }],
        steering,
        steeringPlaces,
      },
    ],
  });
  let current: Workspace = workspace;
  transport.configureRuntime({
    installation: {
      id: crypto.randomUUID(),
      computerId: crypto.randomUUID(),
      name: 'QA',
      platform: 'windows',
    },
    workspace: () => current,
    shared: () => sharedWorkspace(current),
    ...chatRuntime(() => current),
    fleet: () => current.fleet,
    statuses: () => ({}),
    localRuns: () => [],
    apply: async (value) => {
      current = { ...current, ...value };
    },
    checkpointRun: async () => {},
  });
  const original = native.invoke.getMockImplementation()!;
  let remote = emptyShared();
  native.invoke.mockImplementation(async (command, args) => {
    if (command === 'relay_request' && args.path === 'v1/state') {
      if (args.method === 'PUT') {
        remote = structuredClone(args.body.workspace);
        // An older relay's schema knows the receipts, not the places kept beside them.
        for (const chat of remote.conversations)
          for (const message of chat.messages) delete message.steeringPlaces;
      }
      return { status: 200, body: { instanceId: 'same-relay', revision: 0, workspace: remote } };
    }
    return original(command, args);
  });
  await transport.resumeRelay();
  for (let i = 0; i < 3; i++) {
    await transport.pollRelay();
    expect(current.conversations[0].messages[0].steering).toEqual(steering);
    expect(current.conversations[0].messages[0].steeringPlaces).toEqual(steeringPlaces);
  }
});

// A paired desktop whose relay keeps revisions like the real one. Given `lacking`, the relay
// keeps an image store, and those are the hashes it still lacks after this computer uploads.
async function settledRelay(revisionEndpoint = true, lacking?: Set<string>) {
  const transport = await import('./transport');
  const workspace = initialWorkspace();
  workspace.conversations.push({
    id: crypto.randomUUID(),
    title: 'Settled chat',
    createdAt: '2026-09-24',
    updatedAt: '2026-09-24',
    settings: { provider: 'codex', model: '', reasoning: '', instructions: '' },
    messages: [],
  });
  // A Codex account connected here and on another computer.
  const installation = {
    id: crypto.randomUUID(),
    computerId: crypto.randomUUID(),
    name: 'QA',
    platform: 'windows' as const,
  };
  const peer = crypto.randomUUID(),
    peerComputer = crypto.randomUUID(),
    account = crypto.randomUUID(),
    here = crypto.randomUUID(),
    there = crypto.randomUUID();
  workspace.fleet.computers.push(
    { id: installation.computerId, name: 'QA' },
    { id: peerComputer, name: 'Peer' },
  );
  workspace.fleet.environments.push(
    { id: installation.id, computerId: installation.computerId, name: 'QA', platform: 'windows' },
    { id: peer, computerId: peerComputer, name: 'Peer', platform: 'linux' },
  );
  workspace.fleet.accounts.push({
    id: account,
    provider: 'codex',
    name: 'Codex',
    purpose: 'personal',
  });
  workspace.fleet.connections.push(
    { id: here, accountId: account, environmentId: installation.id, profile: 'existing' },
    { id: there, accountId: account, environmentId: peer, profile: 'existing' },
  );
  const local = { changes: 0, reads: 0, runs: [] as string[], monitoring: [] as string[] };
  const apply = vi.fn(async (value: SharedWorkspace) => {
    Object.assign(workspace, value);
  });
  transport.configureRuntime({
    installation,
    monitoring: () => local.monitoring,
    workspace: () => {
      local.reads++;
      return workspace;
    },
    shared: () => {
      local.reads++;
      return sharedWorkspace(workspace);
    },
    ...chatRuntime(() => workspace),
    fleet: () => workspace.fleet,
    revision: () => local.changes,
    statuses: () => ({}),
    localRuns: () => local.runs,
    apply,
    checkpointRun: async () => {},
  });
  const relay = {
    revision: 5,
    workspace: sharedWorkspace(workspace),
    presence: [] as unknown[],
    // Workspace requests wait for this, or fail, while the presence and job routes still answer.
    hold: undefined as Promise<void> | undefined,
    failing: false,
  };
  const requests: string[] = [];
  native.invoke.mockImplementation(async (command, args) => {
    if (command === 'relay_resume') return 'https://relay.example.com/';
    if (command === 'open_sync_state')
      return {
        whole: {
          url: 'https://relay.example.com',
          instanceId: 'same-relay',
          base: relay.workspace,
        },
      };
    if (command === 'save_sync_state') requests.push('save_sync_state');
    if (command === 'upload_chat_images') {
      requests.push('upload_chat_images');
      return args.hashes.filter((hash: string) => lacking?.has(hash));
    }
    if (command !== 'relay_request') return null;
    requests.push(`${args.method} ${args.path}`);
    if (args.path.startsWith('v1/state')) {
      await relay.hold;
      if (relay.failing) return { status: 500, body: { error: 'Relay storage failed.' } };
    }
    // A relay without the incremental routes. Its whole-state path is what these cases cover.
    if (args.path.startsWith('v1/state/manifest'))
      return { status: 404, body: { error: 'Unknown relay operation.' } };
    if (args.path === 'v1/state/revision')
      return revisionEndpoint
        ? {
            status: 200,
            body: {
              instanceId: 'same-relay',
              revision: relay.revision,
              ...(lacking ? { images: 1 } : {}),
            },
          }
        : { status: 404, body: { error: 'Unknown relay operation.' } };
    if (args.path === 'v1/state' && args.method === 'PUT') {
      relay.revision++;
      relay.workspace = args.body.workspace;
    }
    if (args.path === 'v1/state')
      return {
        status: 200,
        body: { instanceId: 'same-relay', revision: relay.revision, workspace: relay.workspace },
      };
    return { status: 200, body: args.path === 'v1/heartbeat' ? relay.presence : [] };
  });
  expect(await transport.resumeRelay()).toBe(true);
  // Connecting asks only for the relay's identity; a relay without that small answer sends
  // its whole state. The first poll asks this relay for a manifest, once, and learns it has none,
  // so it syncs the whole workspace, and finds both sides equal.
  expect(await transport.pollRelay()).toEqual([]);
  expect(requests.filter((r) => r.includes('state'))).toEqual([
    'GET v1/state/revision',
    ...(revisionEndpoint ? [] : ['GET v1/state']),
    'GET v1/state/manifest',
    'GET v1/state',
    'save_sync_state',
  ]);
  expect(await transport.pollRelay()).toEqual([]);
  expect(requests.filter((r) => r === 'GET v1/state/manifest')).toHaveLength(1);
  requests.length = 0;
  const polls = async (count: number) => {
    const reads = local.reads;
    requests.length = 0;
    for (let i = 0; i < count; i++) expect(await transport.pollRelay()).not.toBeNull();
    return { state: requests.filter((r) => r.includes('state')), reads: local.reads - reads };
  };
  return { transport, workspace, relay, local, apply, requests, polls, here, there, peer };
}

it('polls after an unchanged sync only ask the relay for its revision', async () => {
  const { transport, apply, requests, polls } = await settledRelay();
  expect(await polls(3)).toEqual({ state: Array(3).fill('GET v1/state/revision'), reads: 0 });
  // Presence and jobs still run every poll.
  expect(requests.filter((r) => r === 'POST v1/heartbeat')).toHaveLength(3);
  expect(requests.filter((r) => r === 'GET v1/jobs')).toHaveLength(3);
  expect(apply).not.toHaveBeenCalled();
  await transport.disconnectRelay();
});

it('a poll whose sync fails still tells the relay this device is here', async () => {
  const { transport, relay, requests } = await settledRelay();
  relay.failing = true;
  requests.length = 0;
  await expect(transport.pollRelay()).rejects.toThrow('Relay storage failed.');
  // The relay counts a device whose heartbeat is 15 seconds old as offline and refuses its work.
  expect(requests).toContain('POST v1/heartbeat');
  expect(requests).toContain('GET v1/jobs');
  await transport.disconnectRelay();
});

it('tells the relay at once which chats its monitors keep at work, and with every heartbeat', async () => {
  const { transport, local, requests } = await settledRelay();
  const said = () =>
    native.invoke.mock.calls.flatMap(([command, args]) =>
      command === 'relay_request' && args.path === 'v1/heartbeat' ? [args.body.monitoring] : [],
    );
  const beats = said().length;
  expect(said().at(-1)).toBeUndefined();
  requests.length = 0;
  // Nothing changed, so nothing is sent for it.
  transport.noteMonitoredChats();
  await Promise.resolve();
  expect(requests).toEqual([]);
  const [ci, logs] = [crypto.randomUUID(), crypto.randomUUID()];
  let release = () => {};
  const answer = native.invoke.getMockImplementation()!;
  native.invoke.mockImplementation(async (command, args) => {
    if (args?.path === 'v1/jobs') await new Promise<void>((resolve) => (release = resolve));
    return answer(command, args);
  });
  local.monitoring = [ci];
  transport.noteMonitoredChats();
  await vi.waitFor(() => expect(said().slice(beats)).toEqual([[ci]]));
  // It changes again while that heartbeat is under way, which read the first list.
  local.monitoring = [ci, logs];
  transport.noteMonitoredChats();
  transport.noteMonitoredChats();
  native.invoke.mockImplementation(answer);
  release();
  await vi.waitFor(() => expect(said().slice(beats)).toEqual([[ci], [ci, logs]]));
  // A heartbeat alone: what it says never waits for a sync, nor makes one.
  expect(requests.filter((r) => r.includes('state'))).toEqual([]);
  await vi.waitFor(() => expect(requests.filter((r) => r === 'GET v1/jobs')).toHaveLength(2));
  await transport.pollRelay();
  expect(said().at(-1)).toEqual([ci, logs]);
  local.monitoring = [];
  transport.noteMonitoredChats();
  await vi.waitFor(() => expect(said().at(-1)).toBeUndefined());
  await transport.disconnectRelay();
  const told = said().length;
  local.monitoring = [ci];
  transport.noteMonitoredChats();
  expect(said()).toHaveLength(told);
});

it('a poll that finds the last one still syncing sends a heartbeat instead', async () => {
  const { transport, relay, requests } = await settledRelay();
  let release = () => {};
  relay.hold = new Promise<void>((resolve) => (release = resolve));
  requests.length = 0;
  const slow = transport.pollRelay();
  await vi.waitFor(() => expect(requests).toContain('GET v1/state/revision'));
  expect(requests).not.toContain('POST v1/heartbeat');
  expect(await transport.pollRelay()).toBeNull();
  await vi.waitFor(() => expect(requests).toContain('POST v1/heartbeat'));
  release();
  expect(await slow).toEqual([]);
  expect(requests.filter((r) => r === 'POST v1/heartbeat')).toHaveLength(2);
  await transport.disconnectRelay();
});

it('syncs a change from either side, then returns to revision checks', async () => {
  const { transport, workspace, relay, local, apply, polls } = await settledRelay();
  workspace.conversations[0].title = 'Renamed here';
  local.changes++;
  later();
  expect((await polls(1)).state).toEqual([
    'GET v1/state/revision',
    'PUT v1/state',
    'save_sync_state',
  ]);
  expect(relay.workspace.conversations[0].title).toBe('Renamed here');
  expect(apply).not.toHaveBeenCalled();
  expect((await polls(1)).state).toEqual(['GET v1/state/revision']);
  // Another device renames the chat.
  relay.workspace = structuredClone(relay.workspace);
  relay.workspace.conversations[0].title = 'Renamed elsewhere';
  relay.revision++;
  later();
  expect((await polls(1)).state).toEqual([
    'GET v1/state/revision',
    'GET v1/state',
    'save_sync_state',
  ]);
  expect(apply).toHaveBeenCalledOnce();
  expect(workspace.conversations[0].title).toBe('Renamed elsewhere');
  // One more sync confirms both sides are equal; the checkpoint is already saved.
  expect((await polls(1)).state).toEqual(['GET v1/state/revision']);
  expect((await polls(2)).state).toEqual(Array(2).fill('GET v1/state/revision'));
  expect(apply).toHaveBeenCalledOnce();
  await transport.disconnectRelay();
});

it('settles after sending a new chat that the relay lists in another order', async () => {
  const { transport, workspace, relay, local, apply, polls } = await settledRelay();
  // This device lists a new chat first; the merge appends it after the relay's chats.
  workspace.conversations.unshift({
    ...workspace.conversations[0],
    id: crypto.randomUUID(),
    title: 'New chat',
  });
  local.changes++;
  later();
  expect((await polls(1)).state).toEqual([
    'GET v1/state/revision',
    'PUT v1/state',
    'save_sync_state',
  ]);
  expect(relay.workspace.conversations.map((c) => c.title)).toEqual(['Settled chat', 'New chat']);
  expect(await polls(2)).toEqual({ state: Array(2).fill('GET v1/state/revision'), reads: 0 });
  expect(apply).not.toHaveBeenCalled();
  expect(workspace.conversations.map((c) => c.title)).toEqual(['New chat', 'Settled chat']);
  await transport.disconnectRelay();
});

const appSession = (hour: number) => ({
  id: crypto.randomUUID(),
  environmentId: crypto.randomUUID(),
  startedAt: new Date(2026, 8, 25, hour).toISOString(),
});

it('keeps app sessions that an older relay drops without sending them after every sync', async () => {
  const { transport, workspace, relay, local, apply, polls } = await settledRelay();
  const keeps = native.invoke.getMockImplementation()!;
  // An older relay's schema drops the list from every save.
  native.invoke.mockImplementation(async (command, args) =>
    keeps(
      command,
      command === 'relay_request' && args.path === 'v1/state' && args.method === 'PUT'
        ? {
            ...args,
            body: { ...args.body, workspace: { ...args.body.workspace, appSessions: undefined } },
          }
        : args,
    ),
  );
  const session = appSession(9);
  workspace.appSessions = [session];
  local.changes++;
  // With only the list changed, there is nothing to send to a relay without one.
  expect((await polls(1)).state).toEqual(['GET v1/state/revision']);
  expect(await polls(2)).toEqual({ state: Array(2).fill('GET v1/state/revision'), reads: 0 });
  // The next change carries it, and the relay drops it again.
  workspace.conversations[0].title = 'Renamed here';
  local.changes++;
  later();
  expect((await polls(1)).state).toEqual([
    'GET v1/state/revision',
    'PUT v1/state',
    'save_sync_state',
  ]);
  expect(relay.workspace.conversations[0].title).toBe('Renamed here');
  expect(relay.workspace.appSessions).toBeUndefined();
  expect((await polls(2)).state).toEqual(Array(2).fill('GET v1/state/revision'));
  // A change from another device leaves the list here.
  relay.workspace = structuredClone(relay.workspace);
  relay.workspace.conversations[0].title = 'Renamed elsewhere';
  relay.revision++;
  later();
  expect((await polls(1)).state).toEqual([
    'GET v1/state/revision',
    'GET v1/state',
    'save_sync_state',
  ]);
  expect(workspace.conversations[0].title).toBe('Renamed elsewhere');
  expect(workspace.appSessions).toEqual([session]);
  expect(apply).toHaveBeenCalledOnce();
  expect((await polls(1)).state).toEqual(['GET v1/state/revision']);
  expect((await polls(2)).state).toEqual(Array(2).fill('GET v1/state/revision'));
  await transport.disconnectRelay();
});

it('sends app sessions to a relay that keeps them', async () => {
  const { transport, workspace, relay, local, apply, polls } = await settledRelay();
  const [first, second] = [appSession(9), appSession(14)];
  workspace.appSessions = [first];
  workspace.conversations[0].title = 'Renamed here';
  local.changes++;
  later();
  expect((await polls(1)).state).toEqual([
    'GET v1/state/revision',
    'PUT v1/state',
    'save_sync_state',
  ]);
  expect(relay.workspace.appSessions).toEqual([first]);
  expect((await polls(1)).state).toEqual(['GET v1/state/revision']);
  // Once the relay holds the list, another start of the app is sent by itself.
  workspace.appSessions = [first, second];
  local.changes++;
  later();
  expect((await polls(1)).state).toEqual([
    'GET v1/state/revision',
    'PUT v1/state',
    'save_sync_state',
  ]);
  expect(relay.workspace.appSessions).toEqual([first, second]);
  expect((await polls(2)).state).toEqual(Array(2).fill('GET v1/state/revision'));
  expect(apply).not.toHaveBeenCalled();
  await transport.disconnectRelay();
});

it('keeps account colors that an older relay drops, and sends them to a relay that keeps them', async () => {
  const { transport, workspace, relay, local, apply, polls } = await settledRelay();
  const keeps = native.invoke.getMockImplementation()!;
  // An older relay's schema drops the list from every save.
  let older = true;
  native.invoke.mockImplementation(async (command, args) =>
    keeps(
      command,
      older && command === 'relay_request' && args.path === 'v1/state' && args.method === 'PUT'
        ? {
            ...args,
            body: { ...args.body, workspace: { ...args.body.workspace, accountColors: undefined } },
          }
        : args,
    ),
  );
  const { assignAccountColors, withAccountColor } = await import('./account-colors');
  // The account takes its color here, as on the first start of a release that has them.
  const taken = assignAccountColors(undefined, workspace.fleet.accounts)!;
  workspace.accountColors = taken;
  local.changes++;
  // With only the list changed, there is nothing to send to a relay without one.
  expect((await polls(1)).state).toEqual(['GET v1/state/revision']);
  expect(await polls(2)).toEqual({ state: Array(2).fill('GET v1/state/revision'), reads: 0 });
  // The next change carries it, and the relay drops it again.
  workspace.conversations[0].title = 'Renamed here';
  local.changes++;
  later();
  expect((await polls(1)).state).toEqual([
    'GET v1/state/revision',
    'PUT v1/state',
    'save_sync_state',
  ]);
  expect(relay.workspace.accountColors).toBeUndefined();
  expect((await polls(2)).state).toEqual(Array(2).fill('GET v1/state/revision'));
  // A change from another device leaves the colors here, a choice made meanwhile included.
  const chosen = withAccountColor(
    taken,
    workspace.fleet.accounts[0].id,
    'teal',
    new Date(2026, 9, 12).toISOString(),
  );
  workspace.accountColors = chosen;
  relay.workspace = structuredClone(relay.workspace);
  relay.workspace.conversations[0].title = 'Renamed elsewhere';
  relay.revision++;
  later();
  await polls(1);
  expect(workspace.conversations[0].title).toBe('Renamed elsewhere');
  expect(workspace.accountColors).toEqual(chosen);
  expect(apply).toHaveBeenCalledOnce();
  expect((await polls(2)).state).toEqual(Array(2).fill('GET v1/state/revision'));
  // Once the relay keeps the list, the next change takes the colors there, and a later choice
  // goes by itself.
  older = false;
  workspace.conversations[0].title = 'Renamed again';
  local.changes++;
  later();
  expect((await polls(1)).state).toEqual([
    'GET v1/state/revision',
    'PUT v1/state',
    'save_sync_state',
  ]);
  expect(relay.workspace.accountColors).toEqual(chosen);
  const again = withAccountColor(
    chosen,
    workspace.fleet.accounts[0].id,
    'pink',
    new Date(2026, 9, 13).toISOString(),
  );
  workspace.accountColors = again;
  local.changes++;
  later();
  expect((await polls(1)).state).toEqual([
    'GET v1/state/revision',
    'PUT v1/state',
    'save_sync_state',
  ]);
  expect(relay.workspace.accountColors).toEqual(again);
  expect((await polls(2)).state).toEqual(Array(2).fill('GET v1/state/revision'));
  await transport.disconnectRelay();
});

/** What a relay is asked as an older one takes it in: without when settings were chosen. */
const withoutChoices = (command: string, args: any) => {
  if (command !== 'relay_request' || args.path !== 'v1/state' || args.method !== 'PUT') return args;
  const bare = ({ chosenAt: _, ...conversation }: Conversation) => conversation;
  const conversations = args.body.workspace.conversations.map(bare);
  return { ...args, body: { ...args.body, workspace: { ...args.body.workspace, conversations } } };
};
const chosenAt = '2026-12-20T14:00:00.000Z';
/** The first conversation gets another model for its next message. */
const choosesNext = ({ conversations }: Workspace) => {
  const [chat] = conversations;
  const settings = { ...chat.settings, model: 'next-model' };
  conversations[0] = { ...chat, settings, chosenAt };
};

it('sends a choice once to an older relay that drops when it was made', async () => {
  const { transport, workspace, relay, local, apply, polls } = await settledRelay();
  const keeps = native.invoke.getMockImplementation()!;
  native.invoke.mockImplementation(async (command, args) =>
    keeps(command, withoutChoices(command, args)),
  );
  choosesNext(workspace);
  local.changes++;
  later();
  const once = ['GET v1/state/revision', 'PUT v1/state', 'save_sync_state'];
  expect((await polls(1)).state).toEqual(once);
  expect(relay.workspace.conversations[0].settings.model).toBe('next-model');
  // Then both are equal: nothing is read or applied here either.
  const rests = { state: Array(2).fill('GET v1/state/revision'), reads: 0 };
  expect(await polls(2)).toEqual(rests);
  expect(apply).not.toHaveBeenCalled();
  expect(workspace.conversations[0].chosenAt).toBe(chosenAt);
  // Nor is it sent again as another device writes there.
  relay.workspace = structuredClone(relay.workspace);
  relay.workspace.conversations[0].title = 'Goes on there';
  relay.revision++;
  later();
  expect((await polls(1)).state).not.toContain('PUT v1/state');
  const [now] = workspace.conversations;
  expect([now.title, now.chosenAt]).toEqual(['Goes on there', chosenAt]);
  later();
  await polls(1);
  expect(await polls(2)).toEqual(rests);
  expect(apply).toHaveBeenCalledOnce();
  await transport.disconnectRelay();
});

it('sends it once also where the window was paired with a relay that keeps it before', async () => {
  const { transport, workspace, local, apply, polls } = await settledRelay();
  const keeps = native.invoke.getMockImplementation()!;
  let older = false;
  native.invoke.mockImplementation(async (command, args) => {
    const probes = command === 'relay_request' && args.path === 'v1/state/revision';
    if (probes && older) return { status: 404, body: { error: 'Unknown relay operation.' } };
    const answer = await keeps(command, older ? withoutChoices(command, args) : args);
    return probes ? { ...answer, body: { ...answer.body, choices: 1 } } : answer;
  });
  await polls(1);
  await transport.disconnectRelay();
  // The next one has no route for its revision either.
  older = true;
  expect(await transport.resumeRelay()).toBe(true);
  await polls(1);
  apply.mockClear();
  choosesNext(workspace);
  local.changes++;
  later();
  expect((await polls(1)).state).toContain('PUT v1/state');
  expect(await polls(3)).toEqual({ state: Array(3).fill('GET v1/state'), reads: 0 });
  expect(apply).not.toHaveBeenCalled();
  await transport.disconnectRelay();
});

it('keeps snoozes that an older relay drops, and sends them to a relay that keeps them', async () => {
  const { transport, workspace, relay, local, apply, polls } = await settledRelay();
  const keeps = native.invoke.getMockImplementation()!;
  // An older relay's schema drops the list from every save.
  let older = true;
  native.invoke.mockImplementation(async (command, args) =>
    keeps(
      command,
      older && command === 'relay_request' && args.path === 'v1/state' && args.method === 'PUT'
        ? {
            ...args,
            body: { ...args.body, workspace: { ...args.body.workspace, snoozes: undefined } },
          }
        : args,
    ),
  );
  const { withSnooze, withoutSnooze } = await import('./snoozes');
  const held = (id: string) => workspace.conversations.find((c) => c.id === id);
  const snoozed = withSnooze(undefined, workspace.conversations[0], held, new Date(2026, 9, 14));
  workspace.snoozes = snoozed;
  local.changes++;
  // With only the list changed, there is nothing to send to a relay without one.
  expect((await polls(1)).state).toEqual(['GET v1/state/revision']);
  // The next change carries it, and the relay drops it again.
  workspace.conversations[0].title = 'Renamed here';
  local.changes++;
  later();
  expect((await polls(1)).state).toEqual([
    'GET v1/state/revision',
    'PUT v1/state',
    'save_sync_state',
  ]);
  expect(relay.workspace.snoozes).toBeUndefined();
  expect((await polls(2)).state).toEqual(Array(2).fill('GET v1/state/revision'));
  // A change from another device leaves the snoozes here.
  relay.workspace = structuredClone(relay.workspace);
  relay.workspace.conversations[0].title = 'Renamed elsewhere';
  relay.revision++;
  later();
  await polls(1);
  expect(workspace.conversations[0].title).toBe('Renamed elsewhere');
  expect(workspace.snoozes).toEqual(snoozed);
  expect(apply).toHaveBeenCalledOnce();
  expect((await polls(2)).state).toEqual(Array(2).fill('GET v1/state/revision'));
  // Once the relay keeps the list, the next change takes the snoozes there, and ending one goes
  // by itself.
  older = false;
  workspace.conversations[0].title = 'Renamed again';
  local.changes++;
  later();
  expect((await polls(1)).state).toEqual([
    'GET v1/state/revision',
    'PUT v1/state',
    'save_sync_state',
  ]);
  expect(relay.workspace.snoozes).toEqual(snoozed);
  workspace.snoozes = withoutSnooze(snoozed, workspace.conversations[0].id, held);
  local.changes++;
  later();
  expect((await polls(1)).state).toEqual([
    'GET v1/state/revision',
    'PUT v1/state',
    'save_sync_state',
  ]);
  expect(relay.workspace.snoozes).toEqual([]);
  expect((await polls(2)).state).toEqual(Array(2).fill('GET v1/state/revision'));
  await transport.disconnectRelay();
});

it('keeps pins that an older relay drops, and sends them to a relay that keeps them', async () => {
  const { transport, workspace, relay, local, apply, polls } = await settledRelay();
  const keeps = native.invoke.getMockImplementation()!;
  // An older relay's schema drops the list from every save.
  let older = true;
  native.invoke.mockImplementation(async (command, args) =>
    keeps(
      command,
      older && command === 'relay_request' && args.path === 'v1/state' && args.method === 'PUT'
        ? {
            ...args,
            body: { ...args.body, workspace: { ...args.body.workspace, pins: undefined } },
          }
        : args,
    ),
  );
  const { withPin, withoutPin } = await import('./pins');
  const pinned = withPin(undefined, workspace.conversations[0].id, new Date(2026, 10, 1));
  workspace.pins = pinned;
  local.changes++;
  // With only the list changed, there is nothing to send to a relay without one.
  expect((await polls(1)).state).toEqual(['GET v1/state/revision']);
  // The next change carries it, and the relay drops it again.
  workspace.conversations[0].title = 'Renamed here';
  local.changes++;
  later();
  expect((await polls(1)).state).toEqual([
    'GET v1/state/revision',
    'PUT v1/state',
    'save_sync_state',
  ]);
  expect(relay.workspace.pins).toBeUndefined();
  expect((await polls(2)).state).toEqual(Array(2).fill('GET v1/state/revision'));
  // A change from another device leaves the pins here.
  relay.workspace = structuredClone(relay.workspace);
  relay.workspace.conversations[0].title = 'Renamed elsewhere';
  relay.revision++;
  later();
  await polls(1);
  expect(workspace.conversations[0].title).toBe('Renamed elsewhere');
  expect(workspace.pins).toEqual(pinned);
  expect(apply).toHaveBeenCalledOnce();
  expect((await polls(2)).state).toEqual(Array(2).fill('GET v1/state/revision'));
  // Once the relay keeps the list, the next change takes the pins there, and an unpin goes by
  // itself.
  older = false;
  workspace.conversations[0].title = 'Renamed again';
  local.changes++;
  later();
  expect((await polls(1)).state).toEqual([
    'GET v1/state/revision',
    'PUT v1/state',
    'save_sync_state',
  ]);
  expect(relay.workspace.pins).toEqual(pinned);
  workspace.pins = withoutPin(pinned, workspace.conversations[0].id);
  local.changes++;
  later();
  expect((await polls(1)).state).toEqual([
    'GET v1/state/revision',
    'PUT v1/state',
    'save_sync_state',
  ]);
  expect(relay.workspace.pins).toEqual([]);
  expect((await polls(2)).state).toEqual(Array(2).fill('GET v1/state/revision'));
  await transport.disconnectRelay();
});

it('keeps queued messages that an older relay drops, and sends them to a relay that keeps them', async () => {
  const { transport, workspace, relay, local, apply, polls } = await settledRelay();
  const keeps = native.invoke.getMockImplementation()!;
  // An older relay's schema drops the list from every save.
  let older = true;
  native.invoke.mockImplementation(async (command, args) =>
    keeps(
      command,
      older && command === 'relay_request' && args.path === 'v1/state' && args.method === 'PUT'
        ? {
            ...args,
            body: {
              ...args.body,
              workspace: { ...args.body.workspace, queuedMessages: undefined },
            },
          }
        : args,
    ),
  );
  const { enqueueMessage, withoutQueued } = await import('./queue');
  const { queue } = enqueueMessage(
    undefined,
    {
      conversationId: workspace.conversations[0].id,
      text: 'Then add tests',
      images: [],
      from: '99999999-9999-4999-8999-999999999999',
    },
    new Date(2026, 11, 6),
  );
  workspace.queuedMessages = queue;
  local.changes++;
  // With only the list changed, there is nothing to send to a relay without one.
  expect((await polls(1)).state).toEqual(['GET v1/state/revision']);
  // The next change carries it, and the relay drops it again.
  workspace.conversations[0].title = 'Renamed here';
  local.changes++;
  later();
  expect((await polls(1)).state).toEqual([
    'GET v1/state/revision',
    'PUT v1/state',
    'save_sync_state',
  ]);
  expect(relay.workspace.queuedMessages).toBeUndefined();
  expect((await polls(2)).state).toEqual(Array(2).fill('GET v1/state/revision'));
  // A change from another device leaves the queue here.
  relay.workspace = structuredClone(relay.workspace);
  relay.workspace.conversations[0].title = 'Renamed elsewhere';
  relay.revision++;
  later();
  await polls(1);
  expect(workspace.conversations[0].title).toBe('Renamed elsewhere');
  expect(workspace.queuedMessages).toEqual(queue);
  expect(apply).toHaveBeenCalledOnce();
  expect((await polls(2)).state).toEqual(Array(2).fill('GET v1/state/revision'));
  // Once the relay keeps the list, the next change takes the queue there, and sending the
  // message goes by itself.
  older = false;
  workspace.conversations[0].title = 'Renamed again';
  local.changes++;
  later();
  expect((await polls(1)).state).toEqual([
    'GET v1/state/revision',
    'PUT v1/state',
    'save_sync_state',
  ]);
  expect(relay.workspace.queuedMessages).toEqual(queue);
  workspace.queuedMessages = withoutQueued(queue, [queue[0].id]);
  local.changes++;
  later();
  expect((await polls(1)).state).toEqual([
    'GET v1/state/revision',
    'PUT v1/state',
    'save_sync_state',
  ]);
  expect(relay.workspace.queuedMessages).toEqual([]);
  expect((await polls(2)).state).toEqual(Array(2).fill('GET v1/state/revision'));
  await transport.disconnectRelay();
});

it("keeps the sidebar's order when an older relay drops it, and sends it to one that keeps it", async () => {
  const { transport, workspace, relay, local, apply, polls } = await settledRelay();
  const keeps = native.invoke.getMockImplementation()!;
  // An older relay's schema drops the list from every save.
  let older = true;
  native.invoke.mockImplementation(async (command, args) =>
    keeps(
      command,
      older && command === 'relay_request' && args.path === 'v1/state' && args.method === 'PUT'
        ? {
            ...args,
            body: {
              ...args.body,
              workspace: { ...args.body.workspace, sidebarOrder: undefined },
            },
          }
        : args,
    ),
  );
  const { withMove, withoutRanks } = await import('./sidebar-order');
  const placed = withMove(undefined, 'folders', ['one', 'two'], 'two', 0, new Date(2026, 10, 9));
  workspace.sidebarOrder = placed;
  local.changes++;
  // With only the list changed, there is nothing to send to a relay without one.
  expect((await polls(1)).state).toEqual(['GET v1/state/revision']);
  // The next change carries it, and the relay drops it again.
  workspace.conversations[0].title = 'Renamed here';
  local.changes++;
  later();
  expect((await polls(1)).state).toEqual([
    'GET v1/state/revision',
    'PUT v1/state',
    'save_sync_state',
  ]);
  expect(relay.workspace.sidebarOrder).toBeUndefined();
  expect((await polls(2)).state).toEqual(Array(2).fill('GET v1/state/revision'));
  // A change from another device leaves the order here.
  relay.workspace = structuredClone(relay.workspace);
  relay.workspace.conversations[0].title = 'Renamed elsewhere';
  relay.revision++;
  later();
  await polls(1);
  expect(workspace.conversations[0].title).toBe('Renamed elsewhere');
  expect(workspace.sidebarOrder).toEqual(placed);
  expect(apply).toHaveBeenCalledOnce();
  expect((await polls(2)).state).toEqual(Array(2).fill('GET v1/state/revision'));
  // Once the relay keeps the order, the next change takes it there, and a forgotten place goes
  // by itself.
  older = false;
  workspace.conversations[0].title = 'Renamed again';
  local.changes++;
  later();
  expect((await polls(1)).state).toEqual([
    'GET v1/state/revision',
    'PUT v1/state',
    'save_sync_state',
  ]);
  expect(relay.workspace.sidebarOrder).toEqual(placed);
  workspace.sidebarOrder = withoutRanks(placed, 'folders', ['two']);
  local.changes++;
  later();
  expect((await polls(1)).state).toEqual([
    'GET v1/state/revision',
    'PUT v1/state',
    'save_sync_state',
  ]);
  expect(relay.workspace.sidebarOrder).toEqual({
    folders: [placed!.folders![0]],
  });
  expect((await polls(2)).state).toEqual(Array(2).fill('GET v1/state/revision'));
  await transport.disconnectRelay();
});

it('routes requests and account updates with the fleet alone, never a workspace copy', async () => {
  const { transport, relay, local, polls, here, there, peer } = await settledRelay();
  const reads = local.reads;
  await transport.readUsage('codex', '', false, here);
  expect(local.reads).toBe(reads);
  // Every heartbeat can carry other computers' live account usage.
  relay.presence = [
    {
      environmentId: peer,
      online: true,
      seenAt: Date.now(),
      connections: [],
      accountUpdates: [
        {
          connectionId: there,
          epoch: crypto.randomUUID(),
          revision: 1,
          accountChanged: 0,
          authMode: null,
          planType: null,
          creditsCheckedAt: null,
          limitStatus: null,
          snapshot: {
            provider: 'codex',
            checkedAt: Math.floor(Date.now() / 1000),
            windows: [],
            credits: null,
            context: null,
            detail: '',
          },
        },
      ],
    },
  ];
  expect((await polls(2)).reads).toBe(0);
  await transport.disconnectRelay();
});

it('gets the state from relays without the revision endpoint without syncing it again', async () => {
  // The manifest and revision probes were both answered 404 by the fixture's warm-up poll.
  const { transport, apply, polls } = await settledRelay(false);
  expect(await polls(3)).toEqual({ state: Array(3).fill('GET v1/state'), reads: 0 });
  expect(apply).not.toHaveBeenCalled();
  await transport.disconnectRelay();
});

it('publishes a running reply every poll without downloading the relay copy', async () => {
  const { transport, workspace, relay, local, polls } = await settledRelay();
  local.runs.push(crypto.randomUUID());
  // A reply changes this device between polls, and every poll sends its progress on.
  for (const title of ['Progress 1', 'Progress 2']) {
    workspace.conversations[0].title = title;
    local.changes++;
    // The relay still holds the baseline, so its revision answers instead of the whole state,
    // and rewriting the whole checkpoint waits until the reply has run for a while.
    expect((await polls(1)).state).toEqual(['GET v1/state/revision', 'PUT v1/state']);
    expect(relay.workspace.conversations[0].title).toBe(title);
  }
  // A reply waiting on a long tool call changes nothing, so its polls read nothing either.
  expect(await polls(2)).toEqual({ state: Array(2).fill('GET v1/state/revision'), reads: 0 });
  // Once the interval passes, the next poll of the reply saves the checkpoint again.
  later();
  workspace.conversations[0].title = 'Progress 3';
  local.changes++;
  expect((await polls(1)).state).toEqual([
    'GET v1/state/revision',
    'PUT v1/state',
    'save_sync_state',
  ]);
  vi.useRealTimers();
  local.runs.length = 0;
  await transport.disconnectRelay();
});

it('syncs and saves a workspace past the former 20 MB limit', async () => {
  const { transport, workspace, relay, local, polls } = await settledRelay();
  // Comfortably past the limit this app and its relay used to reject.
  workspace.conversations[0].messages.push({
    id: crypto.randomUUID(),
    role: 'user',
    createdAt: '2026-09-26',
    status: 'complete',
    blocks: [{ type: 'markdown', text: 'x'.repeat(25_000_000) }],
  });
  local.changes++;
  later();
  expect((await polls(1)).state).toEqual([
    'GET v1/state/revision',
    'PUT v1/state',
    'save_sync_state',
  ]);
  expect(relay.workspace.conversations[0].messages).toHaveLength(1);
  expect(JSON.stringify(relay.workspace).length).toBeGreaterThan(20_000_000);
  expect((await polls(1)).state).toEqual(['GET v1/state/revision']);
  await transport.disconnectRelay();
});

// A relay with per-conversation revisions, so a poll publishes and takes in only what moved.
// `saved` replaces the checkpoint a restart reads, `onCheckpoint` runs as one is written, and
// `flush` stands in for the page writing its unsaved changes. `there` replaces what the relay
// holds, `answers` is how many conversations it answers with at once, and `polled: false` leaves
// the first poll to the test.
async function incrementalRelay(
  options: {
    there?: SharedWorkspace;
    answers?: number;
    polled?: boolean;
    saved?: (base: SharedWorkspace) => unknown;
    onCheckpoint?: (live: { workspace: Workspace; mark: (chatId?: string) => void }) => void;
    flush?: () => Promise<void>;
    started?: boolean;
    // Whether the relay keeps an image store, and which of the hashes this computer is asked
    // to upload the relay still lacks afterwards.
    images?: boolean;
    upload?: (hashes: string[]) => string[];
    // An older relay, which drops when a conversation's settings were chosen.
    dropsChoices?: boolean;
    // An older relay, which does not say which uploads it took.
    forgetsUploads?: boolean;
    // Changes this device makes before its first sync, which the relay does not have.
    prepare?: (workspace: Workspace) => void;
    // The page on a phone, which takes what the relay holds, with what was prepared.
    phone?: boolean;
  } = {},
) {
  native.phone = !!options.phone;
  const transport = await import('./transport');
  const workspace = initialWorkspace();
  const chat = (title: string) => ({
    id: crypto.randomUUID(),
    title,
    createdAt: '2026-09-26',
    updatedAt: '2026-09-26',
    settings: { provider: 'codex' as const, model: '', reasoning: '' as const, instructions: '' },
    messages: [],
  });
  workspace.conversations.push(chat('First'), chat('Second'));
  const installation = {
    id: crypto.randomUUID(),
    computerId: crypto.randomUUID(),
    name: 'QA',
    platform: 'windows' as const,
  };
  workspace.fleet.computers.push({ id: installation.computerId, name: 'QA' });
  workspace.fleet.environments.push({
    id: installation.id,
    computerId: installation.computerId,
    name: 'QA',
    platform: 'windows',
  });
  const local = { changes: 0, reads: 0, runs: [] as string[] };
  const marks = chatMarks(options.started);
  if (options.phone) options.prepare?.(workspace);
  // The page of a phone saves, and may be closed and opened again from what it saved.
  let page = transport;
  const saves = async () => void (await page.saveWorkspace(workspace));
  const opens = async () => {
    vi.resetModules();
    page = await import('./transport');
    page.configureRuntime(runtime);
    expect(await page.resumeBrowserRelay()).toBe(true);
    return page;
  };
  const runtime: Parameters<typeof transport.configureRuntime>[0] = {
    installation,
    workspace: () => {
      local.reads++;
      return workspace;
    },
    shared: () => {
      local.reads++;
      return sharedWorkspace(workspace);
    },
    ...chatRuntime(() => workspace, marks),
    fleet: () => workspace.fleet,
    revision: () => local.changes,
    statuses: () => ({}),
    localRuns: () => local.runs,
    apply: async (value) => {
      local.reads++;
      Object.assign(workspace, value);
    },
    checkpointRun: async () => {},
    ...(options.flush ? { flush: options.flush } : {}),
    ...(options.phone
      ? {
          flush: saves,
          pendingChanges: () => marks.changes.pending(),
          settleUnsynced: () => void marks.changes.settleUnsynced(),
          replaceBrowserWorkspace: async (value, _reason, _keeps, unpublished) => {
            for (const key of Object.keys(workspace)) delete (workspace as any)[key];
            Object.assign(workspace, value);
            if (unpublished) marks.changes.resume(unpublished);
            else marks.changes.chat();
          },
        }
      : {}),
  };
  transport.configureRuntime(runtime);
  // The relay's own copy, with the revision that last changed each part of it.
  const there = options.there ?? sharedWorkspace(workspace);
  const relay = {
    revision: 5,
    metaRevision: 5,
    workspace: there,
    chats: Object.fromEntries(there.conversations.map((c) => [c.id, 5])),
    took: [] as string[],
  };
  const requests: string[] = [];
  // The conversations each request for some named.
  const asked: string[][] = [];
  // What each checkpoint write sent, as the host received it.
  const checkpointWrites: { value: any; order?: string[]; upsert?: Conversation[] }[] = [];
  // What the host has on disk, which a restart reads back.
  let saved: unknown = options.saved
    ? options.saved(relay.workspace)
    : { url: 'https://relay.example.com', instanceId: 'same-relay', base: relay.workspace };
  const manifest = () => ({
    instanceId: 'same-relay',
    revision: relay.revision,
    metaRevision: relay.metaRevision,
    chats: relay.chats,
    took: relay.took,
  });
  native.invoke.mockImplementation(async (command, args) => {
    if (command === 'relay_resume') return 'https://relay.example.com/';
    if (command === 'open_sync_state') return { whole: saved };
    if (command === 'save_sync_state') {
      checkpointWrites.push(args);
      saved = writtenCheckpoint(saved, args);
      requests.push('save_sync_state');
      options.onCheckpoint?.({
        workspace,
        mark: (chatId) => {
          local.changes++;
          marks.mark(chatId);
        },
      });
    }
    if (command === 'upload_chat_images') {
      requests.push('upload_chat_images');
      return options.upload?.(args.hashes) ?? [];
    }
    if (command !== 'relay_request') return null;
    requests.push(`${args.method} ${args.path}`);
    if (args.path === 'v1/state/manifest') return { status: 200, body: manifest() };
    if (args.path === 'v1/state/meta') {
      const { conversations, ...meta } = relay.workspace;
      return { status: 200, body: { ...manifest(), meta } };
    }
    if (args.path === 'v1/state/chats') {
      asked.push(args.body.ids);
      const held = new Map(relay.workspace.conversations.map((c) => [c.id, c]));
      const ids = (args.body.ids as string[]).filter((id) => held.has(id));
      const some = ids.slice(0, options.answers);
      return {
        status: 200,
        body: {
          ...manifest(),
          chats: some.map((id) => held.get(id)),
          rest: ids.slice(some.length),
          chatRevisions: relay.chats,
        },
      };
    }
    if (args.path === 'v1/state/patch') {
      if (args.body.revision !== relay.revision) return { status: 409, body: manifest() };
      relay.revision++;
      const conversations = relay.workspace.conversations.filter(
        (c) => !(args.body.remove ?? []).includes(c.id),
      );
      for (const id of args.body.remove ?? []) delete relay.chats[id];
      for (const sent of args.body.upsert ?? []) {
        const { chosenAt, ...rest } = sent;
        const incoming = options.dropsChoices || !chosenAt ? rest : sent;
        const at = conversations.findIndex((c) => c.id === incoming.id);
        if (at >= 0) conversations[at] = incoming;
        else conversations.push(incoming);
        relay.chats[incoming.id] = relay.revision;
      }
      if (args.body.meta) {
        relay.workspace = { ...args.body.meta, conversations };
        relay.metaRevision = relay.revision;
      } else relay.workspace = { ...relay.workspace, conversations };
      const { upload } = args.body;
      if (upload && !options.forgetsUploads) relay.took = [...relay.took, upload];
      return { status: 200, body: manifest() };
    }
    if (args.path === 'v1/state/revision')
      return {
        status: 200,
        body: {
          instanceId: 'same-relay',
          revision: relay.revision,
          ...(options.images ? { images: 1 } : {}),
          ...(options.dropsChoices ? {} : { choices: 1 }),
        },
      };
    if (args.path === 'v1/state')
      return {
        status: 200,
        body: {
          instanceId: 'same-relay',
          workspaceId: 'owner',
          revision: relay.revision,
          workspace: relay.workspace,
          chatRevisions: relay.chats,
          metaRevision: relay.metaRevision,
        },
      };
    if (args.path === 'v1/browser-session')
      return { status: 200, body: { workspaceId: 'owner', environmentId: installation.id } };
    return { status: 200, body: args.path === 'v1/heartbeat' ? [] : [] };
  });
  if (options.phone) {
    phone.data.clear();
    phone.writes = async (write) => write();
    vi.stubGlobal('localStorage', memoryStorage());
    vi.stubGlobal('navigator', {});
    const location = { origin: 'https://relay.example.com' };
    vi.stubGlobal('window', Object.assign(new EventTarget(), { location }));
    vi.stubGlobal('fetch', async (path: string, { method, body: text }: RequestInit) => {
      const body = text === undefined ? null : JSON.parse(String(text));
      const answer = await native.invoke('relay_request', { method, path: path.slice(1), body });
      const headers = { 'Content-Type': 'application/json' };
      return new Response(JSON.stringify(answer.body), { status: answer.status, headers });
    });
    await transport.connectRelay(location.origin, 'synthetic');
  } else {
    options.prepare?.(workspace);
    expect(await transport.resumeRelay()).toBe(true);
  }
  // The first poll reads every conversation and learns the relay's revision of each.
  if (options.polled !== false) expect(await transport.pollRelay()).toEqual([]);
  const polls = async (count: number) => {
    const reads = local.reads;
    requests.length = 0;
    for (let i = 0; i < count; i++) expect(await transport.pollRelay()).not.toBeNull();
    return { state: requests.filter((r) => r.includes('state')), reads: local.reads - reads };
  };
  return {
    transport,
    runtime,
    saves,
    opens,
    workspace,
    relay,
    local,
    requests,
    asked,
    polls,
    marks,
    checkpoint: () => saved,
    checkpointWrites,
  };
}

it('sends an image of a draft from this computer’s image store, once it is kept there', async () => {
  const transport = await import('./transport');
  const { RefusedImage } = await import('./draft-exchange');
  const bytes = new TextEncoder().encode('photo');
  const hash = createHash('sha256').update(bytes).digest('hex');
  const calls: string[] = [];
  const lacking: string[] = [];
  native.invoke.mockImplementation(async (command: string, args: any) => {
    if (!command.includes('image')) return null;
    calls.push(command === 'upload_chat_images' ? `${command} ${args.hashes}` : command);
    if (command === 'store_chat_image')
      return { hash: createHash('sha256').update(args).digest('hex') };
    return command === 'upload_chat_images' ? [...lacking] : null;
  });
  const attached = {
    id: crypto.randomUUID(),
    name: 'photo.png',
    mediaType: 'image/png' as const,
    hash,
    bytes: bytes.length,
    blob: new Blob([bytes]),
  };
  await transport.shareDraftImage(attached);
  expect(calls).toEqual(['store_chat_image', `upload_chat_images ${hash}`]);
  // Kept already, or brought back by a restart, it goes from there.
  calls.length = 0;
  await transport.shareDraftImage(attached);
  const { blob: _blob, ...restored } = attached;
  await transport.shareDraftImage(restored);
  expect(calls).toEqual([`upload_chat_images ${hash}`, `upload_chat_images ${hash}`]);
  // One this computer does not hold either is not asked for again and again.
  lacking.push(hash);
  await expect(transport.shareDraftImage(restored)).rejects.toThrow(RefusedImage);
});

/** A message naming one image in the image store. */
const imageMessage = (hash: string) => ({
  id: crypto.randomUUID(),
  role: 'user' as const,
  blocks: [],
  images: [
    { id: crypto.randomUUID(), name: 'shot.png', mediaType: 'image/png' as const, hash, bytes: 68 },
  ],
  status: 'complete' as const,
  createdAt: '2026-09-27',
});

it('publishes a conversation with images once the relay holds them, asking about each once', async () => {
  const lacking = new Set<string>();
  const { transport, workspace, relay, local, requests, polls, marks } = await incrementalRelay({
    images: true,
    upload: (hashes) => hashes.filter((hash) => lacking.has(hash)),
  });
  const [first, second] = workspace.conversations;
  const hash = 'c'.repeat(64);
  first.messages.push(imageMessage(hash));
  second.title = 'Renamed with it';
  lacking.add(hash);
  local.changes++;
  marks.mark(first.id);
  marks.mark(second.id);
  later();
  await polls(1);
  // This computer cannot give the relay the image, so its conversation waits here while the
  // other one goes out.
  const published = (id: string) => relay.workspace.conversations.find((c) => c.id === id);
  expect(published(first.id)?.messages).toEqual([]);
  expect(published(second.id)?.title).toBe('Renamed with it');
  expect(transport.relaySyncNotice()).toContain('names images the relay does not have yet');
  // Once the image is there, the next poll publishes the conversation.
  lacking.delete(hash);
  await polls(1);
  expect(published(first.id)?.messages).toHaveLength(1);
  expect(transport.relaySyncNotice()).toBe('');
  // The relay holds the image now, so later changes do not ask about it again.
  requests.length = 0;
  first.title = 'Renamed';
  local.changes++;
  marks.mark(first.id);
  await polls(1);
  expect(published(first.id)?.title).toBe('Renamed');
  expect(requests).not.toContain('upload_chat_images');
});

it('hands a conversation the first sync held to the polls after it', async () => {
  const lacking = new Set(['c'.repeat(64)]);
  const { transport, workspace, relay, polls } = await incrementalRelay({
    images: true,
    upload: (hashes) => hashes.filter((hash) => lacking.has(hash)),
    prepare: (workspace) => workspace.conversations[0].messages.push(imageMessage('c'.repeat(64))),
  });
  const [first] = workspace.conversations;
  const published = () => relay.workspace.conversations.find((c) => c.id === first.id)!;
  expect(published().messages).toEqual([]);
  expect(transport.relaySyncNotice()).toContain('names images the relay does not have yet');
  // Nothing changes here again, but the next poll sends it once the relay has the image.
  lacking.clear();
  await polls(1);
  expect(published().messages).toHaveLength(1);
  expect(transport.relaySyncNotice()).toBe('');
});

it('keeps conversations with images here while the relay predates the image store', async () => {
  const { transport, workspace, relay, local, polls, marks } = await incrementalRelay();
  const [first] = workspace.conversations;
  first.messages.push(imageMessage('d'.repeat(64)));
  local.changes++;
  marks.mark(first.id);
  later();
  await polls(1);
  expect(relay.workspace.conversations.find((c) => c.id === first.id)?.messages).toEqual([]);
  expect(transport.relaySyncNotice()).toContain(
    'Update the relay to sync conversations with images.',
  );
});

it('syncs the whole workspace but a conversation whose images the relay lacks, which waits here', async () => {
  const lacking = new Set<string>();
  const { transport, workspace, relay, local, requests } = await settledRelay(true, lacking);
  const hash = 'e'.repeat(64);
  // One conversation the relay has gains an image, a new one names another, and a third
  // changes without images.
  const [settled] = workspace.conversations;
  settled.messages.push(imageMessage(hash));
  const added = { ...structuredClone(settled), id: crypto.randomUUID(), title: 'New with image' };
  added.messages = [imageMessage('b'.repeat(64))];
  const plain = { ...structuredClone(settled), id: crypto.randomUUID(), title: 'Plain' };
  plain.messages = [];
  workspace.conversations.push(added, plain);
  lacking.add(hash).add('b'.repeat(64));
  local.changes++;
  requests.length = 0;
  expect(await transport.pollRelay()).not.toBeNull();
  expect(requests).toContain('upload_chat_images');
  // Everything else went out; the relay keeps its copy of the first and has no second.
  const published = () => relay.workspace.conversations.map((c) => c.title);
  expect(published()).toEqual(['Settled chat', 'Plain']);
  expect(relay.workspace.conversations[0].messages).toEqual([]);
  expect(transport.relaySyncNotice()).toBe(
    '“Settled chat”, “New with image” name images the relay does not have yet. They sync once the computer that attached them is connected.',
  );
  // Neither was changed here by the relay's copy, or by its absence.
  expect(workspace.conversations.map((c) => c.title)).toEqual([
    'Settled chat',
    'New with image',
    'Plain',
  ]);
  expect(workspace.conversations[0].messages).toHaveLength(1);
  // Once the relay has the images, the next poll sends both.
  lacking.clear();
  requests.length = 0;
  expect(await transport.pollRelay()).not.toBeNull();
  expect(requests).toContain('PUT v1/state');
  // The relay lists the conversation it did not have after the others.
  expect(published()).toEqual(['Settled chat', 'Plain', 'New with image']);
  expect(relay.workspace.conversations[0].messages[0].images).toEqual(
    workspace.conversations[0].messages[0].images,
  );
  expect(transport.relaySyncNotice()).toBe('');
  await transport.disconnectRelay();
});

it('syncs the whole workspace with a relay from before the image store, keeping image chats here', async () => {
  const { transport, workspace, relay, local } = await settledRelay();
  workspace.conversations[0].messages.push(imageMessage('e'.repeat(64)));
  const plain = {
    ...structuredClone(workspace.conversations[0]),
    id: crypto.randomUUID(),
    title: 'Plain',
  };
  plain.messages = [];
  workspace.conversations.push(plain);
  local.changes++;
  expect(await transport.pollRelay()).not.toBeNull();
  expect(relay.workspace.conversations.map((c) => c.title)).toEqual(['Settled chat', 'Plain']);
  expect(relay.workspace.conversations[0].messages).toEqual([]);
  expect(workspace.conversations[0].messages).toHaveLength(1);
  expect(transport.relaySyncNotice()).toBe(
    '“Settled chat” stays on this device. Update the relay to sync conversations with images.',
  );
  await transport.disconnectRelay();
});

/** A reply to run on the other computer, naming one image by hash. */
const imageRun = (workspace: Workspace, connectionId: string, hash: string) => ({
  runId: crypto.randomUUID(),
  agent: { ...settingsFor(workspace.preferences, 'codex'), connectionId },
  messages: [
    { role: 'user' as const, text: 'What does this show?', images: imageMessage(hash).images },
  ],
});

it('sends a reply naming images to another computer only once the relay holds them', async () => {
  const lacking = new Set<string>();
  const { transport, workspace, requests, there } = await settledRelay(true, lacking);
  const hash = 'f'.repeat(64);
  // The computer that runs the reply reads its images from the relay, so none may be missing.
  lacking.add(hash);
  requests.length = 0;
  await expect(transport.runAgent(imageRun(workspace, there, hash), () => {})).rejects.toThrow(
    'An image in this chat is not on the relay yet.',
  );
  expect(requests).toEqual(['upload_chat_images']);
  // Once it is there, the reply goes out naming the image by reference.
  lacking.delete(hash);
  const original = native.invoke.getMockImplementation()!;
  native.invoke.mockImplementation(async (command, args) => {
    if (command === 'relay_request' && args.path.startsWith('v1/jobs/'))
      return { status: 200, body: { status: 'complete', events: [], result: 'complete' } };
    return original(command, args);
  });
  expect(await transport.runAgent(imageRun(workspace, there, hash), () => {})).toBe('complete');
  const job = native.invoke.mock.calls.find(
    ([, args]) => args?.method === 'POST' && args?.path === 'v1/jobs',
  );
  expect(job?.[1].body.args.request.messages[0].images).toEqual([
    { id: expect.any(String), name: 'shot.png', mediaType: 'image/png', hash, bytes: 68 },
  ]);
  await transport.disconnectRelay();
});

it('keeps a reply naming images here while the relay predates the image store', async () => {
  const { transport, workspace, requests, there } = await settledRelay();
  requests.length = 0;
  await expect(
    transport.runAgent(imageRun(workspace, there, 'a'.repeat(64)), () => {}),
  ).rejects.toThrow('Update the relay to sync conversations with images.');
  expect(requests).toEqual([]);
  await transport.disconnectRelay();
});

it('publishes only the conversation that changed, and takes in only what moved', async () => {
  const { transport, workspace, relay, local, polls, marks } = await incrementalRelay();
  // Settled: the relay's small revision answers, as nothing moved there, and nothing here is
  // copied or validated whole.
  expect(await polls(2)).toEqual({ state: Array(2).fill('GET v1/state/revision'), reads: 0 });

  // One conversation changes here. Only it is sent, and the other is never downloaded.
  const [first, second] = workspace.conversations;
  first.title = 'Renamed here';
  local.changes++;
  marks.mark(first.id);
  later();
  expect((await polls(1)).state).toEqual([
    'GET v1/state/revision',
    'POST v1/state/patch',
    'save_sync_state',
  ]);
  const sent = relay.workspace.conversations.find((c) => c.id === first.id);
  expect(sent?.title).toBe('Renamed here');
  expect(relay.chats[first.id]).toBeGreaterThan(relay.chats[second.id]);
  expect(await polls(1)).toEqual({ state: ['GET v1/state/revision'], reads: 0 });

  // Another device renames the other conversation. Only that one is fetched.
  relay.revision++;
  relay.workspace = {
    ...relay.workspace,
    conversations: relay.workspace.conversations.map((c) =>
      c.id === second.id ? { ...c, title: 'Renamed elsewhere' } : c,
    ),
  };
  relay.chats[second.id] = relay.revision;
  later();
  expect((await polls(1)).state).toEqual([
    'GET v1/state/revision',
    'GET v1/state/manifest',
    'POST v1/state/chats',
    'save_sync_state',
  ]);
  expect(workspace.conversations.find((c) => c.id === second.id)?.title).toBe('Renamed elsewhere');
  expect(workspace.conversations.find((c) => c.id === first.id)?.title).toBe('Renamed here');
  expect(await polls(1)).toEqual({ state: ['GET v1/state/revision'], reads: 0 });
  await transport.disconnectRelay();
});

it('writes the checkpoint at once for a change it takes in other than a reply moving on', async () => {
  // A copy saved after its checkpoint looks edited here after a restart, and merged with a rewind
  // or retry made elsewhere meanwhile it left a conflict copy of the chat. Only a reply's progress
  // waits for the interval.
  const { transport, workspace, relay, local, polls, marks, checkpoint } = await incrementalRelay();
  const id = workspace.conversations[0].id;
  const here = () => workspace.conversations.find((c) => c.id === id)!;
  const elsewhere = (change: (conversation: Conversation) => void) => {
    relay.revision++;
    relay.workspace = {
      ...relay.workspace,
      conversations: relay.workspace.conversations.map((c) => {
        if (c.id !== id) return c;
        const changed = structuredClone(c);
        change(changed);
        return changed;
      }),
    };
    relay.chats[id] = relay.revision;
  };
  // Another device sends a message, and its reply starts.
  elsewhere((c) =>
    c.messages.push(
      {
        id: crypto.randomUUID(),
        role: 'user',
        createdAt: '2026-10-09',
        status: 'complete',
        blocks: [{ type: 'markdown', text: 'Continue' }],
      },
      {
        id: crypto.randomUUID(),
        runId: crypto.randomUUID(),
        role: 'assistant',
        createdAt: '2026-10-09',
        status: 'running',
        blocks: [{ type: 'markdown', text: 'Work' }],
      },
    ),
  );
  expect((await polls(1)).state).toContain('save_sync_state');
  const saved = () =>
    (checkpoint() as { base: SharedWorkspace }).base.conversations.find((c) => c.id === id)!;
  expect(saved().messages).toHaveLength(2);
  // The reply's progress is saved here, and its checkpoint waits.
  elsewhere((c) => (c.messages[1].blocks = [{ type: 'markdown', text: 'Working' }]));
  expect((await polls(1)).state).not.toContain('save_sync_state');
  expect(here().messages[1].blocks).toEqual([{ type: 'markdown', text: 'Working' }]);
  expect(saved().messages[1].blocks).toEqual([{ type: 'markdown', text: 'Work' }]);
  // The chat moved to History there goes in at once.
  elsewhere((c) => (c.archived = true));
  expect((await polls(1)).state).toContain('save_sync_state');
  expect(saved().archived).toBe(true);
  // A change this computer makes and publishes still writes the checkpoint at intervals. The
  // page edits its own copy of a chat it received, never the baseline’s.
  workspace.conversations = workspace.conversations.map((c) =>
    c.id === id ? { ...structuredClone(c), title: 'Renamed here' } : c,
  );
  local.changes++;
  marks.mark(id);
  expect((await polls(1)).state).toEqual(['GET v1/state/revision', 'POST v1/state/patch']);
  await transport.disconnectRelay();
});

it('sends replicated settings only when they move, and deletes on both sides', async () => {
  const { transport, workspace, relay, local, polls, marks } = await incrementalRelay();
  // A computer added here belongs to the settings the relay keeps beside its conversations.
  workspace.fleet.computers.push({ id: crypto.randomUUID(), name: 'Laptop' });
  local.changes++;
  marks.mark();
  later();
  expect((await polls(1)).state).toEqual([
    'GET v1/state/revision',
    'POST v1/state/patch',
    'save_sync_state',
  ]);
  expect(relay.workspace.fleet.computers.map((c) => c.name)).toEqual(['QA', 'Laptop']);
  expect(relay.metaRevision).toBe(relay.revision);

  // A conversation deleted here is removed there, and one deleted there disappears here.
  const [first, second] = workspace.conversations;
  workspace.conversations = workspace.conversations.filter((c) => c.id !== first.id);
  local.changes++;
  marks.mark();
  expect((await polls(1)).state).toContain('POST v1/state/patch');
  expect(relay.workspace.conversations.map((c) => c.id)).toEqual([second.id]);
  expect(relay.chats[first.id]).toBeUndefined();
  relay.revision++;
  relay.workspace = { ...relay.workspace, conversations: [] };
  delete relay.chats[second.id];
  expect((await polls(1)).state).toContain('GET v1/state/manifest');
  expect(workspace.conversations).toEqual([]);
  await transport.disconnectRelay();
});

it('resumes from its checkpoint without syncing the whole workspace again', async () => {
  const { transport, workspace, relay, local, polls, marks, checkpoint } = await incrementalRelay();
  const [first] = workspace.conversations;
  first.title = 'Renamed here';
  local.changes++;
  marks.mark(first.id);
  later();
  expect((await polls(1)).state).toContain('save_sync_state');
  // The checkpoint carries the revisions its baseline came from.
  expect(checkpoint()).toMatchObject({
    revisions: { revision: relay.revision, metaRevision: relay.metaRevision },
  });
  // Connecting again reads it back, as a restarted app does, so the first poll is already
  // incremental instead of downloading and uploading the whole workspace once.
  await transport.disconnectRelay();
  expect(await transport.resumeRelay()).toBe(true);
  expect((await polls(1)).state).toEqual(['GET v1/state/revision']);
  expect(relay.workspace.conversations.find((c) => c.id === first.id)?.title).toBe('Renamed here');
  await transport.disconnectRelay();
});

it('publishes a conversation at once though another device wrote something else first', async () => {
  const { transport, workspace, relay, local, polls, marks } = await incrementalRelay();
  const [first] = workspace.conversations;
  first.title = 'Renamed here';
  local.changes++;
  marks.mark(first.id);
  // The relay moves between this poll's manifest and its patch, so the patch is refused.
  const original = native.invoke.getMockImplementation()!;
  let writes: (() => void) | undefined = () => {};
  native.invoke.mockImplementation(async (command, args) => {
    if (command === 'relay_request' && args.path === 'v1/state/patch' && writes) {
      relay.revision++;
      writes();
      writes = undefined;
    }
    return original(command, args);
  });
  const patch = 'POST v1/state/patch';
  expect((await polls(1)).state).toEqual(['GET v1/state/revision', patch, patch]);
  const there = (id: string) => relay.workspace.conversations.find((c) => c.id === id)!;
  const theirs = (id: string, change: Partial<Conversation>) => {
    const conversations = relay.workspace.conversations.map((c) =>
      c.id === id ? { ...c, ...change } : c,
    );
    relay.workspace = { ...relay.workspace, conversations };
    relay.chats[id] = relay.revision;
  };
  expect(there(first.id).title).toBe('Renamed here');
  expect(await polls(1)).toEqual({ state: ['GET v1/state/revision'], reads: 0 });
  // What that device wrote meanwhile is not taken for read, and is not written over.
  const [, second] = workspace.conversations.map((c) => c.id);
  workspace.conversations = workspace.conversations.map((c) => ({ ...c, title: 'Again' }));
  local.changes++;
  marks.mark(first.id);
  marks.mark(second);
  writes = () => theirs(second, { title: 'Theirs' });
  await polls(1);
  expect(there(first.id).title).toBe('Again');
  expect(there(second).title).toBe('Theirs');
  await polls(1);
  // Both edits of the second stand, one of them as a conflict copy, as with any two devices.
  const all = ['Again', 'Again (conflict copy)', 'Theirs'];
  expect(titles(workspace).sort()).toEqual(all);
  expect(titles(relay.workspace).sort()).toEqual(all);
  await transport.disconnectRelay();
});

it('never writes over a conversation of a later upload that another device wrote to', async () => {
  uploads.single = true;
  const { transport, workspace, relay, local, polls, marks } = await incrementalRelay();
  const [first, second] = workspace.conversations.map((c) => c.id);
  // Both take an upload each, and as the first goes out another device renames the second.
  workspace.conversations = workspace.conversations.map((c, n) => ({
    ...c,
    title: `Mine ${n}`,
    messages: [
      {
        id: crypto.randomUUID(),
        role: 'user' as const,
        blocks: [{ type: 'markdown' as const, text: 'Do it' }],
        status: 'complete' as const,
        createdAt: '2026-12-29',
      },
    ],
  }));
  local.changes++;
  marks.mark(first);
  marks.mark(second);
  const original = native.invoke.getMockImplementation()!;
  let written = false;
  native.invoke.mockImplementation(async (command, args) => {
    if (command === 'relay_request' && args.path === 'v1/state/patch' && !written) {
      written = true;
      relay.workspace = {
        ...relay.workspace,
        conversations: relay.workspace.conversations.map((c) =>
          c.id === second ? { ...c, title: 'Theirs' } : c,
        ),
      };
      relay.chats[second] = ++relay.revision;
    }
    return original(command, args);
  });
  await polls(1);
  const there = (id: string) => relay.workspace.conversations.find((c) => c.id === id)!.title;
  expect([there(first), there(second)]).toEqual(['Mine 0', 'Theirs']);
  // The next poll reads that, and both edits stand, one of them as a conflict copy.
  await polls(1);
  const all = ['Mine 0', 'Mine 1 (conflict copy)', 'Theirs'];
  expect(titles(relay.workspace).sort()).toEqual(all);
  expect(titles(workspace).sort()).toEqual(all);
  await transport.disconnectRelay();
});

it('sends no settings again while a conversation that changed here is yet to be read', async () => {
  const { transport, workspace, relay, local, polls, marks } = await incrementalRelay({
    answers: 1,
  });
  const [asked, other] = workspace.conversations.map((c) => c.id);
  workspace.conversations = workspace.conversations.map((c) =>
    c.id === asked
      ? { ...c, settings: { ...c.settings, model: 'next-model' } }
      : { ...c, archived: true },
  );
  const message = { conversationId: asked, text: 'Next', at: '2026-12-29T00:00:00.000Z' };
  workspace.queuedMessages = [{ ...message, id: crypto.randomUUID(), from: crypto.randomUUID() }];
  local.changes++;
  marks.mark(asked);
  marks.mark(other);
  marks.changes.meta();
  // Both moved there, the other one last, which is all the answer holds.
  for (const id of [asked, other]) relay.chats[id] = ++relay.revision;
  const original = native.invoke.getMockImplementation()!;
  native.invoke.mockImplementation(async (command, args) => {
    const answer = await original(command, args);
    if (command === 'relay_request' && args.path === 'v1/state/chats') relay.revision++;
    return answer;
  });
  await polls(1);
  expect(relay.workspace.queuedMessages ?? []).toEqual([]);
  native.invoke.mockImplementation(original);
  await polls(2);
  expect(relay.workspace.queuedMessages).toHaveLength(1);
  const chat = relay.workspace.conversations.find((c) => c.id === asked)!;
  expect(chat.settings.model).toBe('next-model');
  await transport.disconnectRelay();
});

it('leaves settings the relay refused for the next poll, with what changed with them', async () => {
  const { transport, workspace, relay, local, polls, marks } = await incrementalRelay();
  const [asked, other] = workspace.conversations.map((c) => c.id);
  const there = () => {
    const chat = relay.workspace.conversations.find((c) => c.id === asked)!;
    return [relay.workspace.queuedMessages?.length ?? 0, chat.settings.model];
  };
  const queue = (model: string, count: number) => {
    workspace.conversations = workspace.conversations.map((c) =>
      c.id === asked ? { ...c, settings: { ...c.settings, model } } : c,
    );
    const message = { conversationId: asked, text: 'Next', at: '2026-12-29T00:00:00.000Z' };
    workspace.queuedMessages = Array.from({ length: count }, () => ({
      ...message,
      id: crypto.randomUUID(),
      from: crypto.randomUUID(),
    }));
    local.changes++;
    marks.mark(asked);
    marks.changes.meta();
  };
  let writes: string | undefined;
  const original = native.invoke.getMockImplementation()!;
  native.invoke.mockImplementation(async (command, args) => {
    if (command === 'relay_request' && args.path === 'v1/state/patch' && writes) {
      relay.chats[writes] = ++relay.revision;
      writes = undefined;
    }
    return original(command, args);
  });
  // That chat moves on there as both go out: the message would be sent with the model before.
  queue('next-model', 1);
  writes = asked;
  await polls(1);
  expect(there()).toEqual([0, '']);
  await polls(1);
  expect(there()).toEqual([1, 'next-model']);
  // So do they where another one does: more may have changed here since.
  queue('last-model', 0);
  writes = other;
  await polls(1);
  expect(there()).toEqual([1, 'next-model']);
  await polls(1);
  expect(there()).toEqual([0, 'last-model']);
  await transport.disconnectRelay();
});
/** A relay two conversations are settled with, and what its messages run with. */
async function queueing(options: Parameters<typeof incrementalRelay>[0] = {}) {
  const settled = await incrementalRelay(options);
  const { workspace, relay, local, marks } = settled;
  const [asked, other] = workspace.conversations.map((c) => c.id);
  /** The model the relay has of a conversation. */
  const model = (id: string) =>
    relay.workspace.conversations.find((c) => c.id === id)!.settings.model;
  /** The conversation gets this model for its next message. */
  const choose = (model: string, id = asked) => {
    workspace.conversations = workspace.conversations.map((c) =>
      c.id === id
        ? { ...c, chosenAt: choiceTime([c.chosenAt]), settings: { ...c.settings, model } }
        : c,
    );
    local.changes++;
    marks.mark(id);
  };
  return {
    ...settled,
    asked,
    other,
    model,
    choose,
    // The one it has of each queued message's conversation.
    there: () => (relay.workspace.queuedMessages ?? []).map((m) => model(m.conversationId)),
    /** The conversation gets this model for its next message, and one is queued in it. */
    queue(model: string, id = asked) {
      choose(model, id);
      const { settings, chosenAt } = workspace.conversations.find((c) => c.id === id)!;
      const [from, at] = [crypto.randomUUID(), new Date().toISOString()];
      const own = { conversationId: id, settings, chosenAt, text: 'Next', from, at };
      const message = { ...own, id: crypto.randomUUID() };
      workspace.queuedMessages = [...(workspace.queuedMessages ?? []), message];
      marks.changes.meta();
    },
    /** Runs `act` once, as the relay is asked for `path`, before or after it answered. */
    during(path: string, act: () => void, after = false) {
      const original = native.invoke.getMockImplementation()!;
      let due = true;
      native.invoke.mockImplementation(async (command, args) => {
        const now = due && command === 'relay_request' && args.path === path;
        if (now) due = false;
        if (now && !after) act();
        const answer = await original(command, args);
        if (now && after) act();
        return answer;
      });
    },
    /** What is done here goes up, and the relay takes it, but its answer is lost. */
    async unheard(act: () => void) {
      act();
      const original = native.invoke.getMockImplementation()!;
      native.invoke.mockImplementation(async (command, args) => {
        const answer = await original(command, args);
        if (command !== 'relay_request' || args.path !== 'v1/state/patch') return answer;
        native.invoke.mockImplementation(original);
        throw new Error('Connection lost.');
      });
      await expect(settled.transport.pollRelay()).rejects.toThrow('Connection lost.');
    },
    /** A conversation changes here. */
    change(id: string, change: Partial<Conversation>) {
      workspace.conversations = workspace.conversations.map((c) =>
        c.id === id ? { ...c, ...change } : c,
      );
      local.changes++;
      marks.mark(id);
    },
  };
}

it('keeps a message queued while an upload was on its way as another device changed the settings', async () => {
  const { transport, workspace, relay, local, polls, marks, ...more } = await queueing();
  const { other, there, queue, during } = more;
  queue('');
  await polls(1);
  // The poll reads settings changed there and uploads a conversation, as another one is queued.
  relay.metaRevision = ++relay.revision;
  relay.workspace = { ...relay.workspace, claudeInstructions: 'Be brief.' };
  workspace.conversations.find((c) => c.id === other)!.title = 'Renamed';
  local.changes++;
  marks.mark(other);
  during('v1/state/patch', () => queue('next-model'));
  await polls(1);
  expect(workspace.claudeInstructions).toBe('Be brief.');
  expect(workspace.queuedMessages).toHaveLength(2);
  await polls(1);
  expect(there()).toEqual(['next-model', 'next-model']);
  expect(relay.workspace.claudeInstructions).toBe('Be brief.');
  await transport.disconnectRelay();
});

it('sends a message with the first model where its writer went back to it', async () => {
  for (const dropsChoices of [false, true]) {
    vi.resetModules();
    const { transport, workspace, relay, polls, ...more } = await queueing({ dropsChoices });
    const { queue, choose, asked } = more;
    const before = relay.chats[asked];
    // Another model, a message, and the first one again, all before the next sync.
    queue('next-model');
    choose('');
    expect((await polls(1)).state).toContain('POST v1/state/patch');
    const [message] = relay.workspace.queuedMessages!;
    const chat = relay.workspace.conversations.find((c) => c.id === message.conversationId)!;
    // A relay that drops when that was is not told of it, now nor as the conversation goes on there.
    expect([!chat.chosenAt, relay.chats[asked] === before]).toEqual([dropsChoices, dropsChoices]);
    if (!dropsChoices) expect(goesWith(message, chat).model).toBe('');
    relay.chats[chat.id] = ++relay.revision;
    const conversations = relay.workspace.conversations.map((c) =>
      c === chat ? { ...c, title: 'Goes on' } : c,
    );
    relay.workspace = { ...relay.workspace, conversations };
    expect((await polls(1)).state).not.toContain('POST v1/state/patch');
    expect(titles(workspace)).toEqual(['Goes on', 'Second']);
    await transport.disconnectRelay();
  }
});

/** Changes every conversation, each of which takes an upload of its own. */
const changeEach = (workspace: Workspace) => {
  uploads.single = true;
  for (const conversation of workspace.conversations) conversation.title += ', changed';
};

it('records what the relay took before an upload that failed', async () => {
  const { transport, workspace, relay, marks, other, there, queue } = await queueing();
  changeEach(workspace);
  queue('next-model');
  marks.mark(other);
  const original = native.invoke.getMockImplementation()!;
  let uploads = 0;
  native.invoke.mockImplementation(async (command, args) =>
    command === 'relay_request' && args.path === 'v1/state/patch' && ++uploads === 2
      ? { status: 500, body: { error: 'Broken.' } }
      : original(command, args),
  );
  await expect(transport.pollRelay()).rejects.toThrow('Broken.');
  expect(there()).toEqual(['next-model']);
  // The computer that runs the conversation sends the message, and the user goes back to the model
  // before and queues another.
  relay.metaRevision = ++relay.revision;
  relay.workspace = { ...relay.workspace, queuedMessages: [] };
  queue('');
  const [, second] = workspace.queuedMessages!;
  for (let poll = 0; poll < 2; poll++) expect(await transport.pollRelayNow()).not.toBeNull();
  expect(there()).toEqual(['']);
  expect(relay.workspace.queuedMessages).toEqual([second]);
  expect(workspace.queuedMessages).toEqual([second]);
  expect(relay.workspace.conversations).toHaveLength(2);
  await transport.disconnectRelay();
});

/** The titles and models of the conversations a workspace holds. */
const chosen = (workspace: Pick<Workspace, 'conversations'>) =>
  workspace.conversations.map((c) => `${c.title}: ${c.settings.model}`);

it('hears of an upload whose answer was lost, so that nothing it carried comes back', async () => {
  const { transport, workspace, relay, polls, marks, ...more } = await queueing();
  const { queue, unheard, change, choose, asked, other } = more;
  // A message another device sends on, or takes back, and one that is taken back here. Another page of
  // this browser, which the relay takes for the same device, sends something of its own meanwhile.
  await unheard(() => queue(''));
  expect(relay.workspace.queuedMessages).toHaveLength(1);
  relay.took = [...relay.took, crypto.randomUUID()];
  relay.metaRevision = ++relay.revision;
  relay.workspace = { ...relay.workspace, queuedMessages: [] };
  await polls(3);
  for (const side of [workspace, relay.workspace]) expect(side.queuedMessages).toEqual([]);
  await unheard(() => queue(''));
  workspace.queuedMessages = [];
  marks.changes.meta();
  await polls(3);
  for (const side of [workspace, relay.workspace]) expect(side.queuedMessages).toEqual([]);
  // A conversation that changes once more stays one, as does a new one that gets its title.
  await unheard(() => change(asked, { title: 'One' }));
  change(asked, { title: 'Two' });
  await polls(1);
  await unheard(() => choose('sonnet', other));
  choose('opus', other);
  await polls(1);
  const made = { ...workspace.conversations[0], id: crypto.randomUUID(), title: 'New' };
  await unheard(() => {
    workspace.conversations = [...workspace.conversations, made];
    marks.mark(made.id);
  });
  change(made.id, { title: 'Named' });
  await polls(3);
  for (const side of [workspace, relay.workspace])
    expect(chosen(side)).toEqual(['Two: ', 'Second: opus', 'Named: ']);
  // A computer that gets another name twice.
  const rename = (name: string) => {
    const computers = workspace.fleet.computers.map((computer) => ({ ...computer, name }));
    workspace.fleet = { ...workspace.fleet, computers };
    marks.changes.meta();
  };
  await unheard(() => rename('Work'));
  rename('Home');
  await polls(2);
  expect(relay.workspace.fleet.computers.map((c) => c.name)).toEqual(['Home']);
  await transport.disconnectRelay();
});

it('keeps what came from another device with an upload whose answer was lost', async () => {
  const running = (text: string, status: 'running' | 'complete') => [
    {
      id: '00000000-0000-4000-9000-0000000000a1',
      role: 'assistant' as const,
      runId: '00000000-0000-4000-9000-0000000000a2',
      blocks: [{ type: 'markdown' as const, text }],
      status,
      createdAt: '2026-12-31',
    },
  ];
  const { transport, workspace, relay, polls, ...more } = await queueing({
    prepare: ({ conversations }) => {
      conversations[0].messages = running('Working on it', 'running');
    },
  });
  await polls(1);
  // The reply ends elsewhere and a setting changes there, as the conversation is named here.
  relay.chats[more.asked] = relay.metaRevision = ++relay.revision;
  relay.workspace = {
    ...relay.workspace,
    claudeInstructions: 'Be brief.',
    conversations: relay.workspace.conversations.map((c) =>
      c.id === more.asked ? { ...c, messages: running('Done', 'complete') } : c,
    ),
  };
  await more.unheard(() => {
    more.change(more.asked, { title: 'Named here' });
    more.queue('', more.other);
  });
  for (let poll = 0; poll < 3; poll++) {
    for (const side of [workspace, relay.workspace]) {
      const conversation = side.conversations.find((c) => c.id === more.asked)!;
      expect(conversation.title).toBe('Named here');
      expect(conversation.messages[0]).toMatchObject({ status: 'complete' });
      expect(side.claudeInstructions).toBe('Be brief.');
      expect(side.queuedMessages).toHaveLength(1);
      expect(side.conversations).toHaveLength(2);
    }
    await polls(1);
  }
  await transport.disconnectRelay();
});

it('knows on a phone what an upload carried, whose page was closed as it went', async () => {
  const { transport, workspace, relay, polls, ...more } = await queueing({ phone: true });
  const takesBack = () => {
    relay.metaRevision = ++relay.revision;
    relay.workspace = { ...relay.workspace, queuedMessages: [] };
  };
  /** How many uploads its page would start with. */
  const kept = () => {
    const [[, text]] = [...phone.data].filter(([key]) => key.endsWith(':sent'));
    return JSON.parse(text).length;
  };
  const original = native.invoke.getMockImplementation()!;
  const uploads = (upload: (come: () => unknown) => unknown) =>
    native.invoke.mockImplementation(async (command, args) => {
      const come = () => original(command, args);
      return args.path === 'v1/state/patch' ? upload(come) : come();
    });
  // Another device writes as a message goes up, which the relay refuses and which goes again as it was.
  more.queue('');
  more.during('v1/state/patch', takesBack);
  await polls(1);
  expect([relay.workspace.queuedMessages, kept()]).toEqual([[], 1]);
  await new Promise<void>((closed) => {
    uploads(async (come) => {
      await come();
      closed();
      return new Promise(() => {});
    });
    void transport.pollRelay();
  });
  native.invoke.mockImplementation(original);
  expect(relay.workspace.queuedMessages).toHaveLength(1);
  takesBack();
  const page = await more.opens();
  for (let poll = 0; poll < 3; poll++) expect(await page.pollRelay()).not.toBeNull();
  for (const side of [workspace, relay.workspace]) expect(side.queuedMessages).toEqual([]);
  expect(kept()).toBe(0);
  // However long uploads fail, it keeps the last one alone. From the second on, one that carries nothing
  // goes first and comes.
  for (const title of ['One', 'Two', 'Three']) {
    more.change(more.asked, { title });
    let comes = title === 'One' ? 0 : 1;
    uploads((come) => (comes-- > 0 ? come() : { status: 502, body: { error: 'Not now.' } }));
    await expect(page.pollRelay()).rejects.toThrow('Not now.');
    expect(kept()).toBe(1);
  }
  native.invoke.mockImplementation(original);
  for (let poll = 0; poll < 2; poll++) expect(await page.pollRelay()).not.toBeNull();
  expect([titles(relay.workspace), kept()]).toEqual([['Three', 'Second'], 0]);
  await page.disconnectRelay();
});

it('takes a queued message that its conversation holds for sent, whatever it heard', async () => {
  // By a relay that names no uploads, and here first, or there first, where its sender queues it again.
  for (const comes of ['here', 'there'] as const) {
    vi.resetModules();
    const { transport, workspace, relay, polls, ...more } = await queueing({
      forgetsUploads: true,
    });
    await more.unheard(() => more.queue(''));
    const [message] = relay.workspace.queuedMessages!;
    // The computer that runs the conversation sends it.
    relay.chats[more.asked] = relay.metaRevision = ++relay.revision;
    relay.workspace = {
      ...relay.workspace,
      queuedMessages: [],
      conversations: relay.workspace.conversations.map((c) =>
        c.id === more.asked
          ? {
              ...c,
              messages: [
                {
                  id: message.id,
                  role: 'user' as const,
                  blocks: [{ type: 'markdown' as const, text: message.text }],
                  status: 'complete' as const,
                  createdAt: message.at,
                },
              ],
            }
          : c,
      ),
    };
    const { metaRevision } = relay;
    const uploads = (await polls(1)).state.filter((r) => r === 'POST v1/state/patch');
    // One that carries nothing, to be sure that the first can't come any more.
    expect([uploads.length, relay.metaRevision]).toEqual([1, metaRevision]);
    expect(workspace.queuedMessages).toEqual([]);
    if (comes === 'there') {
      relay.metaRevision = ++relay.revision;
      relay.workspace = { ...relay.workspace, queuedMessages: [message] };
      await polls(1);
    }
    for (const side of [workspace, relay.workspace]) expect(side.queuedMessages).toEqual([]);
    await transport.disconnectRelay();
  }
});

it('keeps all that came as a computer gets another name on both sides', async () => {
  const { transport, workspace, relay, polls, there, queue, during } = await queueing();
  const renamed = (fleet: Workspace['fleet'], name: string) => ({
    ...fleet,
    computers: fleet.computers.map((computer) => ({ ...computer, name })),
  });
  // The poll reads a computer's other name there, with another computer, and sends a message, as its
  // user renames the first one too.
  relay.metaRevision = ++relay.revision;
  const fleet = renamed(relay.workspace.fleet, 'Work');
  fleet.computers.push({ id: crypto.randomUUID(), name: 'Laptop' });
  relay.workspace = { ...relay.workspace, fleet };
  queue('next-model');
  during('v1/state/patch', () => (workspace.fleet = renamed(workspace.fleet, 'Personal')));
  await polls(1);
  expect(there()).toEqual(['next-model']);
  // The computer that runs the conversation sends the message, which does not come back.
  relay.metaRevision = ++relay.revision;
  relay.workspace = { ...relay.workspace, queuedMessages: [] };
  await polls(2);
  expect(there()).toEqual([]);
  expect(workspace.queuedMessages).toEqual([]);
  for (const { fleet } of [workspace, relay.workspace])
    expect(fleet.computers.map((computer) => computer.name)).toEqual(['Personal', 'Laptop']);
  await transport.disconnectRelay();
});

const chancesOf = (seed: number) => () => {
  seed = (seed + 0x6d2b79f5) | 0;
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
/**
 * Syncs three conversations while their user and another device act at random before, between and
 * during the requests, and says which promise of a queued message an upload broke, if any. A sync
 * sends what it read at its start, so what its user did since is held against the next one. Who chose
 * which model, by which clock, and what the writer of each message saw is written down here as it
 * happens, and once all is at rest each message still queued goes with the last choice. The core has
 * the same (src-tauri/core/src/relay_sync/tests/random.rs).
 *
 * A phone's page is closed in the middle of it too, as an upload is on its way or something is saved, and
 * opened again from what it had saved.
 */
async function randomSyncs(seed: number, asPhone = false, syncs = 8) {
  const chance = chancesOf(seed);
  const pick = <T>(items: readonly T[]) => items[Math.floor(chance() * items.length)];
  uploads.single = chance() < 0.7;
  const busy = 0.15 + chance() * 0.45;
  /** The seconds the clock of the other device is ahead of this one. */
  const ahead = Math.floor(chance() * 81) - 40;
  // In half of them each conversation has a reply at work elsewhere, and a message sent there joins it.
  const reply = (text: string): Message => ({
    ...{ id: '00000000-0000-4000-9000-0000000000a1', role: 'assistant', status: 'running' },
    ...{ runId: '00000000-0000-4000-9000-0000000000a2', createdAt: '2026-12-31' },
    blocks: [{ type: 'markdown', text }],
  });
  const answered = chance() < 0.5;
  const settled = await incrementalRelay({
    phone: asPhone,
    prepare: (workspace) => {
      const [first, second] = workspace.conversations;
      const all = [first, second, { ...first, id: crypto.randomUUID(), title: 'Third' }];
      const messages = answered ? [reply('Working on it')] : [];
      workspace.conversations = all.map((c) => ({ ...c, messages }));
    },
  });
  const { workspace, relay, local, marks, saves } = settled;
  let { transport } = settled;
  const ids = workspace.conversations.map((c) => c.id);
  const broken: string[] = [];
  const story: string[] = [];
  // What undoes each act that a phone's page has not saved yet, and ends with it.
  let unsaved: (() => void)[] = [];
  let open = true;
  let close = () => {};
  let closed = new Promise<void>((resolve) => (close = resolve));
  /** The page ends here, and nothing it waits for comes any more. */
  const closes = (when: string) => {
    story.push(`THE PAGE is closed ${when}`);
    open = false;
    for (const undo of unsaved.reverse()) undo();
    unsaved = [];
    close();
    return new Promise<never>(() => {});
  };
  /** Does something on the page, and opens it again where it is closed in the middle of that. */
  const onPage = async (work: () => Promise<unknown>) => {
    await Promise.race([work(), closed]);
    if (open) return;
    closed = new Promise<void>((resolve) => (close = resolve));
    transport = await settled.opens();
    story.push('THE PAGE is opened again');
    open = true;
  };
  const name = (id: string) => 'ABC'[ids.indexOf(id)];
  // Each act has a moment, by the clock of the device it is done on. The choices made in each
  // conversation one after the other, which may come back to a model, here and there, and those in which
  // one was made without knowing of the last.
  let moment = 0;
  const now = (seconds: number) => new Date(1_798_000_000_000 + (++moment + seconds) * 1000);
  type Choice = { at: string; model: string };
  const made = (c: Conversation): Choice => ({ at: c.chosenAt ?? '', model: c.settings.model });
  const same = (a: Choice, b: Choice) => a.at === b.at && a.model === b.model;
  const choices = new Map<string, Choice[]>(workspace.conversations.map((c) => [c.id, [made(c)]]));
  const apart = new Set<string>();
  const last = (id: string) => choices.get(id)!.at(-1)!;
  /** The choice a copy has, whose time a merge may have moved past that of one it replaced. */
  const choiceOf = (id: string, { at, model }: Choice) =>
    choices
      .get(id)!
      .filter((choice) => choice.model === model && choice.at <= at)
      .reduce<Choice | undefined>((a, b) => (a && a.at > b.at ? a : b), undefined);
  /** A model chosen on a device that has the conversation so, with these messages queued. */
  const chooses = (c: Conversation, shared: SharedMeta, seconds: number) => {
    if (!same(made(c), last(c.id))) apart.add(c.id);
    const model = pick(['opus', 'sonnet', 'haiku']);
    const waiting = (shared.queuedMessages ?? []).filter((m) => m.conversationId === c.id);
    const chosenAt = choiceTime(
      [c, ...waiting].map((of) => of.chosenAt),
      now(seconds),
    );
    choices.get(c.id)!.push({ at: chosenAt, model });
    return { settings: { ...c.settings, model }, chosenAt };
  };
  // The messages queued here and there, with what their writer saw, which an older app does not say.
  type Queued = { chat: string; name: string; saw?: Choice; back?: number };
  let queued = 0;
  const own = new Map<string, Queued & { saw: Choice }>();
  const theirs = new Map<string, Queued>();
  const sentOn = new Set<string>();
  const of = (side: SharedWorkspace, id: string) => side.conversations.find((c) => c.id === id)!;
  const there = (id: string) => of(relay.workspace, id).settings.model;
  const change = (id: string, change: (c: Conversation) => Partial<Conversation>) => {
    workspace.conversations = workspace.conversations.map((c) =>
      c.id === id ? { ...c, ...change(c) } : c,
    );
    local.changes++;
    marks.mark(id);
  };
  const settings = () => {
    local.changes++;
    marks.changes.meta();
  };
  const message = (c: Conversation, seconds: number, older = false) => ({
    id: crypto.randomUUID(),
    conversationId: c.id,
    text: 'Next',
    ...(older ? {} : { settings: c.settings, chosenAt: c.chosenAt }),
    from: crypto.randomUUID(),
    at: now(seconds).toISOString(),
  });
  const user = [
    () => {
      const id = pick(ids);
      change(id, (c) => chooses(c, workspace, 0));
      const [made, choice] = [choices.get(id)!, last(id)];
      unsaved.push(() => void made.splice(made.indexOf(choice), 1));
      story.push(`${name(id)} gets ${last(id).model}`);
    },
    () => {
      const id = pick(ids);
      const next = message(of(workspace, id), 0);
      const label = `q${++queued}`;
      own.set(next.id, { chat: id, name: label, saw: made(of(workspace, id)) });
      unsaved.push(() => void own.delete(next.id));
      workspace.queuedMessages = [...(workspace.queuedMessages ?? []), next];
      settings();
      story.push(`${label} queued in ${name(id)}`);
    },
    () => {
      const waits = (workspace.queuedMessages ?? []).filter((m) => own.has(m.id));
      if (!waits.length) return;
      const { id } = pick(waits);
      own.get(id)!.back = ++moment;
      unsaved.push(() => void (own.get(id)!.back = undefined));
      workspace.queuedMessages = workspace.queuedMessages!.filter((m) => m.id !== id);
      settings();
      story.push(`${own.get(id)!.name} taken back`);
    },
    () => {
      const id = pick(ids);
      moment++;
      change(id, () => ({ title: `Title ${moment}` }));
      story.push(`${name(id)} renamed`);
    },
    () => {
      workspace.claudeInstructions = `Words ${++moment}`;
      settings();
      story.push('a setting changed');
    },
  ];
  const changesThere = (id: string, change: (c: Conversation) => Partial<Conversation>) => {
    const conversations = relay.workspace.conversations.map((c) =>
      c.id === id ? { ...c, ...change(c) } : c,
    );
    relay.workspace = { ...relay.workspace, conversations };
  };
  const other = [
    () => {
      const id = pick(ids);
      changesThere(id, (c) => chooses(c, relay.workspace, ahead));
      relay.chats[id] = ++relay.revision;
      story.push(`(${name(id)} gets ${last(id).model} there)`);
    },
    () => {
      const id = pick(ids);
      relay.chats[id] = ++relay.revision;
      const step = reply(`Step ${String(relay.revision).padStart(5, '0')}`);
      if (answered) changesThere(id, (c) => ({ messages: [step, ...c.messages.slice(1)] }));
      story.push(`(${name(id)} goes on there)`);
    },
    () => {
      const id = pick(ids);
      const older = chance() < 0.5;
      const next = message(of(relay.workspace, id), ahead, older);
      const saw = older ? undefined : made(of(relay.workspace, id));
      const label = `t${theirs.size}`;
      theirs.set(next.id, { chat: id, name: label, saw });
      const queuedMessages = [...(relay.workspace.queuedMessages ?? []), next];
      relay.workspace = { ...relay.workspace, queuedMessages };
      relay.metaRevision = ++relay.revision;
      story.push(`(${label} queued in ${name(id)} there)`);
    },
    () => {
      const queue = relay.workspace.queuedMessages ?? [];
      if (!queue.length) return;
      const { id } = pick(queue);
      sentOn.add(id);
      theirs.delete(id);
      const queuedMessages = queue.filter((m) => m.id !== id);
      relay.workspace = { ...relay.workspace, queuedMessages };
      relay.metaRevision = ++relay.revision;
      const { conversationId } = queue.find((m) => m.id === id)!;
      const message = { ...reply('Next'), id, role: 'user' as const, status: 'complete' as const };
      const { runId: _, ...sent } = message;
      if (answered) {
        relay.chats[conversationId] = relay.revision;
        changesThere(conversationId, (c) => ({ messages: [...c.messages, sent] }));
      }
      story.push(`(${own.get(id)?.name ?? 'one of theirs'} sent on there)`);
    },
    () => {
      relay.took = [...relay.took, crypto.randomUUID()];
      relay.revision++;
      story.push('(another page of this browser sends)');
    },
  ];
  let acting = true;
  const acts = (share: number, whose: (() => void)[]) => {
    while (acting && chance() < share) pick(whose)();
  };
  const everyone = [...user, ...user, ...other];
  let begun = 0;
  let uploadsNow = 0;
  const stats = { refused: 0, later: 0, published: 0, early: 0, outdone: 0, unheard: 0 };
  // An upload the network brings late, ahead of some later one.
  let late: any;
  const lost = () => {
    stats.unheard++;
    throw new Error('Connection lost.');
  };
  // Whether the page took something in that its checkpoint does not hold yet: closed right then, it takes
  // that for its own, which is left so (docs/plan.md).
  let came = false;
  const { applyChats } = settled.runtime;
  settled.runtime.applyChats = (...given) => {
    came = true;
    return applyChats(...given);
  };
  phone.writes = async (write, keys) => {
    const names = ['index', 'sync', 'sent'].filter((name) => keys.some((key) => key.endsWith(name)));
    const ends = asPhone && acting && open && chance() < 0.06;
    if (ends && !came && chance() < 0.5) return closes(`before ${names} was saved`);
    write();
    if (names.includes('index')) unsaved = [];
    if (names.includes('sync')) came = false;
    if (ends && !came) return closes(`after ${names} was saved`);
  };
  /** A copy of a conversation has a choice made before, and never names the time of another one. */
  const chosenSo = (c: Conversation) => {
    const then = choices.get(c.id)!.filter(({ at }) => at === (c.chosenAt ?? ''));
    if (!choiceOf(c.id, made(c)) || (then.length && !then.some((choice) => same(choice, made(c)))))
      broken.push(`${name(c.id)} has ${JSON.stringify(made(c))}, not chosen then`);
  };
  const original = native.invoke.getMockImplementation()!;
  native.invoke.mockImplementation(async (command, args) => {
    if (command !== 'relay_request' || !open) return original(command, args);
    const upload = args.path === 'v1/state/patch';
    if (upload && late && chance() < 0.6) {
      const { status } = await original(command, late);
      late = undefined;
      story.push(`(an upload came late: ${status})`);
    }
    const ends = asPhone && upload && acting && chance() < 0.1;
    if (ends) stats.unheard++;
    if (ends && chance() < 0.3) return closes('before its upload went');
    if (upload && acting && chance() < 0.08) {
      if (chance() < 0.7) late = structuredClone(args);
      story.push(late ? 'UPLOAD held back' : 'UPLOAD lost');
      lost();
    }
    acts(upload ? busy : busy / 2, upload ? everyone : user);
    const queueBefore = new Set((relay.workspace.queuedMessages ?? []).map((m) => m.id));
    const modelsBefore = new Map(ids.map((id) => [id, there(id)]));
    const answer = await original(command, args);
    if (upload) {
      const first = !uploadsNow++;
      if (answer.status !== 200) stats.refused++;
      else {
        if (!first) stats.later++;
        const holds = args.body.upsert?.map(
          (c: Conversation) => `${name(c.id)}=${c.settings.model}`,
        );
        const queue = (relay.workspace.queuedMessages ?? []).map((m) => m.id);
        const named = queue.map((id) => (own.get(id) ?? theirs.get(id))?.name ?? '?');
        story.push(`UPLOAD ${uploadsNow}: ${holds ?? ''}${args.body.meta ? ` [${named}]` : ''}`);
        const breaks = (what: string) => broken.push(what);
        for (const [id, m] of own) {
          const held = queue.includes(id);
          const model = there(m.chat);
          const came = held && !queueBefore.has(id);
          const changed = modelsBefore.get(m.chat) !== model;
          // Whether a model was chosen for its conversation before the one its writer saw: the one that
          // has there, and the one the computer that runs it would send the message with.
          const item = relay.workspace.queuedMessages?.find((other) => other.id === id);
          const saw = choiceOf(m.chat, m.saw)!;
          const since = choices.get(m.chat)!.filter((choice) => choice.at >= saw.at);
          const older = (model: string) => !since.some((choice) => choice.model === model);
          const late = held && older(model);
          // Of two choices made apart, the one that stands over one of a clock ahead of its own has a
          // time after both. What is chosen here before that time came passes for the earlier until the
          // conversation itself is there, which is left so (docs/plan.md).
          const stands = made(of(relay.workspace, m.chat));
          const moved = ahead > 0 && !choices.get(m.chat)!.some(({ at }) => at === stands.at);
          const goes = held && goesWith(item!, of(relay.workspace, m.chat)).model;
          const wrong = goes !== false && !moved && older(goes);
          const back = m.back !== undefined && m.back <= begun;
          if (came) stats.published++;
          if (late) stats.early++;
          if (wrong) breaks(`${m.name} goes with an older model than its writer saw`);
          if (came && back) breaks(`${m.name} came though taken back`);
          if (came && sentOn.has(id)) breaks(`${m.name} came back after it was sent`);
          if (held && changed && back) breaks(`${m.name}, taken back, got another model`);
          if (!held && queueBefore.has(id) && m.back === undefined)
            breaks(`${m.name} was withdrawn`);
        }
        for (const [id, m] of theirs) if (!queue.includes(id)) breaks(`${m.name} was lost`);
        for (const id of ids) chosenSo(of(relay.workspace, id));
      }
    }
    acts(upload ? busy : busy / 2, user);
    if (asPhone && acting && chance() < 0.5) await saves();
    if (ends) return closes('before it heard of its upload');
    if (upload && acting && chance() < 0.12) {
      story.push('ITS ANSWER lost');
      lost();
    }
    if (upload && acting && chance() < 0.05) {
      stats.unheard++;
      story.push('ITS ANSWER another one');
      return { status: 502, body: { error: 'Connection lost.' } };
    }
    return answer;
  });
  for (let n = 0; n < syncs + 5 && !broken.length; n++) {
    acting = n < syncs;
    acts(0.6, everyone);
    if (asPhone && chance() < 0.7) await onPage(saves);
    begun = moment;
    uploadsNow = 0;
    story.push('SYNC');
    const polls = () => (chance() < 0.7 ? transport.pollRelayNow() : transport.pollRelay());
    await onPage(() =>
      polls().catch((error) => {
        if (error.message !== 'Connection lost.') throw error;
      }),
    );
    if (asPhone && acting && chance() < 0.15) await onPage(() => closes('after a sync'));
    // A phone's page also syncs before its checkpoint is due again.
    if (!asPhone || chance() < 0.5) later();
  }
  if (!broken.length) {
    const texts = (shared: Pick<SharedWorkspace, 'queuedMessages'>) =>
      (shared.queuedMessages ?? []).map((m) => m.id).sort();
    const due = [...own].filter(([id, m]) => m.back === undefined && !sentOn.has(id));
    const expected = [...due.map(([id]) => id), ...theirs.keys()].sort();
    if (`${texts(relay.workspace)}` !== `${expected}`)
      broken.push('another queue there in the end');
    if (`${texts(workspace)}` !== `${expected}`) broken.push('another queue here in the end');
    // Both hold the same choice of each conversation, which is the last one where each was made knowing
    // of the one before. Of two made apart one stands, and the other in a conflict copy.
    for (const id of ids) {
      const [here, there] = [workspace, relay.workspace].map((side) => made(of(side, id)));
      chosenSo(of(relay.workspace, id));
      if (!same(here, there) || (!apart.has(id) && !same(here, last(id))))
        broken.push(
          `${name(id)} has ${JSON.stringify([here, there, last(id)])} here, there and last`,
        );
    }
    // Each message goes with that one, or with what its writer saw if that was chosen later.
    for (const message of relay.workspace.queuedMessages ?? []) {
      const known = own.get(message.id) ?? theirs.get(message.id);
      if (!known) continue;
      const { chat, name, saw } = known;
      const stands = made(of(relay.workspace, chat));
      const due = saw && saw.at >= stands.at ? saw : stands;
      const goes = goesWith(message, of(relay.workspace, chat)).model;
      if (goes !== due.model) broken.push(`${name} goes with ${goes}, not ${due.model}`);
      if (saw && !same(saw, due)) stats.outdone++;
    }
    if (relay.workspace.claudeInstructions !== workspace.claudeInstructions)
      broken.push('another setting there in the end');
  }
  await transport.disconnectRelay();
  return { broken, story, stats };
}

it('keeps what it promises of queued messages through random syncs', async () => {
  // After a change to the sync more of them:
  // RANDOM_SYNCS=5000 npx vitest run src/lib/transport.test.ts -t "random syncs"
  const runs = Number(process.env.RANDOM_SYNCS ?? 30);
  const from = Number(process.env.RANDOM_FROM ?? 1);
  const stats = { refused: 0, later: 0, published: 0, early: 0, outdone: 0, unheard: 0 };
  for (let seed = from; seed < from + runs; seed++) {
    vi.resetModules();
    native.invoke.mockReset();
    // Every third on a phone.
    const run = await randomSyncs(seed, seed % 3 === 0);
    expect(run.broken, `seed ${seed}:\n${run.story.join('\n')}`).toEqual([]);
    for (const key of Object.keys(stats) as (keyof typeof stats)[]) stats[key] += run.stats[key];
  }
  // They reach what they are for, messages ahead of their conversation most of all.
  expect(Math.min(...Object.values(stats))).toBeGreaterThan(runs / 4);
  if (process.env.RANDOM_SYNCS) console.log(`${runs} runs: ${JSON.stringify(stats)}`);
}, 1_800_000);

it('publishes a change made here while the first sync ran', async () => {
  let ended = false;
  // A reply ends here while the connection's first sync writes its checkpoint.
  const { transport, workspace, relay, polls } = await incrementalRelay({
    onCheckpoint: ({ workspace, mark }) => {
      if (ended) return;
      ended = true;
      workspace.conversations[0].title = 'Changed during the first sync';
      mark(workspace.conversations[0].id);
    },
  });
  expect(ended).toBe(true);
  // That sync read this device before the change, so the next poll publishes it.
  expect((await polls(1)).state).toContain('POST v1/state/patch');
  const [first] = workspace.conversations;
  expect(relay.workspace.conversations.find((c) => c.id === first.id)?.title).toBe(
    'Changed during the first sync',
  );
  await transport.disconnectRelay();
});

it('keeps an edit made here while the patch was on its way', async () => {
  const { transport, workspace, relay, local, polls, marks } = await incrementalRelay();
  const [first, second] = workspace.conversations;
  // A reply runs here in Second, and its start is already published.
  second.messages.push(
    {
      id: crypto.randomUUID(),
      role: 'user',
      status: 'complete',
      createdAt: '2026-09-27',
      blocks: [{ type: 'markdown', text: 'Go' }],
    },
    {
      id: crypto.randomUUID(),
      role: 'assistant',
      runId: crypto.randomUUID(),
      status: 'running',
      createdAt: '2026-09-27',
      blocks: [{ type: 'markdown', text: 'Working' }],
    },
  );
  local.changes++;
  marks.mark(second.id);
  await polls(1);
  // The phone picks another model for Second's next reply while this device edits First, so
  // the next poll both sends a conversation and takes one in.
  relay.revision++;
  relay.workspace = {
    ...relay.workspace,
    conversations: relay.workspace.conversations.map((c) =>
      c.id === second.id ? { ...c, settings: { ...c.settings, model: 'gpt-5.5' } } : c,
    ),
  };
  relay.chats[second.id] = relay.revision;
  first.title = 'Edited here';
  local.changes++;
  marks.mark(first.id);
  // The reply in Second ends while that poll's patch is on its way.
  const original = native.invoke.getMockImplementation()!;
  native.invoke.mockImplementation(async (command, args) => {
    if (command === 'relay_request' && args.path === 'v1/state/patch') {
      native.invoke.mockImplementation(original);
      const reply = workspace.conversations.find((c) => c.id === second.id)!.messages.at(-1)!;
      reply.status = 'complete';
      reply.blocks = [{ type: 'markdown', text: 'Working, done' }];
      local.changes++;
      marks.mark(second.id);
    }
    return original(command, args);
  });
  await polls(1);
  const here = workspace.conversations.find((c) => c.id === second.id)!;
  expect(here.settings.model).toBe('gpt-5.5');
  expect(here.messages.at(-1)).toMatchObject({ status: 'complete' });
  // The next poll publishes both changes together.
  await polls(1);
  const there = relay.workspace.conversations.find((c) => c.id === second.id)!;
  expect(there.settings.model).toBe('gpt-5.5');
  expect(there.messages.at(-1)).toMatchObject({ status: 'complete' });
  await transport.disconnectRelay();
});

it('saves unsaved changes before writing a checkpoint', async () => {
  const order: string[] = [];
  const { transport, workspace, local, marks, polls } = await incrementalRelay({
    flush: async () => {
      order.push('flush');
    },
    onCheckpoint: () => order.push('checkpoint'),
  });
  // The connection's first sync wrote one, after saving.
  expect(order).toEqual(['flush', 'checkpoint']);
  workspace.conversations[0].title = 'Renamed here';
  local.changes++;
  marks.mark(workspace.conversations[0].id);
  // Within the interval, a sync publishes without rewriting the whole checkpoint.
  await polls(1);
  expect(order).toEqual(['flush', 'checkpoint']);
  // After it, the next sync catches the checkpoint up, again after saving.
  later();
  await polls(1);
  expect(order).toEqual(['flush', 'checkpoint', 'flush', 'checkpoint']);
  await transport.disconnectRelay();
});

it('publishes a change at once after the poll under way', async () => {
  const { transport, workspace, relay, local, marks } = await incrementalRelay();
  // A poll is under way, past reading this device, when a reply ends here.
  let release = () => {};
  const held = new Promise<void>((resolve) => (release = resolve));
  const original = native.invoke.getMockImplementation()!;
  let holding = true;
  native.invoke.mockImplementation(async (command, args) => {
    if (holding && command === 'relay_request' && args.path === 'v1/notification-view') {
      holding = false;
      await held;
    }
    return original(command, args);
  });
  const underWay = transport.pollRelay();
  await vi.waitFor(() => expect(holding).toBe(false));
  const [first] = workspace.conversations;
  first.title = 'Reply ended';
  local.changes++;
  marks.mark(first.id);
  // An ordinary poll is skipped while one runs; publishing at once waits for it instead.
  expect(await transport.pollRelay()).toBeNull();
  const now = transport.pollRelayNow();
  release();
  expect(await underWay).not.toBeNull();
  expect(await now).not.toBeNull();
  expect(relay.workspace.conversations.find((c) => c.id === first.id)?.title).toBe('Reply ended');
  await transport.disconnectRelay();
});

// This page's clock, which decides when a conversation's next upload may go.
function pageClock() {
  const clock = { now: 1_000_000 };
  const spy = vi.spyOn(performance, 'now').mockImplementation(() => clock.now);
  onTestFinished(() => spy.mockRestore());
  return clock;
}

it('publishes a long conversation again when its turn comes, and at once when a reader waits', async () => {
  // A long chat went to the relay whole with every poll while its reply ran: 9.8 MB each time.
  const clock = pageClock();
  const { transport, workspace, relay, local, polls, marks } = await incrementalRelay();
  const [first, second] = workspace.conversations;
  first.messages.push({
    id: crypto.randomUUID(),
    role: 'user',
    createdAt: '2026-10-13',
    status: 'complete',
    blocks: [{ type: 'markdown', text: 'x'.repeat(4_000_000) }],
  });
  const change = (conversation: Conversation, title: string) => {
    conversation.title = title;
    local.changes++;
    marks.mark(conversation.id);
  };
  const remote = (conversation: Conversation) =>
    relay.workspace.conversations.find((c) => c.id === conversation.id)!.title;
  change(first, 'Long, first publish');
  expect((await polls(1)).state).toContain('POST v1/state/patch');
  expect(remote(first)).toBe('Long, first publish');
  // Four megabytes take their turn about eight seconds later, at half a megabyte a second.
  clock.now += 2_000;
  change(first, 'Long, too soon');
  change(second, 'Short, any time');
  expect((await polls(1)).state).toContain('POST v1/state/patch');
  expect(remote(second)).toBe('Short, any time');
  expect(remote(first)).toBe('Long, first publish');
  clock.now += 7_000;
  expect((await polls(1)).state).toContain('POST v1/state/patch');
  expect(remote(first)).toBe('Long, too soon');
  // A change someone waits for, such as a reply's end, goes out at once.
  change(first, 'Long, reply ended');
  expect(await transport.pollRelayNow()).not.toBeNull();
  expect(remote(first)).toBe('Long, reply ended');
  // A conversation another device edited too is merged with the next poll, without waiting its
  // turn: here two edits of it with no reply between them, which leave a conflict copy.
  change(first, 'Long, edited here');
  relay.revision++;
  relay.workspace = {
    ...relay.workspace,
    conversations: relay.workspace.conversations.map((c) =>
      c.id === first.id ? { ...c, archived: true } : c,
    ),
  };
  relay.chats[first.id] = relay.revision;
  const { state } = await polls(1);
  expect(state).toContain('POST v1/state/chats');
  expect(state).toContain('POST v1/state/patch');
  expect(workspace.conversations.find((c) => c.id === first.id)?.archived).toBe(true);
  expect(workspace.conversations.map((c) => c.title)).toContain(
    'Long, edited here (conflict copy)',
  );
  await transport.disconnectRelay();
});

it('publishes a running call’s elapsed time now and then, and with any other change at once', async () => {
  const clock = pageClock();
  const { transport, workspace, relay, local, polls, marks } = await incrementalRelay();
  const [first] = workspace.conversations;
  const reply = {
    id: crypto.randomUUID(),
    runId: crypto.randomUUID(),
    role: 'assistant' as const,
    createdAt: '2026-10-13',
    status: 'running' as const,
    blocks: [] as Conversation['messages'][number]['blocks'],
  };
  first.messages.push(reply);
  local.changes++;
  marks.mark(first.id);
  expect((await polls(1)).state).toContain('POST v1/state/patch');
  const tool = (elapsedMs: number, revision: number) => ({
    type: 'activity' as const,
    text: 'Run command',
    tool: {
      id: 'claude:call',
      revision,
      category: 'tool' as const,
      name: 'Run command',
      status: 'running' as const,
      facts: [],
      sources: [],
      agents: [],
      elapsedMs,
    },
  });
  const tick = (second: number) => {
    reply.blocks = [tool(second * 1000, second)];
    local.changes++;
    marks.changes.quiet(first.id, reply.id);
  };
  const remoteElapsed = () => {
    const sent = relay.workspace.conversations.find((c) => c.id === first.id)!;
    const block = sent.messages[0].blocks[0];
    return block?.type === 'activity' ? block.tool?.elapsedMs : undefined;
  };
  // The call ticks every second; the polls in between send nothing.
  for (let second = 1; second <= 6; second++) {
    clock.now += 1_000;
    tick(second);
    if (second % 2 === 0) expect((await polls(1)).state).not.toContain('POST v1/state/patch');
  }
  expect(remoteElapsed()).toBeUndefined();
  // A while later the running time goes out.
  clock.now += 10_000;
  tick(16);
  expect((await polls(1)).state).toContain('POST v1/state/patch');
  expect(remoteElapsed()).toBe(16_000);
  // Any other change goes out with the next poll, taking the running time along.
  clock.now += 1_000;
  tick(17);
  first.title = 'Call finished';
  marks.mark(first.id);
  expect((await polls(1)).state).toContain('POST v1/state/patch');
  expect(remoteElapsed()).toBe(17_000);
  await transport.disconnectRelay();
});

it('writes the checkpoint with only the conversations that changed, and whole when asked', async () => {
  const { transport, workspace, local, polls, marks, checkpoint, checkpointWrites } =
    await incrementalRelay();
  const [first, second] = workspace.conversations;
  // The first sync found every conversation as the checkpoint holds it.
  expect(checkpointWrites).toEqual([
    { value: expect.anything(), order: [first.id, second.id], upsert: [] },
  ]);
  first.title = 'Renamed here';
  local.changes++;
  marks.mark(first.id);
  later();
  expect((await polls(1)).state).toContain('save_sync_state');
  const write = checkpointWrites.at(-1)!;
  expect(write.order).toEqual([first.id, second.id]);
  expect(write.upsert?.map((c) => c.id)).toEqual([first.id]);
  expect(write.value.base.conversations).toBeUndefined();
  const held = (checkpoint() as { base: SharedWorkspace }).base.conversations;
  expect(held.map((c) => [c.id, c.title])).toEqual([
    [first.id, 'Renamed here'],
    [second.id, 'Second'],
  ]);
  // A host that cannot complete it from its file asks for everything, which follows at once.
  const original = native.invoke.getMockImplementation()!;
  let refused = 0;
  native.invoke.mockImplementation(async (command, args) => {
    if (command === 'save_sync_state' && args.order) {
      refused++;
      throw 'The whole sync checkpoint is needed to save this change.';
    }
    return original(command, args);
  });
  second.title = 'Renamed too';
  local.changes++;
  marks.mark(second.id);
  later();
  expect((await polls(1)).state).toContain('save_sync_state');
  expect(refused).toBe(1);
  expect(checkpointWrites.at(-1)).toEqual({ value: expect.anything() });
  expect(
    (checkpoint() as { base: SharedWorkspace }).base.conversations.map((c) => c.title),
  ).toEqual(['Renamed here', 'Renamed too']);
  await transport.disconnectRelay();
});

it('leaves conversations past one answer of the relay to the polls after it', async () => {
  const f = await incrementalRelay({
    answers: 1,
    saved: (base) => ({
      url: 'https://relay.example.com',
      instanceId: 'same-relay',
      base,
      revisions: { revision: 5, metaRevision: 5, chats: ids(base) },
    }),
  });
  const { transport, workspace, relay, local, marks, asked, polls, checkpoint } = f;
  expect(asked).toEqual([]);
  const [first, second] = workspace.conversations;
  // Another device renames both conversations, the second last.
  relay.revision++;
  relay.workspace = {
    ...relay.workspace,
    conversations: relay.workspace.conversations.map((c) => ({
      ...c,
      title: `${c.title} elsewhere`,
    })),
  };
  relay.chats[first.id] = relay.revision;
  relay.chats[second.id] = ++relay.revision;
  // The newest comes first, and the checkpoint says the other is not as the relay has it.
  await polls(1);
  expect(asked).toEqual([[second.id, first.id]]);
  expect(workspace.conversations.map((c) => c.title)).toEqual(['First', 'Second elsewhere']);
  expect(transport.relaySyncLeft()).toBe(1);
  expect(checkpoint()).toMatchObject({
    revisions: { revision: 0, chats: { [first.id]: 5, [second.id]: 7 } },
  });
  await polls(1);
  expect(asked).toEqual([[second.id, first.id], [first.id]]);
  expect(workspace.conversations.map((c) => c.title)).toEqual([
    'First elsewhere',
    'Second elsewhere',
  ]);
  expect(transport.relaySyncLeft()).toBe(0);
  expect(checkpoint()).toMatchObject({
    revisions: { revision: 7, chats: { [first.id]: 6, [second.id]: 7 } },
  });
  expect(await polls(1)).toEqual({ state: ['GET v1/state/revision'], reads: 0 });
  // One that changed here too comes before the newest.
  for (const { id } of [first, second]) relay.chats[id] = ++relay.revision;
  local.changes++;
  marks.mark(first.id);
  asked.length = 0;
  await polls(2);
  expect(asked).toEqual([[first.id, second.id], [second.id]]);
  await transport.disconnectRelay();
});

const ids = (shared: { conversations: { id: string }[] }, revision = 5) =>
  Object.fromEntries(shared.conversations.map((c) => [c.id, revision]));
const titles = (shared: { conversations: { title: string }[] }) =>
  shared.conversations.map((c) => c.title);
const chatNamed = (title: string): Conversation => ({
  id: crypto.randomUUID(),
  title,
  createdAt: '2026-12-07',
  updatedAt: '2026-12-07',
  settings: { provider: 'codex', model: '', reasoning: '', instructions: '' },
  messages: [],
});
/**
 * A computer that syncs for the first time: it has chats of its own, and no checkpoint. The relay
 * holds `count` conversations, each changed at a later revision than the one before.
 */
async function newComputer(
  count: number,
  options: Omit<NonNullable<Parameters<typeof incrementalRelay>[0]>, 'there'> = {},
) {
  const conversations = Array.from({ length: count }, (_, i) => chatNamed(`Chat ${i}`));
  const there = { ...emptyShared(), conversations };
  there.fleet.computers.push({ id: crypto.randomUUID(), name: 'The other computer' });
  const f = await incrementalRelay({
    saved: () => null,
    started: true,
    polled: false,
    ...options,
    there,
  });
  conversations.forEach((c, i) => (f.relay.chats[c.id] = i + 1));
  f.relay.revision = f.relay.metaRevision = count + 1;
  return { ...f, there: conversations };
}

it('takes in a workspace in parts when a computer syncs for the first time', async () => {
  const { transport, workspace, relay, asked, polls, requests, checkpoint, there } =
    await newComputer(250, { answers: 40 });
  // The settings first, with this computer's own chats.
  expect((await polls(1)).state).toEqual([
    'GET v1/state/manifest',
    'GET v1/state/meta',
    'POST v1/state/patch',
    'save_sync_state',
  ]);
  const computers = (shared: SharedWorkspace | Workspace) =>
    shared.fleet.computers.map((c) => c.name).sort();
  expect(computers(workspace)).toEqual(['QA', 'The other computer']);
  expect(computers(relay.workspace)).toEqual(['QA', 'The other computer']);
  expect(titles(workspace)).toEqual(['First', 'Second']);
  expect(titles(relay.workspace).slice(-2)).toEqual(['First', 'Second']);
  expect(transport.relaySyncLeft()).toBe(250);
  // Then the conversations, the newest first, each part saved before the next is read.
  const newest = there.map((c) => c.id).reverse();
  const all: string[] = [];
  for (let read = 0; read < 250;) {
    const { state } = await polls(1);
    expect(state).toEqual(['GET v1/state/manifest', 'POST v1/state/chats', 'save_sync_state']);
    expect(asked.at(-1)).toEqual(newest.slice(read, read + 100));
    read = Math.min(read + 40, 250);
    expect(transport.relaySyncLeft()).toBe(250 - read);
    expect(workspace.conversations).toHaveLength(2 + read);
    const saved = checkpoint() as any;
    expect(saved.base.conversations).toHaveLength(2 + read);
    expect(saved.revisions.revision).toBe(read < 250 ? 0 : relay.revision);
    expect(Object.keys(saved.revisions.chats)).toHaveLength(2 + read);
    all.push(...requests);
  }
  expect(asked).toHaveLength(7);
  // Every conversation once, as the relay has it, which lost none.
  const byId = (a: Conversation, b: Conversation) => (a.id < b.id ? -1 : 1);
  expect([...workspace.conversations].sort(byId)).toEqual(
    [...relay.workspace.conversations].sort(byId),
  );
  expect(relay.workspace.conversations).toHaveLength(252);
  // Never all of it at once.
  expect(all.filter((r) => /v1\/state$/.test(r))).toEqual([]);
  expect(await polls(2)).toEqual({ state: Array(2).fill('GET v1/state/revision'), reads: 0 });
  await transport.disconnectRelay();
});

it('goes on with a first sync that was cut short where it stopped', async () => {
  const { transport, workspace, relay, asked, polls, there } = await newComputer(5, { answers: 2 });
  await polls(1);
  expect(transport.relaySyncLeft()).toBe(3);
  // The app ends, and starts again with what it saved.
  await transport.disconnectRelay();
  expect(await transport.resumeRelay()).toBe(true);
  expect(transport.relaySyncLeft()).toBe(0);
  asked.length = 0;
  await polls(1);
  expect(asked).toEqual([[there[2].id, there[1].id, there[0].id]]);
  expect(transport.relaySyncLeft()).toBe(1);
  // One that a device removed meanwhile is no longer waited for.
  relay.workspace = {
    ...relay.workspace,
    conversations: relay.workspace.conversations.filter((c) => c.id !== there[0].id),
  };
  delete relay.chats[there[0].id];
  relay.revision++;
  await polls(1);
  expect(transport.relaySyncLeft()).toBe(0);
  expect(titles(workspace).sort()).toEqual([
    'Chat 1',
    'Chat 2',
    'Chat 3',
    'Chat 4',
    'First',
    'Second',
  ]);
  expect(titles(relay.workspace).sort()).toEqual(titles(workspace).sort());
  expect(await polls(1)).toEqual({ state: ['GET v1/state/revision'], reads: 0 });
  await transport.disconnectRelay();
});

it('reads every conversation though some move on again and again', async () => {
  const { transport, workspace, relay, polls, there } = await newComputer(6, { answers: 2 });
  // Replies run in the two newest on another computer.
  const move = (n: number) => {
    relay.workspace = {
      ...relay.workspace,
      conversations: relay.workspace.conversations.map((c) =>
        there.slice(4).some(({ id }) => id === c.id) ? { ...c, title: `Moved ${n}` } : c,
      ),
    };
    for (const { id } of there.slice(4)) relay.chats[id] = ++relay.revision;
  };
  for (let n = 1; n <= 3; n++) {
    await polls(1);
    move(n);
  }
  expect(titles(workspace).sort()).toEqual([
    'Chat 0',
    'Chat 1',
    'Chat 2',
    'Chat 3',
    'Chat 4',
    'Chat 5',
    'First',
    'Second',
  ]);
  await polls(1);
  expect(titles(workspace).filter((title) => title === 'Moved 3')).toHaveLength(2);
  expect(transport.relaySyncLeft()).toBe(0);
  await transport.disconnectRelay();
});

it('sends what changed here with every part of a first sync, though another device writes', async () => {
  const { transport, workspace, relay, local, polls, marks, there } = await newComputer(8, {
    answers: 2,
  });
  // This computer's settings and own chats go out with the first part.
  await polls(1);
  expect(titles(relay.workspace).slice(-2)).toEqual(['First', 'Second']);
  expect(transport.relaySyncLeft()).toBe(6);
  const original = native.invoke.getMockImplementation()!;
  native.invoke.mockImplementation(async (command, args) => {
    const answer = await original(command, args);
    // Another device writes to a chat yet to come while each part is on its way, so the relay
    // refuses what is sent after it.
    if (command === 'relay_request' && args.path === 'v1/state/chats') {
      const conversations = relay.workspace.conversations.map((c) =>
        c.id === there[0].id ? { ...c, title: `Step ${relay.revision}` } : c,
      );
      relay.workspace = { ...relay.workspace, conversations };
      relay.chats[there[0].id] = ++relay.revision;
    }
    return answer;
  });
  // A chat renamed here and one deleted here, which nothing but its absence tells.
  const [renamed, deleted] = [there[7].id, there[6].id];
  workspace.conversations = workspace.conversations
    .filter((c) => c.id !== deleted)
    .map((c) => (c.id === renamed ? { ...c, title: 'Renamed here' } : c));
  local.changes++;
  marks.mark(renamed);
  expect((await polls(1)).state).toEqual([
    'GET v1/state/manifest',
    'POST v1/state/chats',
    'POST v1/state/patch',
    'POST v1/state/patch',
    'save_sync_state',
  ]);
  expect(titles(relay.workspace)).toContain('Renamed here');
  expect(relay.workspace.conversations.map((c) => c.id)).not.toContain(deleted);
  for (let n = 0; n < 6 && transport.relaySyncLeft(); n++) await polls(1);
  native.invoke.mockImplementation(original);
  await polls(1);
  // The last of what the other device wrote is here, and nothing was lost or doubled.
  expect(titles(workspace).sort()).toEqual(titles(relay.workspace).sort());
  expect(workspace.conversations).toHaveLength(9);
  expect(await polls(1)).toEqual({ state: ['GET v1/state/revision'], reads: 0 });
  await transport.disconnectRelay();
});

it('keeps what it reads while other devices keep it from sending', async () => {
  const { transport, workspace, relay, local, polls, marks } = await newComputer(6, {
    answers: 2,
  });
  const original = native.invoke.getMockImplementation()!;
  native.invoke.mockImplementation(async (command, args) => {
    // Another device writes just before each of this one's patches.
    if (command === 'relay_request' && args.path === 'v1/state/patch') relay.revision++;
    return original(command, args);
  });
  for (const read of [2, 4]) {
    expect((await polls(1)).state).toContain('POST v1/state/patch');
    expect(workspace.conversations).toHaveLength(2 + read);
    expect(transport.relaySyncLeft()).toBe(6 - read);
  }
  expect(workspace.fleet.computers.map((c) => c.name)).toContain('The other computer');
  // The relay has nothing of this computer yet, and lost nothing.
  expect(titles(relay.workspace)).toEqual([0, 1, 2, 3, 4, 5].map((i) => `Chat ${i}`));
  // The other device renames its computer, and this one a conversation that it read.
  relay.workspace.fleet.computers[0].name = 'Renamed there';
  relay.metaRevision = ++relay.revision;
  const here = workspace.conversations.find((c) => c.title === 'Chat 5')!;
  workspace.conversations = workspace.conversations.map((c) =>
    c === here ? { ...c, title: 'Renamed here' } : c,
  );
  local.changes++;
  marks.mark(here.id);
  await polls(1);
  expect(transport.relaySyncLeft()).toBe(0);
  native.invoke.mockImplementation(original);
  await polls(1);
  expect(titles(relay.workspace).sort()).toEqual(titles(workspace).sort());
  expect(titles(workspace).sort()).toEqual([
    'Chat 0',
    'Chat 1',
    'Chat 2',
    'Chat 3',
    'Chat 4',
    'First',
    'Renamed here',
    'Second',
  ]);
  for (const shared of [workspace, relay.workspace])
    expect(shared.fleet.computers.map((c) => c.name).sort()).toEqual(['QA', 'Renamed there']);
  expect(await polls(1)).toEqual({ state: ['GET v1/state/revision'], reads: 0 });
  await transport.disconnectRelay();
});

it('never has the relay remove a conversation that it names and does not send', async () => {
  const { transport, workspace, relay, polls } = await newComputer(3);
  const lost = crypto.randomUUID();
  relay.chats[lost] = 2;
  await polls(1);
  expect(transport.relaySyncLeft()).toBe(0);
  expect(workspace.conversations).toHaveLength(5);
  expect(relay.chats[lost]).toBe(2);
  expect(await polls(2)).toEqual({ state: Array(2).fill('GET v1/state/revision'), reads: 0 });
  // Neither after a start.
  await transport.disconnectRelay();
  expect(await transport.resumeRelay()).toBe(true);
  await polls(2);
  expect(relay.chats[lost]).toBe(2);
  await transport.disconnectRelay();
});

it('sends the conversations of a computer in parts to a relay that holds none', async () => {
  // The checkpoint goes to the app in one call, whatever its size.
  parts.budget = Number.MAX_SAFE_INTEGER;
  const large = (title: string): Conversation => ({
    ...chatNamed(title),
    messages: [
      {
        id: crypto.randomUUID(),
        role: 'user',
        createdAt: '2026-12-07',
        status: 'complete',
        blocks: [{ type: 'markdown', text: title.repeat(25_000_000) }],
      },
    ],
  });
  const { transport, workspace, relay, polls } = await newComputer(0, {
    prepare: (workspace) =>
      workspace.conversations.unshift(large('A'), large('B'), large('C'), large('D')),
  });
  // About what one upload carries, and then the rest.
  await polls(1);
  expect(titles(relay.workspace)).toEqual(['A', 'B']);
  expect(transport.relaySyncLeft()).toBe(4);
  await polls(1);
  expect(titles(relay.workspace)).toEqual(['A', 'B', 'C', 'D']);
  expect(transport.relaySyncLeft()).toBe(2);
  await polls(1);
  expect(transport.relaySyncLeft()).toBe(0);
  expect(relay.workspace.conversations).toEqual(workspace.conversations);
  await transport.disconnectRelay();
});

it('sends other conversations while large ones wait for their images', async () => {
  parts.budget = Number.MAX_SAFE_INTEGER;
  const large = (title: string): Conversation => ({
    ...chatNamed(title),
    messages: [
      {
        ...imageMessage('c'.repeat(64)),
        blocks: [{ type: 'markdown', text: title.repeat(25_000_000) }],
      },
    ],
  });
  const { transport, relay, polls } = await newComputer(0, {
    images: true,
    // The relay lacks every image, and this computer cannot give it one.
    upload: (hashes) => hashes,
    prepare: (workspace) => workspace.conversations.unshift(large('A'), large('B')),
  });
  await polls(2);
  expect(titles(relay.workspace)).toEqual(['First', 'Second']);
  expect(transport.relaySyncLeft()).toBe(0);
  expect(transport.relaySyncNotice()).toContain('“A”, “B” name images');
  await transport.disconnectRelay();
});

it('compares all that it holds with a relay it has no checkpoint of', async () => {
  const { transport, workspace, relay, polls } = await incrementalRelay();
  await transport.disconnectRelay();
  // The relay lost what it held, and this computer what it knew of that.
  relay.workspace = { ...relay.workspace, conversations: [] };
  relay.chats = {};
  const original = native.invoke.getMockImplementation()!;
  native.invoke.mockImplementation(async (command, args) =>
    command === 'open_sync_state' ? { whole: null } : original(command, args),
  );
  expect(await transport.resumeRelay()).toBe(true);
  await polls(1);
  expect(titles(relay.workspace)).toEqual(['First', 'Second']);
  expect(titles(workspace)).toEqual(['First', 'Second']);
  await transport.disconnectRelay();
});

it('takes the computers and accounts of the relay without its conversations', async () => {
  const { transport, workspace, relay, requests } = await incrementalRelay();
  const computers = [...workspace.fleet.computers, { id: crypto.randomUUID(), name: 'There' }];
  relay.workspace = { ...relay.workspace, fleet: { ...workspace.fleet, computers } };
  requests.length = 0;
  await transport.resolveRelaySettings();
  expect(requests).toEqual(['GET v1/state/meta']);
  expect(workspace.fleet.computers).toEqual(computers);
  expect(titles(workspace)).toEqual(['First', 'Second']);
  await transport.disconnectRelay();
});

it('sends a conversation larger than one upload in an upload of its own, beside the others', async () => {
  const { transport, workspace, relay, local, polls, marks } = await incrementalRelay();
  const [first, second] = workspace.conversations;
  // Past what one upload carries, as a conversation holding a long transcript can be.
  const large = { type: 'markdown' as const, text: 'x'.repeat(49_000_000) };
  first.messages.push({
    id: crypto.randomUUID(),
    role: 'user',
    createdAt: '2026-09-27',
    status: 'complete',
    blocks: [large],
  });
  second.title = 'Renamed here';
  local.changes++;
  marks.mark(first.id);
  marks.mark(second.id);
  // Each goes out in an upload of its own, and nothing is left out.
  await polls(1);
  expect(transport.relaySyncLeft()).toBe(1);
  const { state } = await polls(1);
  expect(state.filter((r) => r === 'POST v1/state/patch')).toHaveLength(1);
  expect(transport.relaySyncLeft()).toBe(0);
  expect(relay.workspace.conversations.find((c) => c.id === second.id)?.title).toBe('Renamed here');
  const sent = relay.workspace.conversations.find((c) => c.id === first.id)!;
  expect(sent.messages.map((m) => m.blocks)).toEqual([[large]]);
  expect(transport.relaySyncNotice()).toBe('');
  // The relay holds what this device wrote, so an edit there merges with it, with no copy.
  relay.revision++;
  relay.workspace = {
    ...relay.workspace,
    conversations: relay.workspace.conversations.map((c) =>
      c.id === first.id ? { ...c, title: 'Renamed elsewhere' } : c,
    ),
  };
  relay.chats[first.id] = relay.revision;
  await polls(1);
  const here = workspace.conversations.find((c) => c.id === first.id)!;
  expect(here.title).toBe('Renamed elsewhere');
  expect(here.messages.map((m) => m.blocks)).toEqual([[large]]);
  expect(workspace.conversations.map((c) => c.title)).toEqual([
    'Renamed elsewhere',
    'Renamed here',
  ]);
  await transport.disconnectRelay();
});

it('asks for the manifest when a checkpoint names none of its conversations', async () => {
  // A checkpoint an earlier release wrote after a whole sync that reported no revisions. The
  // relay is still at its revision, but trusting its empty list would take every conversation
  // for one the relay no longer has.
  const { transport, workspace, relay, requests, polls } = await incrementalRelay({
    started: true,
    saved: (base) => ({
      url: 'https://relay.example.com',
      instanceId: 'same-relay',
      base,
      revisions: { revision: 5, chats: {}, metaRevision: 0 },
    }),
  });
  expect(workspace.conversations.map((c) => c.title)).toEqual(['First', 'Second']);
  expect(relay.workspace.conversations).toHaveLength(2);
  // The first poll asked for the manifest and learned the relay's own revisions.
  expect(requests).toContain('GET v1/state/manifest');
  expect(await polls(1)).toEqual({ state: ['GET v1/state/revision'], reads: 0 });
  await transport.disconnectRelay();
});

it('deletion waits for the remote response to stop and merges its final checkpoint', async () => {
  const connection = crypto.randomUUID(),
    runId = crypto.randomUUID();
  const transport = await fixture(connection);
  await transport.resumeRelay();
  const original = native.invoke.getMockImplementation()!;
  const order: string[] = [];
  let reads = 0;
  native.invoke.mockImplementation(async (command, args) => {
    if (command === 'relay_request') {
      if (args.path === `v1/jobs/${runId}/cancel`) {
        order.push('cancel');
        return { status: 200, body: {} };
      }
      if (args.path === `v1/jobs/${runId}`) {
        const status = ++reads === 1 ? 'running' : 'cancelled';
        order.push(status);
        return { status: 200, body: { status } };
      }
      if (args.path === 'v1/state') order.push('checkpoint');
    }
    return original(command, args);
  });
  await transport.cancelRun(runId, connection, true);
  expect(order).toEqual(['cancel', 'running', 'cancelled', 'checkpoint']);
  expect(native.invoke.mock.calls.some(([command]) => command === 'cancel_run')).toBe(false);
});

it('a remote cancellation error never falls back to stopping a local run', async () => {
  const connection = crypto.randomUUID();
  const transport = await fixture(connection);
  await transport.resumeRelay();
  native.invoke.mockResolvedValueOnce({ status: 503, body: { error: 'Host unavailable' } });
  await expect(transport.cancelRun(crypto.randomUUID(), connection, true)).rejects.toThrow();
  expect(native.invoke.mock.calls.some(([command]) => command === 'cancel_run')).toBe(false);
});

it('leaves an unpaired desktop local and retries a temporary startup outage', async () => {
  const transport = await fixture();
  native.invoke.mockResolvedValueOnce(null);
  expect(await transport.resumeRelay()).toBe(false);
  native.invoke.mockRejectedValueOnce('Cannot connect to the relay');
  await expect(transport.resumeRelay()).rejects.toBe('Cannot connect to the relay');
  expect(await transport.resumeRelay()).toBe(true);
});

it('does not silently merge a replaced relay during automatic restoration', async () => {
  const transport = await fixture();
  native.invoke
    .mockResolvedValueOnce('https://relay.example.com/')
    .mockResolvedValueOnce({ status: 200, body: { instanceId: 'replacement' } });
  await expect(transport.resumeRelay()).rejects.toThrow('Relay data was replaced');
  expect(await transport.pollRelay()).toBeNull();
  expect(native.invoke.mock.calls.some(([, args]) => args?.method === 'PUT')).toBe(false);
});

it('an explicit disconnect wins over a late restoration', async () => {
  const transport = await fixture();
  let finish!: (value: string) => void;
  native.invoke.mockImplementationOnce(
    () =>
      new Promise<string>((resolve) => {
        finish = resolve;
      }),
  );
  const pending = transport.resumeRelay();
  await transport.disconnectRelay();
  finish('https://relay.example.com/');
  expect(await pending).toBe(false);
  expect(await transport.pollRelay()).toBeNull();
  expect(native.invoke).toHaveBeenCalledWith('relay_disconnect');
});

it('failed forgetting keeps the existing connection available for a retry', async () => {
  const transport = await fixture();
  await transport.resumeRelay();
  native.invoke.mockRejectedValueOnce('Cannot remove saved pairing');
  await expect(transport.disconnectRelay()).rejects.toBe('Cannot remove saved pairing');
  expect(await transport.pollRelay()).toEqual([]);
});

it('hides administration for older relays without hiding mutation errors', async () => {
  const transport = await fixture();
  await transport.resumeRelay();
  native.invoke.mockResolvedValueOnce({ status: 404, body: { error: 'Not found' } });
  expect(await transport.readWorkspaceAdministration()).toBeNull();
  native.invoke.mockResolvedValueOnce({
    status: 404,
    body: { error: 'Workspace not found', code: 'workspace_not_found' },
  });
  await expect(transport.updateManagedWorkspace('missing', 'Name', 'member')).rejects.toMatchObject(
    { status: 404, code: 'workspace_not_found' },
  );
});

it('uses typed private administration requests without persisting newly issued keys', async () => {
  const transport = await fixture();
  await transport.resumeRelay();
  const workspace = {
    id: crypto.randomUUID(),
    name: 'Member workspace',
    role: 'member' as const,
    enabled: true,
    createdAt: Date.now(),
  };
  native.invoke.mockResolvedValueOnce({
    status: 201,
    body: { workspace, token: 'synthetic-issued-private-workspace-key' },
  });
  const result = await transport.createManagedWorkspace(workspace.name, workspace.role);
  expect(result?.workspace).toEqual(workspace);
  expect(result?.token).toBe('synthetic-issued-private-workspace-key');
  expect(native.invoke).toHaveBeenLastCalledWith('relay_request', {
    method: 'POST',
    path: 'v1/workspace-admin/workspaces',
    body: { name: workspace.name, role: 'member' },
  });
  expect(
    native.invoke.mock.calls.some(([command]) =>
      ['change_workspace', 'save_sync_state'].includes(command),
    ),
  ).toBe(false);
  native.invoke.mockResolvedValueOnce({
    status: 403,
    body: { error: 'An administrator role is required.', code: 'admin_required' },
  });
  await expect(transport.disableManagedWorkspace(workspace.id)).rejects.toMatchObject({
    status: 403,
    code: 'admin_required',
  });
});

it('discards a late native administration key after the connection changes', async () => {
  const transport = await fixture();
  const connectionChanges: boolean[] = [];
  const stopWatching = transport.watchRelayConnection((ready) => connectionChanges.push(ready));
  await transport.resumeRelay();
  let finish!: (response: unknown) => void;
  native.invoke.mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        finish = resolve;
      }),
  );
  const pending = transport.rotateManagedWorkspaceKey(crypto.randomUUID());
  const rejected = expect(pending).rejects.toMatchObject({
    message: 'The private workspace connection changed.',
    status: 401,
  });
  await transport.disconnectRelay();
  finish({ status: 200, body: { token: 'synthetic-secret-must-not-reach-the-old-view' } });
  await rejected;
  expect(transport.relayConnectionGeneration()).toBeNull();
  await expect(transport.readWorkspaceAdministration()).rejects.toMatchObject({ status: 401 });
  expect(connectionChanges).toEqual([true, false]);
  stopWatching();
  await transport.resumeRelay();
  expect(connectionChanges).toEqual([true, false]);
});

it('reads its checkpoint a few conversations at a time where the app hands it over opened', async () => {
  const { transport, workspace, local, polls, marks, checkpoint } = await incrementalRelay();
  const [first, second] = workspace.conversations;
  first.title = 'Renamed here';
  local.changes++;
  marks.mark(first.id);
  later();
  expect((await polls(1)).state).toContain('save_sync_state');
  await transport.disconnectRelay();
  // The app opens the file: everything but the conversations, then those a list at a time.
  parts.budget = 1;
  const original = native.invoke.getMockImplementation()!;
  const reads: string[][] = [];
  const closed: number[] = [];
  native.invoke.mockImplementation(async (command, args) => {
    const { base, ...rest } = checkpoint() as { base: SharedWorkspace };
    const { conversations, ...meta } = base;
    if (command === 'open_sync_state')
      return {
        parts: {
          rest: { ...rest, base: meta },
          chats: conversations.map((c) => [c.id, JSON.stringify(c).length]),
          read: 7,
        },
      };
    if (command === 'read_sync_state_chats') {
      expect(args.read).toBe(7);
      reads.push(args.ids);
      const list = args.ids.map((id: string) => conversations.find((c) => c.id === id));
      return new TextEncoder().encode(JSON.stringify(list));
    }
    if (command === 'close_sync_state') return void closed.push(args.read);
    if (command === 'load_sync_state') throw new Error('The checkpoint was read whole.');
    return original(command, args);
  });
  expect(await transport.resumeRelay()).toBe(true);
  expect(reads).toEqual([[first.id], [second.id]]);
  await vi.waitFor(() => expect(closed).toEqual([7]));
  // It resumes from that baseline: nothing to download, nothing to send.
  expect((await polls(1)).state).toEqual(['GET v1/state/revision']);
  await transport.disconnectRelay();
  // A checkpoint of another relay is read no further than its head.
  reads.length = 0;
  const other = native.invoke.getMockImplementation()!;
  native.invoke.mockImplementation(async (command, args) => {
    const answer = await other(command, args);
    return command === 'open_sync_state'
      ? { parts: { ...answer.parts, rest: { ...answer.parts.rest, url: 'https://other.example' } } }
      : answer;
  });
  expect(await transport.resumeRelay()).toBe(true);
  expect(reads).toEqual([]);
  expect(closed).toEqual([7, 7]);
  await transport.disconnectRelay();
});

it('sends a checkpoint’s conversations ahead of the write that names them, once one call cannot carry them', async () => {
  const { transport, workspace, local, polls, marks, checkpoint } = await incrementalRelay();
  const [first, second] = workspace.conversations;
  parts.budget = 1;
  // The app's side: what a write sent ahead joins what its last call carries.
  const original = native.invoke.getMockImplementation()!;
  const ahead: { save: string; upsert: Conversation[] }[] = [];
  const writes: { order?: string[]; upsert?: Conversation[]; staged?: string; value: any }[] = [];
  let refuse = 0;
  native.invoke.mockImplementation(async (command, args) => {
    if (command === 'stage_sync_state_chats') return void ahead.push(args);
    if (command !== 'save_sync_state') return original(command, args);
    writes.push(args);
    if (refuse-- > 0) throw 'The whole sync checkpoint is needed to save this change.';
    const sent = ahead.filter((a) => a.save === args.staged).flatMap((a) => a.upsert);
    return original(command, { ...args, upsert: [...sent, ...(args.upsert ?? [])] });
  });
  const titles = () =>
    (checkpoint() as { base: SharedWorkspace }).base.conversations.map((c) => c.title);
  // One conversation changed: one call carries it, as before.
  first.title = 'Renamed here';
  local.changes++;
  marks.mark(first.id);
  later();
  expect((await polls(1)).state).toContain('save_sync_state');
  expect(ahead).toEqual([]);
  expect(writes.at(-1)!.upsert?.map((c) => c.id)).toEqual([first.id]);
  // Both changed: each goes ahead in a call of its own, under the name the write then gives.
  first.title = 'Renamed again';
  second.title = 'Renamed too';
  local.changes++;
  marks.mark(first.id);
  marks.mark(second.id);
  later();
  expect((await polls(1)).state).toContain('save_sync_state');
  expect(ahead.map((a) => a.upsert.map((c) => c.id))).toEqual([[first.id], [second.id]]);
  expect(writes.at(-1)).toMatchObject({
    order: [first.id, second.id],
    upsert: [],
    staged: ahead[0].save,
  });
  expect(ahead[1].save).toBe(ahead[0].save);
  expect(writes.at(-1)!.value.base.conversations).toBeUndefined();
  expect(titles()).toEqual(['Renamed again', 'Renamed too']);
  // An app that cannot complete a write from its file gets everything, the same way.
  ahead.length = 0;
  refuse = 1;
  second.title = 'Renamed once more';
  local.changes++;
  marks.mark(second.id);
  later();
  expect((await polls(1)).state).toContain('save_sync_state');
  expect(ahead.map((a) => a.upsert.map((c) => c.id))).toEqual([[first.id], [second.id]]);
  expect(writes.at(-1)!.staged).toBe(ahead[0].save);
  expect(titles()).toEqual(['Renamed again', 'Renamed once more']);
  await transport.disconnectRelay();
});

it('writes the checkpoint for the conversations a poll changed, not every one it looked at', async () => {
  // A window that has just started looks at every conversation with its first poll.
  const { transport, workspace, local, polls, marks, checkpointWrites } = await incrementalRelay({
    saved: (base) => ({
      url: 'https://relay.example.com',
      instanceId: 'same-relay',
      base,
      revisions: {
        revision: 5,
        metaRevision: 5,
        chats: Object.fromEntries(base.conversations.map((c) => [c.id, 5])),
      },
    }),
    started: true,
    prepare: (workspace) => {
      workspace.conversations[1].title = 'Renamed before the start';
    },
  });
  const [first, second] = workspace.conversations;
  const write = checkpointWrites.at(-1)!;
  expect(write.order).toEqual([first.id, second.id]);
  expect(write.upsert?.map((c) => c.id)).toEqual([second.id]);
  // And nothing at all once nothing moved.
  local.changes++;
  marks.mark(first.id);
  later();
  expect((await polls(1)).state).not.toContain('save_sync_state');
  await transport.disconnectRelay();
});
