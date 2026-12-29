// The changes the window asks this computer's app to make to its chats, which the app alone saves
// (src-tauri/core/src/chats.rs, docs/decisions/one-core.md).
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, it } from 'vitest';
import {
  aheadChanges,
  askArguments,
  changeChunks,
  changeSince,
  type ChatChange,
} from './chat-changes';
import { conversationSchema, type Conversation, type Message } from './domain';

const uuid = (kind: number, n: number) =>
  `00000000-0000-4000-${kind}000-${String(n).padStart(12, '0')}`;
const message = (n: number, text = `Message ${n}`): Message => ({
  id: uuid(9, n),
  role: n % 2 ? 'user' : 'assistant',
  blocks: [{ type: 'markdown', text }],
  status: 'complete',
  createdAt: '2026-12-19',
});
const chat = (messages: Message[], title = 'Chat'): Conversation =>
  conversationSchema.parse({
    id: uuid(8, 1),
    title,
    createdAt: '2026-12-19',
    updatedAt: '2026-12-19',
    settings: { provider: 'claude', model: '', reasoning: '', instructions: '' },
    messages,
  });
const decoded = (bytes: unknown) => JSON.parse(new TextDecoder().decode(bytes as Uint8Array));

it('tells what changed since the copy the app took, sharing what did not', () => {
  const base = chat([message(1), message(2)]);
  // A copy that shares every message and field with it asks for nothing.
  expect(changeSince({ ...base }, base, [])).toBeUndefined();
  // Nor does one whose messages were copied again without changing.
  expect(changeSince(chat(base.messages.map((m) => ({ ...m }))), base, [])).toBeUndefined();
  // A message that changed goes alone.
  const edited = { ...base.messages[1], durationMs: 5 };
  expect(changeSince({ ...base, messages: [base.messages[0], edited] }, base, [])).toEqual({
    id: base.id,
    put: [edited],
  });
  // The fields beside the messages go together, with the messages' place empty.
  expect(changeSince({ ...base, title: 'Renamed' }, base, [])).toEqual({
    id: base.id,
    head: { ...base, title: 'Renamed', messages: [] },
  });
});

it('leaves out a reply the app records as it runs, once the app holds it', () => {
  // src-tauri/core/src/reply_record.rs saves what the reply reports, which the window only shows.
  const base = chat([message(1), message(2)]);
  const reply = { ...base.messages[1], blocks: [{ type: 'markdown' as const, text: 'Streamed' }] };
  const recorded = new Set([reply.id]);
  expect(changeSince({ ...base, messages: [base.messages[0], reply] }, base, [], recorded)).toBe(
    undefined,
  );
  // The fields beside it still go.
  expect(
    changeSince(
      { ...base, title: 'Renamed', messages: [base.messages[0], reply] },
      base,
      [],
      recorded,
    ),
  ).toEqual({ id: base.id, head: { ...base, title: 'Renamed', messages: [] } });
  // One the app does not hold yet, as a message that just joined, goes for it to take up.
  const joined = message(4);
  expect(
    changeSince({ ...base, messages: [...base.messages, joined] }, base, [], new Set([joined.id])),
  ).toEqual({ id: base.id, messages: [...base.messages, joined].map((m) => m.id), put: [joined] });
});

it('names the messages in order once one came, went or moved, and those it sends light', () => {
  const base = chat([message(1), message(2), message(3)]);
  const added = message(4);
  const copy = { ...base, messages: [base.messages[2], base.messages[0], added] };
  expect(changeSince(copy, base, [base.messages[1].id, added.id])).toEqual({
    id: base.id,
    messages: [base.messages[2].id, base.messages[0].id, added.id],
    put: [added],
    // Only of the messages it carries: the app keeps the work of the others where they are.
    kept: [added.id],
  });
});

it('carries a rewind with its messages light where the fields beside the messages changed', () => {
  const base = chat([message(1), message(2)]);
  const rewound: Conversation = {
    ...base,
    messages: [base.messages[0]],
    rewind: { removed: [base.messages[1]], createdAt: '2026-12-19' },
  };
  expect(changeSince(rewound, base, [base.messages[1].id])).toEqual({
    id: base.id,
    head: { ...rewound, messages: [] },
    messages: [base.messages[0].id],
    kept: [base.messages[1].id],
  });
});

it('puts changes in lists of about the budget, one larger than it alone', () => {
  const small = (n: number): ChatChange => ({ id: uuid(8, n), put: [message(n)] });
  const large: ChatChange = { id: uuid(8, 9), whole: chat([message(1, 'x'.repeat(4000))]) };
  const budget = JSON.stringify(small(1)).length * 2 + 8;
  const chunks = [...changeChunks([small(1), small(2), large, small(3)], { budget })];
  expect(chunks.map((chunk) => chunk.changes.map((change) => change.id))).toEqual([
    [uuid(8, 1), uuid(8, 2)],
    [uuid(8, 9)],
    [uuid(8, 3)],
  ]);
  // Each list is the JSON of its changes, whether its messages' bytes are kept or not.
  for (const keep of [false, true])
    for (const chunk of changeChunks([small(1), large], { keep, budget })) {
      const list = decoded(aheadChanges('save', chunk, false)).changes;
      expect(list).toEqual(JSON.parse(JSON.stringify(chunk.changes)));
    }
});

it('asks as bytes, or with plain values once calls go as JSON', () => {
  const changes: ChatChange[] = [{ id: uuid(8, 1), put: [message(1)], kept: [uuid(9, 1)] }];
  const [chunk] = [...changeChunks(changes)];
  const index = { version: 3, preferences: {} };
  const order = [uuid(8, 1), uuid(8, 2)];
  expect(decoded(askArguments(index, order, chunk, { plain: false }))).toEqual({
    index,
    order,
    changes: JSON.parse(JSON.stringify(changes)),
  });
  expect(askArguments(index, order, chunk, { plain: true })).toEqual({ index, order, changes });
  // The last call of changes sent ahead names them and carries none.
  expect(decoded(askArguments(index, order, undefined, { staged: 's', plain: false }))).toEqual({
    index,
    order,
    staged: 's',
    changes: [],
  });
  expect(aheadChanges('s', chunk, true)).toEqual({ save: 's', changes });
});

it('is the only way the window changes a saved chat: it never saves one itself', () => {
  const root = 'src';
  const saves = /['"`](save_workspace|save_workspace_patch|stage_workspace_chats)['"`]/;
  const found = readdirSync(root, { recursive: true, encoding: 'utf8' })
    .filter((file) => /\.(ts|svelte)$/.test(file) && !file.endsWith('.test.ts'))
    .filter((file) => saves.test(readFileSync(join(root, file), 'utf8')))
    .map((file) => file.replaceAll('\\', '/'));
  expect(found).toEqual([]);
});
