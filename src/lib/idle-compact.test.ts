import { describe, expect, it } from 'vitest';
import {
  cacheLabel,
  cacheOf,
  chatCache,
  clockTime,
  idleCompactDue,
  idleCompactPlan,
} from './idle-compact';
import {
  conversationSchema,
  initialWorkspace,
  messageSchema,
  settingsFor,
  type Conversation,
  type Message,
} from './domain';
import { forkConversation } from './forks';
import type { OwnTurns } from './background-work';

const minute = 60_000;
const at = Date.UTC(2026, 11, 6, 15, 0);
const settings = {
  ...settingsFor(initialWorkspace().preferences),
  provider: 'claude' as const,
  model: 'opus',
  connectionId: crypto.randomUUID(),
};
const reply = (change: Partial<Message> = {}): Message => ({
  id: crypto.randomUUID(),
  role: 'assistant',
  blocks: [{ type: 'markdown', text: 'Done.' }],
  status: 'complete',
  createdAt: new Date(at - 5 * minute).toISOString(),
  settings: { ...settings },
  usage: {
    contextInput: 250_000,
    cache: { at: new Date(at).toISOString(), ttl: 3600 },
    scope: 'reply',
  },
  ...change,
});
const chat = (last: Message = reply(), change: Partial<Conversation> = {}): Conversation => ({
  id: crypto.randomUUID(),
  title: 'A long chat',
  titleStatus: 'generated',
  createdAt: new Date(at - 60 * minute).toISOString(),
  updatedAt: new Date(at).toISOString(),
  settings: { ...settings },
  messages: [
    {
      id: crypto.randomUUID(),
      role: 'user',
      blocks: [{ type: 'markdown', text: 'Refactor it.' }],
      status: 'complete',
      createdAt: new Date(at - 6 * minute).toISOString(),
    },
    last,
  ],
  ...change,
});

describe('the prompt cache of a reply', () => {
  it('lasts its lifetime from the start of its latest request', () => {
    expect(cacheOf(reply().usage)).toEqual({ at, ttl: 3600, expiresAt: at + 60 * minute });
    expect(cacheOf({ cache: { at: 'not a time', ttl: 3600 } })).toBeUndefined();
    // A reply saved before readings named the cache, and every other provider, has none.
    expect(cacheOf({})).toBeUndefined();
    expect(cacheOf(undefined)).toBeUndefined();
  });

  it('is the chat’s as its last reply left it, running or ended, but never after a compaction', () => {
    expect(chatCache(chat())?.expiresAt).toBe(at + 60 * minute);
    expect(chatCache(chat(reply({ status: 'running' })))?.expiresAt).toBe(at + 60 * minute);
    expect(chatCache(chat(reply({ compact: true })))).toBeUndefined();
    expect(chatCache(chat(reply(), { settings: { ...settings, provider: 'codex' } }))).toBeUndefined();
    expect(chatCache(undefined)).toBeUndefined();
  });

  it('reads as the time it lapses, then as expired', () => {
    const cache = cacheOf(reply().usage)!;
    expect(cacheLabel(cache, at + 10 * minute)).toBe(
      `Prompt cache until ${clockTime(at + 60 * minute)}`,
    );
    expect(cacheLabel(cache, at + 60 * minute)).toBe('Prompt cache expired');
  });

  it('survives saving, and older releases simply drop it', () => {
    const saved = messageSchema.parse(JSON.parse(JSON.stringify(reply())));
    expect(saved.usage?.cache).toEqual({ at: new Date(at).toISOString(), ttl: 3600 });
    const marked = messageSchema.parse({ ...reply(), idleCompact: true });
    expect(marked.idleCompact).toBe(true);
    expect(conversationSchema.safeParse(chat()).success).toBe(true);
  });
});

