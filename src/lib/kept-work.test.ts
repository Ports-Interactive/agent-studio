// The desktop window holds its chats light, with the work of their replies kept in this
// computer's files (src/lib/kept-work.ts): what a chat gets back when it is shown, and what it
// leaves to its file again.
import { expect, it } from 'vitest';
// What `$state` compiles to: the page's workspace is one of these proxies.
import { proxy } from 'svelte/internal/client';
import { detached } from './detached';
import { conversationSchema, type ContentBlock, type Conversation, type Message } from './domain';
import { createKeptWork, withSavedWork, withWork } from './kept-work';
import { isLightMessage, lightChat } from './light-chats';

const uuid = (kind: number, n: number) =>
  `00000000-0000-4000-${kind}000-${String(n).padStart(12, '0')}`;
const tool = (id: string, revision = 1, status = 'complete'): ContentBlock =>
  ({
    type: 'activity',
    text: `Ran ${id}`,
    tool: { id, name: 'Bash', category: 'tool', status, revision },
  }) as ContentBlock;
const text = (value: string): ContentBlock => ({ type: 'markdown', text: value });
const reply = (n: number, blocks: ContentBlock[], more: Partial<Message> = {}): Message =>
  ({
    id: uuid(9, n),
    role: 'assistant',
    status: 'complete',
    createdAt: '2026-12-07',
    blocks,
    ...more,
  }) as Message;
const chat = (messages: Message[], more: Partial<Conversation> = {}): Conversation =>
  conversationSchema.parse({
    id: uuid(8, 1),
    title: 'Chat',
    createdAt: '2026-12-07',
    updatedAt: '2026-12-07',
    settings: { provider: 'claude', model: '', reasoning: '', instructions: '' },
    messages,
    ...more,
  });
const reasoning: ContentBlock = {
  type: 'reasoning',
  id: 'r1',
  text: 'Thinking',
  revision: 1,
  truncated: false,
};
const changes: Message['fileChanges'] = { revision: 1, edits: [] };
const memory: Message['memory'] = {
  version: 1,
  revision: 1,
  runId: uuid(8, 9),
  given: [{ path: '/home/me/app/CLAUDE.md' }],
  wrote: [],
};
const whole = () =>
  chat([
    reply(1, [text('Do it')], { role: 'user' }),
    reply(2, [reasoning, tool('a'), tool('b'), text('Done')], { fileChanges: changes, memory }),
    reply(3, [text('Only words')]),
  ]);
/** The page's copy of a chat as the app read it: light, with the ids of the messages it stripped. */
function held(saved: Conversation) {
  const live = proxy(structuredClone(lightChat(saved))) as Conversation;
  const kept = createKeptWork();
  kept.add(saved.messages.filter((m) => !isLightMessage(m)).map((m) => m.id));
  return { live, kept };
}

it('gives a light message the work its saved copy holds', () => {
  const saved = whole().messages[1];
  const light = lightChat(whole()).messages[1];
  const restored = withWork(light, saved);
  expect(restored).toEqual(saved);
  // In the schema's order, as a validated copy has its fields.
  expect(Object.keys(restored)).toEqual(Object.keys(saved));
  expect(restored.blocks).toBe(saved.blocks);
});

it('merges what a message recorded since with what its saved copy holds', () => {
  const saved = whole().messages[1];
  // The window held it light, and a background task then reported its outcome.
  const own = { ...lightChat(whole()).messages[1] };
  own.blocks = [...own.blocks, tool('b', 2, 'failed'), tool('c')];
  const restored = withWork(own, saved);
  expect(restored.blocks.map((b) => (b.type === 'activity' ? b.tool?.id : b.type))).toEqual([
    'reasoning',
    'a',
    'b',
    'markdown',
    'c',
  ]);
  expect(restored.blocks[2]).toEqual(tool('b', 2, 'failed'));
  expect(restored.fileChanges).toEqual(changes);
  // A message whose text moved on keeps its text, with the saved work beside it.
  const edited = { ...lightChat(whole()).messages[1], blocks: [text('Done, again')] };
  const merged = withWork(edited, saved);
  expect(merged.blocks.filter((b) => b.type === 'markdown')).toEqual([text('Done, again')]);
  expect(merged.blocks.filter((b) => b.type !== 'markdown')).toHaveLength(3);
});

