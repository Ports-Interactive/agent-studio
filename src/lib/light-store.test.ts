// A desktop window that holds its chats light: the app reads each without the work of its replies
// (src-tauri/core/src/light.rs), keeps that work in the chat's file, and puts it back into what the
// window asks it to change (src-tauri/core/src/chats.rs). On 2026-12-07 the window held 878 MB of
// chats, 851 of them that work, in a page of 3.95 GB.
import { beforeEach, expect, it, vi } from 'vitest';
import type { ChatChange } from './chat-changes';
import { applyChanges } from './chat-changes-test-host';
import {
  conversationSchema,
  initialWorkspace,
  type ContentBlock,
  type Conversation,
  type Message,
  type Workspace,
} from './domain';
import { isLightMessage, lightChat } from './light-chats';

type Call = { command: string; args: any };
const native = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({
  invoke: (command: string, args?: unknown) => native.invoke(command, args),
  isTauri: () => true,
  Channel: class {},
}));

const uuid = (kind: number | string, n: number) =>
  `00000000-0000-4000-${kind}000-${String(n).padStart(12, '0')}`;
const tool = (id: string, revision = 1): ContentBlock => ({
  type: 'activity',
  text: `Ran ${id}`,
  tool: {
    id,
    name: 'Bash',
    category: 'tool',
    status: 'complete',
    revision,
    facts: [],
    sources: [],
    agents: [],
  },
});
const chat = (n: number, answer = `Answer ${n}`): Conversation =>
  conversationSchema.parse({
    id: uuid(8, n),
    title: `Chat ${n}`,
    createdAt: '2026-12-07',
    updatedAt: '2026-12-07',
    settings: { provider: 'claude', model: '', reasoning: '', instructions: '' },
    messages: [
      {
        id: uuid('a', n),
        role: 'user',
        blocks: [{ type: 'markdown', text: 'Do it' }],
        status: 'complete',
        createdAt: '2026-12-07',
      },
      {
        id: uuid(9, n),
        role: 'assistant',
        blocks: [tool(`call-${n}`), { type: 'markdown', text: answer }],
        fileChanges: { revision: 1, edits: [] },
        status: 'complete',
        createdAt: '2026-12-07',
      },
    ],
  });
const workspaceOf = (chats: Conversation[]): Workspace => ({
  ...initialWorkspace(),
  conversations: chats,
});
const texts = (message: Message) =>
  message.blocks.flatMap((block) => (block.type === 'markdown' ? [block.text] : []));

/** This computer's app, as far as it keeps the workspace's chats whole and reads them light. */
function app(file: Workspace, { light = true, fresh = false } = {}) {
  const { conversations, ...index } = file;
  const state = {
    index: index as Record<string, unknown>,
    order: conversations.map((c) => c.id),
    saved: new Map(conversations.map((c) => [c.id, c])),
    written: 0,
    calls: [] as Call[],
    exported: undefined as Workspace | undefined,
  };
  /** What light.rs does with a message a change sent light. */
  const restore = (message: Message, kept: Message): Message | undefined => {
    if (!isLightMessage(message)) return undefined;
    if (JSON.stringify(texts(kept)) !== JSON.stringify(texts(message))) return undefined;
    return { ...message, blocks: kept.blocks, fileChanges: kept.fileChanges };
  };
  const bytes = (value: unknown) => new TextEncoder().encode(JSON.stringify(value)).buffer;
  native.invoke.mockImplementation(async (command: string, sent?: unknown) => {
    const args =
      sent instanceof Uint8Array ? JSON.parse(new TextDecoder().decode(sent)) : (sent as any);
    state.calls.push({ command, args });
    switch (command) {
      case 'open_workspace':
        if (fresh && !state.written) return { fresh: { light: true } };
        return {
          parts: {
            rest: state.index,
            chats: state.order.map((id) => [id, JSON.stringify(state.saved.get(id)).length]),
            read: state.written,
            ...(light ? { light: true } : {}),
          },
        };
      case 'read_workspace_chats':
        return bytes(
          args.ids.map((id: string) => {
            const saved = state.saved.get(id)!;
            if (!args.light) return saved;
            return {
              chat: lightChat(saved),
              kept: saved.messages.filter((m) => !isLightMessage(m)).map((m) => m.id),
            };
          }),
        );
      case 'read_saved_chats':
        return bytes(args.ids.map((id: string) => state.saved.get(id) ?? null));
      case 'change_workspace': {
        const { chats, changed } = applyChanges(state.saved, args.order, args.changes, restore);
        state.index = args.index;
        state.order = args.order;
        state.saved = chats;
        state.written++;
        return changed.reduce((sum, id) => sum + JSON.stringify(chats.get(id)).length, 0);
      }
      case 'save_workspace':
      case 'save_workspace_patch':
        throw 'The window saved its chats itself.';
      case 'export_workspace': {
        const workspace = args.workspace as Workspace;
        state.exported = args.saved
          ? {
              ...workspace,
              conversations: workspace.conversations.map((c) => state.saved.get(c.id) ?? c),
            }
          : workspace;
        return { path: 'C:/Downloads/export.json', missingImages: 0 };
      }
    }
    return null;
  });
  return {
    state,
    held: () => state.order.map((id) => state.saved.get(id)!),
    calls: (...commands: string[]) => state.calls.filter((c) => commands.includes(c.command)),
  };
}