describe('compacting an idle chat', () => {
  it('waits until 90% of the hour and stops three minutes before the cache lapses', () => {
    const plan = idleCompactPlan(chat(), 200_000)!;
    expect(plan.due).toBe(at + 54 * minute);
    expect(plan.until).toBe(at + 57 * minute);
    expect(idleCompactDue(plan, at + 53 * minute)).toBe(false);
    expect(idleCompactDue(plan, at + 54 * minute)).toBe(true);
    expect(idleCompactDue(plan, at + 56 * minute)).toBe(true);
    // A computer that slept through the window leaves the chat as it is.
    expect(idleCompactDue(plan, at + 57 * minute)).toBe(false);
    expect(idleCompactDue(plan, at + 90 * minute)).toBe(false);
  });

  it('takes chats whose context reached the size chosen', () => {
    expect(idleCompactPlan(chat(), 300_000)).toBeUndefined();
    expect(idleCompactPlan(chat(), 250_000)).toBeDefined();
    expect(idleCompactPlan(chat(reply({ usage: { cache: reply().usage!.cache } })), 1)).toBeUndefined();
  });

  it('takes a reply that completed or was stopped, never one running, failed or compacting', () => {
    expect(idleCompactPlan(chat(reply({ status: 'cancelled' })), 200_000)).toBeDefined();
    expect(idleCompactPlan(chat(reply({ status: 'running' })), 200_000)).toBeUndefined();
    expect(idleCompactPlan(chat(reply({ status: 'error' })), 200_000)).toBeUndefined();
    expect(idleCompactPlan(chat(reply({ compact: true })), 200_000)).toBeUndefined();
    // One a stop cut off is what its chat goes on from.
    const cutOff = { at: new Date(at).toISOString(), by: 'computer' };
    for (const own of [
      { status: 'cancelled' as const, cutOff },
      { cutOff: { ...cutOff, saved: true } },
    ])
      expect(idleCompactPlan(chat(reply(own)), 200_000)).toBeUndefined();
  });

  it('only keeps the hour’s cache', () => {
    const five = reply({
      usage: { contextInput: 250_000, cache: { at: new Date(at).toISOString(), ttl: 300 } },
    });
    expect(idleCompactPlan(chat(five), 200_000)).toBeUndefined();
    expect(idleCompactPlan(chat(reply({ usage: { contextInput: 250_000 } })), 200_000)).toBeUndefined();
  });

  it('leaves alone a chat in History, one a rewind can still undo, and other agents', () => {
    expect(idleCompactPlan(chat(reply(), { archived: true }), 200_000)).toBeUndefined();
    const rewound = chat(reply(), {
      rewind: { removed: [reply()], createdAt: new Date(at).toISOString() },
    });
    expect(idleCompactPlan(rewound, 200_000)).toBeUndefined();
    const codex = chat(reply({ settings: { ...settings, provider: 'codex' } }), {
      settings: { ...settings, provider: 'codex' },
    });
    expect(idleCompactPlan(codex, 200_000)).toBeUndefined();
  });

  it('waits while the next message would go out otherwise than the reply did', () => {
    const changed = (change: Partial<Conversation['settings']>) =>
      idleCompactPlan(chat(reply(), { settings: { ...settings, ...change } }), 200_000);
    // Another account, model, effort, thinking budget, speed or instructions misses the cache.
    expect(changed({ connectionId: crypto.randomUUID() })).toBeUndefined();
    expect(changed({ model: 'sonnet' })).toBeUndefined();
    expect(changed({ reasoning: 'max' })).toBeUndefined();
    expect(changed({ maxThinkingTokens: 4000 })).toBeUndefined();
    expect(changed({ fastMode: true })).toBeUndefined();
    expect(changed({ instructions: 'Be brief.' })).toBeUndefined();
    expect(changed({})).toBeDefined();
    // A reply saved without its settings cannot tell.
    expect(idleCompactPlan(chat(reply({ settings: undefined })), 200_000)).toBeUndefined();
  });

  it('leaves a fork alone until a reply of its own, since its source’s CLI holds the cache', () => {
    const fork = forkConversation(chat());
    expect(chatCache(fork)).toBeUndefined();
    expect(idleCompactPlan(fork, 200_000)).toBeUndefined();
  });

  it('never follows a user message, so nothing compacts twice', () => {
    const conversation = chat();
    conversation.messages.push({
      id: crypto.randomUUID(),
      role: 'user',
      idleCompact: true,
      blocks: [{ type: 'markdown', text: '/compact' }],
      status: 'complete',
      createdAt: new Date(at + 54 * minute).toISOString(),
    });
    expect(idleCompactPlan(conversation, 200_000)).toBeUndefined();
  });
});

describe('the turns a chat’s CLI began by itself', () => {
  // 2026-12-14: a reply's request at 12:30 left a chat the hour's cache, its CLI's turns for its
  // Monitor's events made requests until 13:17, and the chat compacted at 13:24, while its agent
  // still watched a pull request.
  const own = (change: Partial<OwnTurns> = {}): OwnTurns => ({
    running: false,
    requestedAt: at + 47 * minute,
    ttl: 3600,
    ...change,
  });

  it('refresh the cache with each of their requests', () => {
    expect(chatCache(chat(), own())).toEqual({
      at: at + 47 * minute,
      ttl: 3600,
      expiresAt: at + 107 * minute,
    });
    // A request that wrote nothing keeps the lifetime the reply's gave.
    expect(chatCache(chat(), own({ ttl: undefined }))?.ttl).toBe(3600);
    // Requests from before the reply's latest, or none yet, leave the reply's.
    expect(chatCache(chat(), own({ requestedAt: at - minute }))?.at).toBe(at);
    expect(chatCache(chat(), own({ requestedAt: undefined }))?.at).toBe(at);
  });

  it('leave only what their requests cached once one compacted the chat', () => {
    expect(chatCache(chat(), own({ compacted: true, requestedAt: undefined }))).toBeUndefined();
    expect(chatCache(chat(), own({ compacted: true }))?.at).toBe(at + 47 * minute);
    // After a /compact reply, what they cached is the chat's.
    expect(chatCache(chat(reply({ compact: true })), own())?.at).toBe(at + 47 * minute);
    expect(chatCache(chat(reply({ compact: true })), own({ ttl: undefined }))).toBeUndefined();
  });

  it('put idle compaction off until 54 minutes after the latest of them', () => {
    const plan = idleCompactPlan(chat(), 200_000, own())!;
    expect(plan.due).toBe(at + (47 + 54) * minute);
    expect(plan.until).toBe(at + (47 + 57) * minute);
    // The time the reply's request alone made it compact.
    expect(idleCompactDue(plan, at + 54 * minute)).toBe(false);
    expect(idleCompactPlan(chat(), 200_000, own({ requestedAt: undefined }))?.due).toBe(
      at + 54 * minute,
    );
  });

  it('keep a chat from compacting while its CLI works by itself, or once one compacted it', () => {
    expect(idleCompactPlan(chat(), 200_000, own({ running: true }))).toBeUndefined();
    expect(idleCompactPlan(chat(), 200_000, own({ compacted: true }))).toBeUndefined();
    // A request that kept the cache five minutes leaves none worth keeping.
    expect(idleCompactPlan(chat(), 200_000, own({ ttl: 300 }))).toBeUndefined();
  });
});