it('restores only the messages a copy names', () => {
  const saved = whole();
  const light = lightChat(saved);
  expect(withSavedWork(light, [saved.messages[1].id], saved)).toEqual(saved);
  expect(withSavedWork(light, [], saved)).toBe(light);
  expect(withSavedWork(light, [saved.messages[1].id], undefined)).toBe(light);
  // A rewind's removed messages come back too.
  const rewound = chat(saved.messages.slice(0, 1), {
    rewind: { removed: saved.messages.slice(1), createdAt: '2026-12-07' },
  });
  expect(withSavedWork(lightChat(rewound), [saved.messages[1].id], rewound)).toEqual(rewound);
});

it('shows a chat with the work its file kept, and leaves it there again', () => {
  const saved = whole();
  const { live, kept } = held(saved);
  expect(kept.keeps(live)).toBe(true);
  expect(detached(live)).toEqual(lightChat(saved));
  expect(kept.attach(live, structuredClone(saved))).toBe(true);
  expect(detached(live)).toEqual(saved);
  expect(kept.keeps(live)).toBe(false);
  expect(kept.has(saved.messages[1].id)).toBe(false);
  // Nothing more to read.
  expect(kept.attach(live, structuredClone(saved))).toBe(false);
  // Saved as it is here and no longer shown, it lets go of the work.
  expect(kept.release(live)).toBe(true);
  expect(detached(live)).toEqual(lightChat(saved));
  expect(kept.has(saved.messages[1].id)).toBe(true);
  // A message without work was never kept: a save names it for nothing.
  expect(kept.has(saved.messages[0].id)).toBe(false);
  expect(kept.has(saved.messages[2].id)).toBe(false);
  expect(kept.release(live)).toBe(false);
});

it('never takes the work of a reply still running', () => {
  const saved = chat([
    reply(1, [tool('a'), text('Done')]),
    reply(2, [tool('b'), text('Working')], { status: 'running' }),
  ]);
  const live = proxy(structuredClone(saved)) as Conversation;
  const kept = createKeptWork();
  expect(kept.running(live)).toBe(true);
  expect(kept.release(live)).toBe(true);
  expect(live.messages[0].blocks).toEqual([text('Done')]);
  expect(live.messages[1].blocks).toEqual(saved.messages[1].blocks);
  expect(kept.has(saved.messages[1].id)).toBe(false);
});

it('takes a whole conversation in light, and gives its work to a chat that shows it', () => {
  const saved = whole();
  const kept = createKeptWork();
  const light = kept.arriving(saved);
  expect(light).toEqual(lightChat(saved));
  expect(kept.has(saved.messages[1].id)).toBe(true);
  expect(kept.has(saved.messages[0].id)).toBe(false);
  // The window's state is made of the light copy, so none of the work is in what Svelte keeps of
  // an object for as long as it lives.
  const live = proxy(structuredClone(light)) as Conversation;
  expect(kept.attach(live, saved)).toBe(true);
  expect(detached(live)).toEqual(saved);
  expect(kept.release(live)).toBe(true);
  expect(detached(live)).toEqual(lightChat(saved));
  const made = Object.getOwnPropertyDescriptor(live.messages[1], 'blocks');
  expect(made!.value).toHaveLength(1);
  // A copy the window itself held light comes back as it was: its file still keeps the work.
  const own = createKeptWork();
  own.add([saved.messages[1].id]);
  expect(own.arriving(lightChat(saved))).toEqual(lightChat(saved));
  expect(own.has(saved.messages[1].id)).toBe(true);
});
