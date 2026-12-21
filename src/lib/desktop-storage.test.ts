// The workspace file, read from this computer's app a few megabytes at a time
// (src/lib/saved-parts.ts), and the changes the window asks the app for, which the app saves
// (src/lib/chat-changes.ts, src-tauri/core/src/chats.rs). On 2026-11-13 a 465 MB workspace, loaded
// as one text and written back as one by the first save of every start, filled the page's memory
// and the window loaded again, in a loop.
import { beforeEach, expect, it, vi } from 'vitest';
// What `$state` compiles to: the page's workspace is one of these proxies.
import { proxy } from 'svelte/internal/client';
import type { ChatChange } from './chat-changes';
import { applyChanges, mustSendWhole } from './chat-changes-test-host';
import { liveField } from './detached';
import {
  conversationSchema,
  initialWorkspace,
  interruptedReplyError,
  type Conversation,
  type Workspace,
} from './domain';

const moved = 'The saved file changed while it was read.';
const needsWhole = 'The whole workspace is needed to save this change.';

type Call = { command: string; args: any; bytes: boolean };
const native = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({
  invoke: (command: string, args?: unknown) => native.invoke(command, args),
  isTauri: () => true,
  Channel: class {},
}));
// How much one call carries, which these tests make small.
const budget = vi.hoisted(() => ({ bytes: undefined as number | undefined }));
vi.mock('./saved-parts', async (original) => {
  const actual = await original<typeof import('./saved-parts')>();
  return {
    ...actual,
    readChats: (
      chats: [string, number][],
      read: (ids: string[]) => Promise<unknown>,
      take: (list: unknown[]) => unknown,
    ) => actual.readChats(chats, read, take, budget.bytes),
  };
});
vi.mock('./chat-changes', async (original) => {
  const actual = await original<typeof import('./chat-changes')>();
  return {
    ...actual,
    changeChunks: (changes: Iterable<ChatChange>, options?: { keep?: boolean }) =>
      actual.changeChunks(changes, { ...options, budget: budget.bytes }),
  };
});

const uuid = (kind: number, n: number) =>
  `00000000-0000-4000-${kind}000-${String(n).padStart(12, '0')}`;
const chat = (n: number, status: 'complete' | 'running' = 'complete'): Conversation =>
  conversationSchema.parse({
    id: uuid(8, n),
    title: `Chat ${n} é 😀`,
    createdAt: '2026-11-13',
    updatedAt: '2026-11-13',
    settings: { provider: 'codex', model: '', reasoning: '', instructions: '' },
    messages: [
      {
        id: uuid(9, n),
        role: 'assistant',
        blocks: [{ type: 'markdown', text: `Answer ${n} `.repeat(20) }],
        status,
        createdAt: '2026-11-13',
      },
    ],
  });
const workspaceOf = (chats: Conversation[]): Workspace => ({
  ...initialWorkspace(),
  conversations: chats,
});

/**
 * This computer's app, as far as it keeps the workspace file (src-tauri/core/src/parts.rs) and
 * applies the changes the window asks for (src-tauri/core/src/chats.rs).
 */