/** A window's transport, with what the page tells it of the messages it holds light. */
async function window(kept: (messageId: string) => boolean, flush = async () => {}) {
  const transport = await import('./transport');
  const loaded: { kept?: Set<string> } = {};
  const workspace = await transport.loadWorkspace(undefined, [], loaded);
  transport.configureRuntime({ kept, flush, installation: { id: 'here' } } as unknown as Parameters<
    typeof transport.configureRuntime
  >[0]);
  return { transport, workspace, loaded };
}

beforeEach(() => {
  vi.resetModules();
  native.invoke.mockReset();
});

it('reads every chat without the work of its replies', async () => {
  const chats = [chat(1), chat(2)];
  const host = app(workspaceOf(chats));
  const { transport, workspace, loaded } = await window(() => true);
  expect(transport.storeKeepsWork()).toBe(true);
  expect(host.calls('read_workspace_chats').every((call) => call.args.light === true)).toBe(true);
  expect(workspace.conversations).toEqual(chats.map((c) => lightChat(c)));
  // The messages whose work the files keep: the replies, never a message that had none.
  expect([...loaded.kept!].sort()).toEqual(chats.map((c) => c.messages[1].id).sort());
  // One is read whole to show it.
  expect(await transport.readWholeChats([chats[1].id])).toEqual([chats[1]]);
});

it('keeps reading chats whole from an app that does not read them light', async () => {
  const chats = [chat(1)];
  const host = app(workspaceOf(chats), { light: false });
  const { transport, workspace, loaded } = await window(() => true);
  expect(transport.storeKeepsWork()).toBe(false);
  expect(workspace.conversations).toEqual(chats);
  expect(loaded.kept).toBeUndefined();
  await transport.saveWorkspace(workspace, undefined, workspace.conversations);
  const [asked] = host.calls('change_workspace');
  expect(asked.args.changes.every((change: ChatChange) => !change.kept)).toBe(true);
  expect(host.held()).toEqual(chats);
});

it('saves a light chat with the work its file keeps', async () => {
  const chats = [chat(1), chat(2)];
  const host = app(workspaceOf(chats));
  const { transport, workspace, loaded } = await window((id) => loaded.kept!.has(id));
  const renamed = { ...workspace.conversations[0], title: 'Renamed' };
  const next = { ...workspace, conversations: [renamed, workspace.conversations[1]] };
  await transport.saveWorkspace(next, undefined, [renamed], [renamed]);
  const [asked] = host.calls('change_workspace');
  expect(asked.args.changes).toEqual([
    { id: renamed.id, whole: renamed, kept: [chats[0].messages[1].id] },
  ]);
  expect(host.held()).toEqual([{ ...chats[0], title: 'Renamed' }, chats[1]]);
  // What changes in it next goes alone: a reply it holds light keeps its work in the file.
  const reply = { ...renamed.messages[1], durationMs: 1200 };
  const later = { ...renamed, messages: [renamed.messages[0], reply] };
  await transport.saveWorkspace(
    { ...workspace, conversations: [later, workspace.conversations[1]] },
    undefined,
    [later],
    [later],
  );
  expect(host.calls('change_workspace')[1].args.changes).toEqual([
    { id: later.id, put: [reply], kept: [reply.id] },
  ]);
  expect(host.held()[0].messages[1]).toEqual({ ...chats[0].messages[1], durationMs: 1200 });
  expect(host.calls('save_workspace', 'save_workspace_patch')).toEqual([]);
});

