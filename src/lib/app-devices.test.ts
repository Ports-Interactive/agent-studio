import { beforeEach, expect, it, vi } from 'vitest';
import { initialWorkspace } from './domain';
import { sharedChatSchema, sharedMeta, sharedWorkspace } from './sync';
import { modelViewsRenderer } from './tool-output';

// A window whose app tells the other devices that this computer is online and does what they ask of
// it (src-tauri/core/src/devices.rs): the window sends no heartbeat and takes no work.
const native = vi.hoisted(() => ({
  invoke: vi.fn(),
  listeners: new Map<string, (event: { payload: unknown }) => void>(),
}));
vi.mock('@tauri-apps/api/core', () => ({
  // The page names each call in its options (window-answers.ts); these tests compare the rest.
  invoke: (command: string, args?: unknown) =>
    args === undefined ? native.invoke(command) : native.invoke(command, args),
  isTauri: () => true,
  Channel: class {},
}));
vi.mock('@tauri-apps/api/event', () => ({
  listen: async (name: string, handler: (event: { payload: unknown }) => void) => {
    native.listeners.set(name, handler);
    return () => native.listeners.delete(name);
  },
}));

beforeEach(() => {
  vi.resetModules();
  vi.unstubAllGlobals();
  native.invoke.mockReset();
  native.listeners.clear();
});

const now = () => Math.floor(Date.now() / 1000);

/** A window of a paired computer, whose app syncs the chats unless `syncs` says otherwise. */
async function paired({ syncs = true } = {}) {
  const transport = await import('./transport');
  const workspace = initialWorkspace();
  const ids = () => crypto.randomUUID();
  const [here, there, account] = [ids(), ids(), ids()];
  const computers = { [here]: ids(), [there]: ids() };
  for (const [id, computerId] of Object.entries(computers)) {
    workspace.fleet.computers.push({ id: computerId, name: 'QA' });
    workspace.fleet.environments.push({ id, computerId, name: 'QA', platform: 'windows' });
  }
  workspace.fleet.accounts.push({
    id: account,
    provider: 'codex',
    name: 'Codex',
    purpose: 'personal',
  });
  const remote = ids();
  workspace.fleet.connections.push({
    id: remote,
    accountId: account,
    environmentId: there,
    profile: 'existing',
  });
  const monitoring: string[] = [];
  const awaiting: string[] = [];
  transport.configureRuntime({
    installation: { id: here, computerId: computers[here], name: 'QA', platform: 'windows' },
    workspace: () => workspace,
    shared: () => sharedWorkspace(workspace),
    chat: (id) => {
      const conversation = workspace.conversations.find((c) => c.id === id);
      return conversation && sharedChatSchema.parse(conversation);
    },
    chatIds: () => workspace.conversations.map((c) => c.id),
    meta: () => sharedMeta(workspace),
    takeUnsynced: () => ({ chats: new Set(), meta: false }),
    restoreUnsynced: () => {},
    applyChats: async () => {},
    fleet: () => workspace.fleet,
    statuses: () => ({}),
    localRuns: () => [],
    monitoring: () => [...monitoring, ...awaiting],
    awaiting: () => awaiting,
    apply: async () => {},
    checkpointRun: async () => {},
  });
  const calls: string[] = [];
  // How the relay knows the other computer, and what the app does for other devices.
  const peer = { environmentId: there, seenAt: 1, online: true, connections: [], running: [] };
  const said: string[][] = [];
  const app = {
    heard: { peers: [peer as Record<string, unknown>], work: [] as unknown[] },
    working: [] as unknown[],
    failing: false,
  };
  native.invoke.mockImplementation(async (command, args) => {
    calls.push(command === 'relay_request' ? `${args.method} ${args.path}` : command);
    if (command === 'app_answers_devices') return true;
    if (command === 'app_syncs_chats') return syncs;
    if (command === 'relay_resume') return 'https://relay.example.com/';
    if (command === 'relay_sync')
      return { left: 0, notice: '', changed: [], removed: [], meta: false, whole: false };
    if (command === 'relay_devices') {
      said.push([...args.awaiting]);
      if (app.failing) throw 'Relay connection lost.';
      return app.heard;
    }
    if (command === 'work_for_devices') return app.working;
    if (command !== 'relay_request') return null;
    if (args.path === 'v1/state')
      return {
        status: 200,
        body: { instanceId: 'same-relay', workspace: sharedWorkspace(workspace), revision: 0 },
      };
    if (args.path === 'v1/state/revision')
      return { status: 200, body: { instanceId: 'same-relay', revision: 1 } };
    return { status: args.path === 'v1/state/manifest' ? 404 : 200, body: [] };
  });
  expect(await transport.askAnswersDevices()).toBe(true);
  expect(await transport.resumeRelay()).toBe(true);
  calls.length = 0;
  return { transport, calls, app, said, monitoring, awaiting, remote, there };
}