function app(file?: Workspace, { parts = true, answers = true } = {}) {
  const text = (c: Conversation) => JSON.stringify(c);
  const state = {
    index: undefined as Record<string, unknown> | undefined,
    order: [] as string[],
    saved: undefined as Map<string, string> | undefined,
    written: 0,
    staged: undefined as { save: string; changes: ChatChange[] } | undefined,
    calls: [] as Call[],
    // Failures to answer with, each once.
    fail: [] as { command: string; reason: string }[],
  };
  if (file) {
    const { conversations, ...index } = file;
    state.index = index;
    state.order = conversations.map((c) => c.id);
    if (parts) state.saved = new Map(conversations.map((c) => [c.id, text(c)]));
  }
  const whole = () =>
    state.index && {
      ...state.index,
      conversations: state.order.map((id) => JSON.parse(state.saved?.get(id) ?? fileText.get(id)!)),
    };
  // What the file holds, which an app that reads it whole keeps nothing of.
  const fileText = new Map((file?.conversations ?? []).map((c) => [c.id, text(c)]));
  const write = (index: Record<string, unknown>, chats: Map<string, string>, order: string[]) => {
    state.index = index;
    state.saved = new Map(order.map((id) => [id, chats.get(id)!]));
    state.order = order;
    state.written++;
  };
  native.invoke.mockImplementation(async (command: string, sent?: unknown) => {
    const bytes = sent instanceof Uint8Array;
    const args = bytes ? JSON.parse(new TextDecoder().decode(sent)) : (sent as any);
    state.calls.push({ command, args, bytes });
    const failure = state.fail.findIndex((f) => f.command === command);
    if (failure >= 0) throw state.fail.splice(failure, 1)[0].reason;
    switch (command) {
      case 'open_workspace':
        // A file of an earlier version comes whole, and an app that answers nothing is broken.
        if (!answers) return null;
        if (!parts) return { whole: whole() ?? null };
        if (!state.saved) return { whole: null };
        return {
          parts: {
            rest: state.index,
            chats: state.order.map((id) => [id, state.saved!.get(id)!.length]),
            read: state.written,
          },
        };
      case 'read_workspace_chats': {
        if (args.read !== state.written || !state.saved) throw moved;
        const list = args.ids.map((id: string) => state.saved!.get(id));
        if (list.includes(undefined)) throw moved;
        return new TextEncoder().encode(`[${list.join(',')}]`).buffer;
      }
      case 'stage_workspace_changes':
        if (state.staged?.save !== args.save) state.staged = { save: args.save, changes: [] };
        state.staged!.changes.push(...args.changes);
        return null;
      case 'change_workspace': {
        const held = state.staged;
        state.staged = undefined;
        if (args.staged !== undefined && held?.save !== args.staged) throw needsWhole;
        const changes = [...(held && args.staged !== undefined ? held.changes : []), ...args.changes];
        const saved = new Map<string, Conversation>(
          [...(state.saved ?? [])].map(([id, chat]) => [id, JSON.parse(chat)]),
        );
        const { chats, changed } = applyChanges(saved, args.order, changes);
        const texts = new Map([...chats].map(([id, chat]) => [id, text(chat)]));
        write(args.index, texts, args.order);
        // How many bytes of conversations that wrote.
        return changed.reduce((sum, id) => sum + encoder.encode(texts.get(id)!).length, 0);
      }
      case 'save_workspace':
      case 'save_workspace_patch':
        throw 'The window saved its chats itself.';
    }
    return null;
  });
  return {
    state,
    /** The conversations the file now holds, in order. */
    held: () => state.order.map((id) => JSON.parse(state.saved!.get(id)!) as Conversation),
    calls: (...commands: string[]) => state.calls.filter((c) => commands.includes(c.command)),
    names: () =>
      state.calls
        .map((c) => c.command)
        .filter((c) => /workspace/.test(c))
        .join(' '),
    /** The changes each call that asked for some carried, sent ahead or with it. */
    changes: () =>
      state.calls
        .filter((c) => /^(stage_workspace_changes|change_workspace)$/.test(c.command))
        .flatMap((c) => c.args.changes as ChatChange[]),
  };
}
const encoder = new TextEncoder();

beforeEach(() => {
  vi.resetModules();
  native.invoke.mockReset();
  budget.bytes = undefined;
});