it('names what a copy held when it was made, whatever the window reads meanwhile', async () => {
  const chats = [chat(1)];
  const host = app(workspaceOf(chats));
  let kept = true;
  const { transport, workspace } = await window((id) => kept && id === chats[0].messages[1].id);
  // A save that sends every chat makes each copy as its turn comes.
  const save = transport.saveWorkspace(workspace, undefined, undefined, undefined, (c) => {
    const copy = structuredClone(c);
    // The window reads this chat whole right after: the copy sent is still the light one.
    queueMicrotask(() => (kept = false));
    return copy;
  });
  await save;
  expect(host.calls('change_workspace')[0].args.changes[0].kept).toEqual([
    chats[0].messages[1].id,
  ]);
  expect(host.held()).toEqual(chats);
});

it('sends a chat whole, with what its file has, when the file cannot complete it', async () => {
  const chats = [chat(1), chat(2)];
  const host = app(workspaceOf(chats));
  const { transport, workspace, loaded } = await window((id) => loaded.kept!.has(id));
  // The reply's text moved on here, so its file no longer holds it as it is sent.
  const reply = workspace.conversations[0].messages[1];
  const edited: Conversation = {
    ...workspace.conversations[0],
    messages: [
      workspace.conversations[0].messages[0],
      { ...reply, blocks: [{ type: 'markdown', text: 'Another answer' }] },
    ],
  };
  const next = { ...workspace, conversations: [edited, workspace.conversations[1]] };
  await transport.saveWorkspace(next, undefined, [edited], [edited]);
  const asked = host.calls('change_workspace');
  expect(asked).toHaveLength(2);
  expect(host.calls('read_saved_chats')[0].args.ids).toEqual([edited.id]);
  // Sent whole the second time: its own text, with the calls and file changes the file had.
  expect(asked[1].args.changes[0].kept).toBeUndefined();
  const saved = host.held()[0].messages[1];
  expect(texts(saved)).toEqual(['Another answer']);
  expect(saved.blocks.filter((block) => block.type === 'activity')).toEqual(
    chats[0].messages[1].blocks.slice(0, 1),
  );
  expect(saved.fileChanges).toEqual(chats[0].messages[1].fileChanges);
  expect(host.held()[1]).toEqual(chats[1]);
});

it('exports the chats as their files hold them, after saving what is unsaved', async () => {
  const chats = [chat(1)];
  const host = app(workspaceOf(chats));
  const flushed = vi.fn(async () => {});
  const { transport, workspace } = await window(() => true, flushed);
  expect(await transport.exportSaved(workspace)).toEqual({
    path: 'C:/Downloads/export.json',
    missingImages: 0,
  });
  expect(flushed).toHaveBeenCalledOnce();
  expect(host.calls('export_workspace')[0].args.saved).toBe(true);
  expect(host.state.exported!.conversations).toEqual(chats);
});

it('holds light what a computer takes in from its first start on', async () => {
  // Nothing is saved yet: the app says so, and that it reads chats light.
  const host = app(workspaceOf([]), { fresh: true });
  const { transport, workspace } = await window(() => false);
  expect(transport.storeKeepsWork()).toBe(true);
  expect(workspace.conversations).toEqual([]);
  // Its first save names no conversation, and still asks the app for the change.
  const first = chat(1);
  await transport.saveWorkspace({ ...workspace, conversations: [first] });
  expect(host.calls('save_workspace', 'save_workspace_patch')).toEqual([]);
  expect(host.calls('change_workspace')).toHaveLength(1);
  expect(host.held()).toEqual([first]);
});
