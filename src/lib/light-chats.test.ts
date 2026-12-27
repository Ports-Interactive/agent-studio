import { expect, it } from 'vitest';
import type { Conversation, Message } from './domain';
import { sharedChatSchema } from './sync';
import {
  holdsWork,
  isLightMessage,
  lightChat,
  lightMessage,
  messagesById,
  restoreChat,
  restoreMessage,
  workIds,
  workSignature,
} from './light-chats';

const user = (id: string, text: string): Message => ({
  id,
  role: 'user',
  status: 'complete',
  createdAt: '2026-10-09T12:00:00.000Z',
  blocks: [{ type: 'markdown', text }],
});
const tool = (id: string, command: string) => ({
  type: 'activity' as const,
  text: `Ran ${command}`,
  tool: {
    id,
    revision: 2,
    category: 'tool' as const,
    name: 'Bash',
    status: 'complete' as const,
    command,
    facts: [],
    sources: [],
    agents: [],
  },
});
const reply = (id: string, answer: string): Message => ({
  id,
  role: 'assistant',
  status: 'complete',
  createdAt: '2026-10-09T12:00:01.000Z',
  runId: '9f0e3c8c-6a4f-4d6c-8a43-5d9c3a0f2b11',
  blocks: [
    {
      type: 'reasoning',
      id: 'r1',
      revision: 1,
      text: 'Checking the tests first.',
      truncated: false,
    },
    tool('call-1', 'npm test'),
    { type: 'activity', text: 'The tests pass.', progress: { id: 'p1', revision: 0 } },
    tool('call-2', 'npm run build'),
    { type: 'markdown', text: answer },
  ],
  fileChanges: {
    revision: 3,
    limited: false,
    edits: [{ id: 'edit-1', files: [{ path: 'src/app.ts', kind: 'modified', hunks: [] }] }],
  },
});
const chat = (messages: Message[], removed?: Message[]): Conversation => ({
  id: '0b4c0d3e-1e1f-4a54-9a7e-5f1f4b0b8b61',
  title: 'Fix the build',
  createdAt: '2026-10-09T12:00:00.000Z',
  updatedAt: '2026-10-09T12:00:02.000Z',
  settings: { provider: 'claude', model: '', reasoning: '', instructions: '' },
  messages,
  ...(removed ? { rewind: { removed, createdAt: '2026-10-09T12:00:03.000Z' } } : {}),
});
const ids = {
  user: '3a1f3a5c-0f53-4f39-9c7e-6c0a2f6a8e01',
  reply: '3a1f3a5c-0f53-4f39-9c7e-6c0a2f6a8e02',
  later: '3a1f3a5c-0f53-4f39-9c7e-6c0a2f6a8e03',
};

it('keeps a message’s text and settings and leaves out its recorded work', () => {
  const full = reply(ids.reply, 'Fixed it.');
  const light = lightMessage(full);
  expect(isLightMessage(full)).toBe(false);
  expect(isLightMessage(light)).toBe(true);
  expect(light.blocks).toEqual([{ type: 'markdown', text: 'Fixed it.' }]);
  expect(light).not.toHaveProperty('fileChanges');
  expect({ ...light, blocks: undefined }).toEqual({
    ...full,
    blocks: undefined,
    fileChanges: undefined,
  });
  // Messages without recorded work are returned as they are.
  const plain = user(ids.user, 'Fix the build');
  expect(lightMessage(plain)).toBe(plain);
});

it('counts what a reply knew among its recorded work', () => {
  const memory: Message['memory'] = {
    version: 1,
    revision: 3,
    runId: '3a1f3a5c-0f53-4f39-9c7e-6c0a2f6a8e0a',
    given: [{ path: '/home/me/app/CLAUDE.md', tokens: 5600 }],
    wrote: [],
  };
  const { fileChanges: _, ...rest } = reply(ids.reply, 'Fixed it.');
  const knew: Message = { ...rest, memory, blocks: [{ type: 'markdown', text: 'Fixed it.' }] };
  expect(isLightMessage(knew)).toBe(false);
  const light = lightMessage(knew);
  expect(light).not.toHaveProperty('memory');
  expect(lightMessage(knew, true)).not.toHaveProperty('memory');
  expect(workIds(chat([knew]))).toEqual(new Set([ids.reply]));
  // It comes back, also to a message of a release that did not know of it, which has its calls.
  expect(restoreMessage(light, knew)).toEqual(knew);
  const full: Message = { ...reply(ids.reply, 'Fixed it.'), memory };
  const { memory: __, ...before } = full;
  const restored = restoreMessage(before, full);
  expect(restored).toEqual(full);
  expect(Object.keys(restored)).toEqual(Object.keys(sharedChatSchema.parse(chat([full])).messages[0]));
  expect(workSignature(full)).not.toBe(workSignature(before));
  // The later of two stands, whichever of them has it.
  const older = { ...full, memory: { ...memory, revision: 2, given: [] } };
  expect(restoreMessage(older, full).memory).toEqual(memory);
  expect(restoreMessage(full, older)).toBe(full);
});