it('reads the workspace a few conversations at a time', async () => {
  const chats = [chat(1), chat(2, 'running'), chat(3), chat(4)];
  const host = app(workspaceOf(chats));
  // Room for two conversations a read.
  budget.bytes = JSON.stringify(chats[0]).length * 2 + 8;
  const transport = await import('./transport');
  const loaded: { unsaved?: Set<string> } = {};
  const workspace = await transport.loadWorkspace(undefined, [], loaded);
  expect(host.calls('read_workspace_chats').map((c) => c.args.ids)).toEqual([
    [chats[0].id, chats[1].id],
    [chats[2].id, chats[3].id],
  ]);
  expect(workspace.conversations.map((c) => c.title)).toEqual(chats.map((c) => c.title));
  expect(workspace.conversations[1].messages[0]).toMatchObject({
    status: 'cancelled',
    error: interruptedReplyError,
  });
  // The app holds the file's conversations, so the first save sends the one restoring changed.
  expect([...loaded.unsaved!]).toEqual([chats[1].id]);
});

it('tells how many conversations the app could not read', async () => {
  app(workspaceOf([chat(1)]));
  const transport = await import('./transport');
  const loaded: { lost?: number } = {};
  await transport.loadWorkspace(undefined, [], loaded);
  expect(loaded.lost).toBeUndefined();
  const answers = native.invoke.getMockImplementation()!;
  native.invoke.mockImplementation(async (command: string, sent?: unknown) => {
    const answer = (await answers(command, sent)) as any;
    return command === 'open_workspace' ? { parts: { ...answer.parts, lost: 2 } } : answer;
  });
  const workspace = await transport.loadWorkspace(undefined, [], loaded);
  expect(loaded.lost).toBe(2);
  expect(workspace.conversations).toHaveLength(1);
});

it('reads the workspace again when a save replaced the file between two reads', async () => {
  const chats = [chat(1), chat(2), chat(3)];
  const host = app(workspaceOf(chats));
  budget.bytes = 1;
  host.state.fail.push({ command: 'read_workspace_chats', reason: moved });
  const transport = await import('./transport');
  const workspace = await transport.loadWorkspace();
  expect(host.calls('open_workspace')).toHaveLength(2);
  expect(workspace.conversations.map((c) => c.id)).toEqual(chats.map((c) => c.id));
  // Any other failure is the load's own, and a file that keeps changing is no endless wait.
  host.state.fail.push({ command: 'read_workspace_chats', reason: 'Storage lock failed' });
  await expect(transport.loadWorkspace()).rejects.toBe('Storage lock failed');
  for (let i = 0; i < 5; i++)
    host.state.fail.push({ command: 'read_workspace_chats', reason: moved });
  await expect(transport.loadWorkspace()).rejects.toBe(moved);
});

it('reads a file of an earlier version whole, as the app hands it over', async () => {
  const chats = [chat(1), chat(2, 'running')];
  // The app hands over whole a file whose conversations it cannot tell apart, which the page
  // brings up to date; it never answers the whole workspace otherwise (src-tauri/core/src/api.rs).
  const host = app(workspaceOf(chats), { parts: false });
  const transport = await import('./transport');
  const loaded: { unsaved?: Set<string> } = {};
  const workspace = await transport.loadWorkspace(undefined, [], loaded);
  expect(host.names()).toBe('open_workspace');
  expect(workspace.conversations.map((c) => c.id)).toEqual(chats.map((c) => c.id));
  // Nothing says the app can complete a save from the file: the first save sends everything.
  expect(loaded.unsaved).toBeUndefined();
  // No file at all.
  app();
  const fresh = await transport.loadWorkspace(undefined, [], loaded);
  expect(fresh.conversations).toEqual([]);
  expect(loaded.unsaved).toBeUndefined();
  // An app that answers nothing is no empty workspace: the first change's order would remove
  // every chat.
  app(workspaceOf(chats), { answers: false });
  await expect(transport.loadWorkspace()).rejects.toThrow(
    'The app answered without the saved workspace.',
  );
});