it('hears of the other devices from its app after each sync, and tells the relay nothing', async () => {
  const { transport, calls, app, said, monitoring, awaiting } = await paired();
  expect(await transport.pollRelay()).toEqual(app.heard.peers);
  expect(calls.filter((call) => !call.includes('notification-view'))).toEqual([
    'relay_sync',
    'relay_devices',
  ]);
  // Nor when a chat's Monitors change, which its app knows.
  calls.length = 0;
  monitoring.push(crypto.randomUUID());
  transport.noteMonitoredChats();
  await Promise.resolve();
  expect(calls).toEqual([]);
  // It hears at once which chats wait for chats their agents started, which only the window knows.
  const starter = crypto.randomUUID();
  awaiting.push(starter);
  transport.noteMonitoredChats();
  transport.noteMonitoredChats();
  await vi.waitFor(() => expect(said).toEqual([[], [starter]]));
  expect(calls).toEqual(['relay_devices']);
  await transport.pollRelay();
  expect(said.at(-1)).toEqual([starter]);
  app.failing = true;
  await expect(transport.pollRelay()).rejects.toBe('Relay connection lost.');
  expect(calls.filter((call) => /heartbeat|jobs/.test(call))).toEqual([]);
});

it('takes the live readings of the other computers’ accounts from what its app heard', async () => {
  const { transport, app, remote } = await paired();
  const read: string[] = [];
  transport.watchAccountUpdates((update) => read.push(update.connectionId));
  const snapshot = {
    provider: 'codex',
    checkedAt: now(),
    windows: [],
    credits: null,
    context: null,
    detail: '',
  };
  app.heard.peers[0].accountUpdates = [
    {
      connectionId: remote,
      epoch: crypto.randomUUID(),
      revision: 1,
      accountChanged: 0,
      authMode: null,
      planType: null,
      creditsCheckedAt: null,
      limitStatus: null,
      snapshot,
    },
  ];
  await transport.pollRelay();
  expect(read).toEqual([remote]);
});

it('knows the chats its app runs for others, and leaves no relay while they go on', async () => {
  const { transport, calls, app } = await paired();
  expect(transport.workingForOthers()).toBe(false);
  const reply = {
    id: crypto.randomUUID(),
    method: 'run',
    conversationId: crypto.randomUUID(),
    holds: true,
  };
  const read = { id: crypto.randomUUID(), method: 'toolOutput', holds: false };
  app.heard.work = [reply, read];
  await transport.pollRelay();
  expect(transport.workingForOthers()).toBe(true);
  expect(transport.chatsRunningForOthers()).toEqual([reply.conversationId]);
  // Asked for again as it is about to leave: a reply may have begun since.
  app.working = [reply];
  await expect(transport.disconnectRelay()).rejects.toThrow('Stop remote responses');
  expect(calls).not.toContain('relay_disconnect');
  expect(transport.relayConnectionGeneration()).not.toBeNull();
  app.working = [read];
  await transport.disconnectRelay();
  expect(calls).toContain('relay_disconnect');
  expect(transport.workingForOthers()).toBe(false);
});

it('answers the other devices itself where its app does not sync with the relay', async () => {
  const { transport, calls } = await paired({ syncs: false });
  await transport.pollRelay();
  expect(calls).toContain('POST v1/heartbeat');
  expect(calls).toContain('GET v1/jobs');
  expect(calls).not.toContain('relay_devices');
});

it('draws a model for another device when its app asks, and shows the sources one changed', async () => {
  const { transport } = await paired();
  const dispatched: string[] = [];
  vi.stubGlobal('window', { dispatchEvent: (event: Event) => dispatched.push(event.type) });
  const stop = transport.watchDeviceWork();
  await vi.waitFor(() => expect(native.listeners.has('studio-sources')).toBe(true));
  const view = { mediaType: 'image/webp', data: 'UklGRg==', bytes: 4, width: 16, height: 16 };
  const answers: unknown[] = [];
  let kept: unknown = {
    format: 'glb',
    bytes: 4,
    renderer: modelViewsRenderer,
    views: Array(8).fill(view),
  };
  native.invoke.mockImplementation(async (command, args) => {
    if (command === 'answer_drawing') answers.push(args);
    if (command === 'read_tool_output_model_views') {
      if (!kept) throw 'This result is no longer kept.';
      return kept;
    }
  });
  const asked = { id: 'one', runId: crypto.randomUUID(), toolId: 'claude:figure', index: 0 };
  native.listeners.get('studio-draw-model')!({ payload: asked });
  // It says at once that it draws, so its app waits for it however long that takes.
  expect(answers).toEqual([{ id: 'one' }]);
  await vi.waitFor(() =>
    expect(answers[1]).toEqual({ id: 'one', views: { views: Array(8).fill(view) } }),
  );
  kept = undefined;
  native.listeners.get('studio-draw-model')!({ payload: { ...asked, id: 'two' } });
  await vi.waitFor(() =>
    expect(answers.at(-1)).toEqual({ id: 'two', error: 'This result is no longer kept.' }),
  );
  native.listeners.get('studio-sources')!({ payload: null });
  expect(dispatched).toEqual(['studio-skills-changed']);
  stop();
  expect([...native.listeners.keys()]).not.toContain('studio-sources');
  expect([...native.listeners.keys()]).not.toContain('studio-draw-model');
});