it('makes every message of a chat light, those a rewind removed included, unless kept', () => {
  const conversation = chat(
    [user(ids.user, 'Fix the build'), reply(ids.reply, 'Fixed it.')],
    [reply(ids.later, 'Then this.')],
  );
  const light = lightChat(conversation);
  expect(light.messages.every((m) => isLightMessage(m))).toBe(true);
  expect(light.rewind!.removed.every((m) => isLightMessage(m))).toBe(true);
  // The light chat is still a valid saved conversation.
  expect(sharedChatSchema.parse(light)).toEqual(light);
  // A message named to keep, such as a fork's, keeps its work.
  const kept = lightChat(conversation, (m) => m.id === ids.later);
  expect(kept.rewind!.removed[0]).toBe(conversation.rewind!.removed[0]);
  expect(isLightMessage(kept.messages[1])).toBe(true);
  // Nothing heavy: the same object.
  expect(lightChat(light)).toBe(light);
});

it('puts a reply’s recorded work back in its recorded order when the text matches', () => {
  const full = reply(ids.reply, 'Fixed it.');
  const restored = restoreMessage({ ...lightMessage(full), filesUndone: true }, full);
  expect(restored.blocks).toBe(full.blocks);
  expect(restored.fileChanges).toBe(full.fileChanges);
  // Fields of the light copy win: they are its edits.
  expect(restored.filesUndone).toBe(true);
});

it('adds the recorded work to newer text without dropping either', () => {
  const full = reply(ids.reply, 'Fixed');
  const newer = {
    ...lightMessage(full),
    blocks: [{ type: 'markdown' as const, text: 'Fixed it.' }],
  };
  const restored = restoreMessage(newer, full);
  expect(restored.blocks.filter((b) => b.type === 'markdown')).toEqual([
    { type: 'markdown', text: 'Fixed it.' },
  ]);
  expect(restored.blocks.filter((b) => b.type !== 'markdown')).toHaveLength(4);
  expect(restored.fileChanges).toBe(full.fileChanges);
});

it('never replaces work a message holds, and restores file changes alone when missing', () => {
  const full = reply(ids.reply, 'Fixed it.');
  const other = reply(ids.reply, 'Fixed it.');
  other.blocks = [tool('call-9', 'git status'), { type: 'markdown', text: 'Fixed it.' }];
  // A message with its own calls keeps them.
  expect(restoreMessage(other, full).blocks).toBe(other.blocks);
  // Its missing file changes still come back.
  const { fileChanges, ...withoutChanges } = other;
  expect(fileChanges).toBeDefined();
  expect(restoreMessage(withoutChanges, full).fileChanges).toBe(full.fileChanges);
  // Another message, or no copy, restores nothing.
  const light = lightMessage(full);
  expect(restoreMessage(light, reply(ids.later, 'Fixed it.'))).toBe(light);
  expect(restoreMessage(light, undefined)).toBe(light);
});

it('restores a whole chat from the copies it names, rewound messages included', () => {
  const conversation = chat(
    [user(ids.user, 'Fix the build'), reply(ids.reply, 'Fixed it.')],
    [reply(ids.later, 'Then this.')],
  );
  const light = lightChat(conversation);
  const found = messagesById([conversation]);
  expect(restoreChat(light, (id) => found.get(id))).toEqual(conversation);
  // Nothing to restore: the same object.
  expect(restoreChat(conversation, (id) => found.get(id))).toBe(conversation);
  expect(restoreChat(light, () => undefined)).toBe(light);
});

const page = (revision: number) => ({
  id: 'inventory-studies',
  revision,
  title: 'Inventory studies',
  language: 'html' as const,
  source: '<!doctype html><title>Inventory</title><img src="data:image/png;base64,iVBORw0KGgo=">',
});

it('leaves out the source of a reply’s pages only where asked, and puts it back', () => {
  const full: Message = { ...reply(ids.reply, 'Here are the studies.'), artifacts: [page(2)] };
  const conversation = chat([user(ids.user, 'Draw the inventory'), full]);
  // The desktop window's light copy keeps them, since its app restores only calls and diffs.
  expect(lightMessage(full).artifacts).toBe(full.artifacts);
  expect(isLightMessage(lightMessage(full))).toBe(true);
  expect(workIds(lightChat(conversation))).toEqual(new Set());
  // The Viewer's leaves them out, and counts them as work until then.
  const light = lightMessage(full, true);
  expect(light).not.toHaveProperty('artifacts');
  expect(light.blocks).toEqual([{ type: 'markdown', text: 'Here are the studies.' }]);
  expect(isLightMessage(lightMessage(full), true)).toBe(false);
  expect(isLightMessage(light, true)).toBe(true);
  expect(workIds(lightChat(conversation), true)).toEqual(new Set([ids.reply]));
  const lightened = lightChat(conversation, undefined, true);
  expect(holdsWork(lightened, true)).toBe(false);
  expect(sharedChatSchema.parse(lightened)).toEqual(lightened);
  // An upload without them keeps the copy that has them, as it keeps the calls.
  const restored = restoreMessage(light, full);
  expect(restored.artifacts).toBe(full.artifacts);
  expect(restored.blocks).toBe(full.blocks);
  const found = messagesById([conversation]);
  expect(restoreChat(lightened, (id) => found.get(id))).toEqual(conversation);
  // A page shown again is newer work for a chat on screen.
  expect(workSignature({ ...full, artifacts: [page(3)] })).not.toBe(workSignature(full));
});