it('asks for every conversation in one call while they fit, as detached copies', async () => {
  const chats = [chat(1), chat(2)];
  const host = app();
  const transport = await import('./transport');
  const target = workspaceOf(chats);
  const live = proxy(target);
  const copies: Conversation[] = [];
  await transport.saveWorkspace(live, undefined, undefined, undefined, (c) => {
    const copy = structuredClone(chats.find((own) => own.id === liveField(c, 'id'))!);
    copies.push(copy);
    return copy;
  });
  // The window never saves a chat itself: it asks the app, which has none yet, for each whole.
  expect(host.names()).toBe('change_workspace');
  const [asked] = host.calls('change_workspace');
  expect(asked.bytes).toBe(true);
  expect(asked.args.changes).toEqual(copies.map((c) => ({ id: c.id, whole: c })));
  expect(asked.args.order).toEqual(chats.map((c) => c.id));
  expect(asked.args.index.conversations).toBeUndefined();
  expect(host.held()).toEqual(chats);
  // Writing live conversations as text made every part of them reactive: no conversation's
  // messages were read through the page's state.
  for (const conversation of target.conversations)
    expect(
      liveField(
        liveField(target.conversations, target.conversations.indexOf(conversation)) as object,
        'messages',
      ),
    ).toBe(conversation.messages);
});

it('sends every change ahead, a few at a time, once one call cannot carry them', async () => {
  const chats = [1, 2, 3, 4, 5, 6, 7].map((n) => chat(n));
  const host = app();
  budget.bytes = JSON.stringify({ id: chats[0].id, whole: chats[0] }).length * 2 + 8;
  const transport = await import('./transport');
  const made: string[] = [];
  await transport.saveWorkspace(workspaceOf(chats), undefined, undefined, undefined, (c) => {
    made.push(`${c.id} after ${host.calls('stage_workspace_changes').length}`);
    return structuredClone(c);
  });
  expect(host.names()).toBe(`${'stage_workspace_changes '.repeat(4)}change_workspace`);
  const staged = host.calls('stage_workspace_changes');
  expect(staged.every((call) => call.bytes)).toBe(true);
  expect(staged.map((call) => call.args.changes.map((c: ChatChange) => c.id))).toEqual([
    [chats[0].id, chats[1].id],
    [chats[2].id, chats[3].id],
    [chats[4].id, chats[5].id],
    [chats[6].id],
  ]);
  // One name for the whole change, which its last call gives with the order and nothing else.
  const [asked] = host.calls('change_workspace');
  expect(new Set(staged.map((call) => call.args.save))).toEqual(new Set([asked.args.staged]));
  expect(asked.args).toMatchObject({ changes: [], order: chats.map((c) => c.id) });
  expect(asked.args.index).toMatchObject({ version: 3 });
  expect(asked.args.index.conversations).toBeUndefined();
  expect(host.held()).toEqual(chats);
  // Each copy was made as its turn came, a list or two ahead of the one being sent, never all
  // of them first.
  expect(made[0]).toBe(`${chats[0].id} after 0`);
  expect(made.at(-1)).toMatch(new RegExp(`^${chats[6].id} after [1-3]$`));
});

it('asks for what changed in a conversation since the app last took it', async () => {
  const chats = [chat(1), chat(2), chat(3)];
  const host = app(workspaceOf(chats));
  const transport = await import('./transport');
  const renamed = { ...chats[1], title: 'Renamed' };
  const workspace = workspaceOf([chats[0], renamed, chats[2]]);
  // It tells how much that wrote, which paces the changes of a streamed reply.
  const size = (...written: Conversation[]) =>
    written.reduce((bytes, c) => bytes + encoder.encode(JSON.stringify(c)).length, 0);
  // This window sent nothing of it yet: it goes whole.
  expect(await transport.saveWorkspace(workspace, undefined, [renamed], [renamed])).toBe(
    size(renamed),
  );
  expect(host.names()).toBe('change_workspace');
  const [first] = host.calls('change_workspace');
  expect(first.bytes).toBe(true);
  expect(first.args.changes).toEqual([{ id: renamed.id, whole: renamed }]);
  expect(first.args.staged).toBeUndefined();
  expect(host.held().map((c) => c.title)).toEqual([chats[0].title, 'Renamed', chats[2].title]);
  // Then only what changed since: a message, and the fields beside the messages.
  const reply = { ...renamed.messages[0], usage: { input: 3, output: 4 } };
  const asked = { id: '00000000-0000-4000-9000-0000000000aa', ...userMessage('Again') };
  const next = {
    ...renamed,
    updatedAt: '2026-11-14',
    messages: [reply, asked],
  };
  host.state.calls.length = 0;
  await transport.saveWorkspace(
    workspaceOf([chats[0], next, chats[2]]),
    undefined,
    [next],
    [next],
  );
  expect(host.changes()).toEqual([
    {
      id: next.id,
      head: { ...next, messages: [] },
      messages: [reply.id, asked.id],
      put: [reply, asked],
    },
  ]);
  expect(host.held()[1]).toEqual(next);
  // A change of nothing asks for nothing, and the app writes nothing.
  host.state.calls.length = 0;
  expect(
    await transport.saveWorkspace(workspaceOf([chats[0], next, chats[2]]), undefined, [next], [
      next,
    ]),
  ).toBe(0);
  expect(host.changes()).toEqual([]);
});

it('sends conversations whole again when the app cannot take what changed', async () => {
  const chats = [chat(1), chat(2), chat(3)];
  const host = app(workspaceOf(chats));
  const transport = await import('./transport');
  const renamed = { ...chats[1], title: 'Renamed' };
  const workspace = workspaceOf([chats[0], renamed, chats[2]]);
  await transport.saveWorkspace(workspace, undefined, [renamed], [renamed]);
  // The app no longer holds it as this window last sent it, and says so.
  const again = { ...renamed, title: 'Again' };
  host.state.fail.push({ command: 'change_workspace', reason: `${mustSendWhole} ${again.id}` });
  host.state.calls.length = 0;
  await transport.saveWorkspace(workspaceOf([chats[0], again, chats[2]]), undefined, [again], [
    again,
  ]);
  const changes = host.changes();
  expect(changes[0]).toMatchObject({ id: again.id, head: { title: 'Again' } });
  expect(changes[1]).toEqual({ id: again.id, whole: again });
  expect(host.held().map((c) => c.title)).toEqual([chats[0].title, 'Again', chats[2].title]);
  // An app that kept nothing asks for everything, which goes whole.
  host.state.saved = undefined;
  host.state.calls.length = 0;
  await transport.saveWorkspace(workspaceOf([chats[0], again, chats[2]]), undefined, [again], [
    again,
  ]);
  expect(host.names()).toBe('change_workspace change_workspace');
  expect(host.calls('change_workspace')[1].args.changes.map((c: ChatChange) => !!c.whole)).toEqual([
    true,
    true,
    true,
  ]);
  expect(host.held().map((c) => c.title)).toEqual([chats[0].title, 'Again', chats[2].title]);
  // And in parts once they no longer fit one call.
  host.state.saved = undefined;
  host.state.calls.length = 0;
  budget.bytes = 1;
  const all = workspaceOf([chats[0], again, chats[2]]);
  expect(await transport.saveWorkspace(all, undefined, [], [])).toBe(
    encoder.encode(all.conversations.map((c) => JSON.stringify(c)).join('')).length,
  );
  expect(host.names()).toBe(
    'change_workspace stage_workspace_changes stage_workspace_changes stage_workspace_changes change_workspace',
  );
  expect(host.held().map((c) => c.title)).toEqual([chats[0].title, 'Again', chats[2].title]);
});

it('sends many changes ahead too, and a failure is the save’s own', async () => {
  const chats = [chat(1), chat(2), chat(3), chat(4)];
  const host = app(workspaceOf(chats));
  budget.bytes = 1;
  const transport = await import('./transport');
  const changed = chats.slice(1).map((c) => ({ ...c, title: `${c.title} again` }));
  await transport.saveWorkspace(workspaceOf([chats[0], ...changed]), undefined, changed, changed);
  expect(host.names()).toBe(
    'stage_workspace_changes stage_workspace_changes stage_workspace_changes change_workspace',
  );
  expect(host.held().map((c) => c.title)).toEqual([chats[0].title, ...changed.map((c) => c.title)]);
  // A change whose conversations the app no longer holds is told so, and sends everything.
  host.state.fail.push({ command: 'change_workspace', reason: needsWhole });
  host.state.calls.length = 0;
  await transport.saveWorkspace(
    workspaceOf([chats[0], ...changed]),
    undefined,
    [changed[0]],
    [changed[0]],
  );
  expect(host.calls('change_workspace')).toHaveLength(2);
  expect(host.calls('stage_workspace_changes')).toHaveLength(4);
  // Any other failure is the save's own, and the conversations it had made changes of go whole
  // next time: whether the app took them is not known.
  const later = changed.map((c) => ({ ...c, title: `${c.title} later` }));
  host.state.fail.push({ command: 'stage_workspace_changes', reason: 'Storage lock failed' });
  await expect(
    transport.saveWorkspace(workspaceOf([chats[0], ...later]), undefined, later, later),
  ).rejects.toBe('Storage lock failed');
  host.state.calls.length = 0;
  await transport.saveWorkspace(workspaceOf([chats[0], ...later]), undefined, later, later);
  expect(host.changes().map((c) => !!c.whole)).toEqual([true, true, true]);
  expect(host.held().map((c) => c.title)).toEqual([chats[0].title, ...later.map((c) => c.title)]);
});

it('sends plain arguments, never live conversations, once Tauri carries calls as JSON', async () => {
  const chats = [chat(1), chat(2), chat(3)];
  const host = app(workspaceOf(chats));
  const transport = await import('./transport');
  const { watchIpcFallback } = await import('./window-answers');
  const quiet = { warn: (..._args: unknown[]) => {} };
  watchIpcFallback(() => {}, quiet);
  quiet.warn('IPC custom protocol failed, Tauri will now use the postMessage interface instead');
  const target = workspaceOf(chats);
  const live = proxy(target);
  // No copies came with the change: the conversations still go as detached ones.
  await transport.saveWorkspace(live, undefined, [live.conversations[1]]);
  const [asked] = host.calls('change_workspace');
  expect(asked.bytes).toBe(false);
  expect(asked.args.changes).toEqual([{ id: chats[1].id, whole: chats[1] }]);
  expect(asked.args.changes[0].whole).not.toBe(live.conversations[1]);
  expect(liveField(target.conversations[1], 'messages')).toBe(chats[1].messages);
  // In parts, each call plain; the one the app took already is not sent again.
  budget.bytes = 1;
  host.state.calls.length = 0;
  await transport.saveWorkspace(live);
  expect(host.names()).toBe('stage_workspace_changes stage_workspace_changes change_workspace');
  expect(host.state.calls.filter((c) => /workspace/.test(c.command)).every((c) => !c.bytes)).toBe(
    true,
  );
  expect(host.held()).toEqual(chats);
});

it('never saves a chat itself', async () => {
  const chats = [chat(1)];
  const host = app(workspaceOf(chats), { parts: false });
  const transport = await import('./transport');
  // Read whole from an app that hands it over so, the workspace is still changed through the app.
  const workspace = await transport.loadWorkspace();
  await transport.saveWorkspace(workspace);
  await transport.saveWorkspace(workspace, undefined, workspace.conversations);
  expect(host.calls('save_workspace', 'save_workspace_patch', 'stage_workspace_chats')).toEqual([]);
  expect(host.calls('change_workspace').length).toBeGreaterThan(0);
});

function userMessage(text: string) {
  return {
    role: 'user' as const,
    blocks: [{ type: 'markdown' as const, text }],
    status: 'complete' as const,
    createdAt: '2026-11-14',
  };
}
