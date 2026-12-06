import { describe, expect, it } from 'vitest';
import {
  accountChanges,
  accountUsageSchema,
  chatSpend,
  earlierUsage,
  money,
  replyTokens,
  type AccountUsage,
} from './spend';
import { applyRunEvent, retainRunEvent } from './activity';
import {
  historyFor,
  initialWorkspace,
  restoreWorkspace,
  settingsFor,
  type Conversation,
  type Message,
  type RunEvent,
} from './domain';
import { emptyShared, mergeShared, sharedWorkspace } from './sync';

const reply = (usage?: Message['usage']): Message => ({
  id: crypto.randomUUID(),
  runId: crypto.randomUUID(),
  role: 'assistant',
  status: 'complete',
  blocks: [{ type: 'markdown', text: 'Done' }],
  createdAt: '2026-09-14',
  usage,
});
const chat = (provider: 'claude' | 'codex', messages: Message[]): Conversation => ({
  id: crypto.randomUUID(),
  title: 'Spend',
  createdAt: '2026-09-14',
  updatedAt: '2026-09-14',
  settings: { ...settingsFor(initialWorkspace().preferences), provider },
  messages,
});
const observed = (runId: string): AccountUsage => ({
  version: 1,
  revision: 2,
  runId,
  before: {
    checkedAt: 100,
    windows: [{ id: 'weekly', label: 'Weekly', resetsAt: 1000, usedPercent: 10 }],
    balance: 25,
    extraUsed: null,
    currency: null,
  },
  after: {
    checkedAt: 110,
    windows: [{ id: 'weekly', label: 'Weekly', resetsAt: 1000, usedPercent: 12 }],
    balance: 24.75,
    extraUsed: null,
    currency: null,
  },
});
describe('chat spend tracking', () => {
  it('sums Claude reply costs once, retaining zero and incomplete stopped replies', () => {
    const c = chat('claude', [
      reply({ input: 10, output: 2, costUsd: 0, scope: 'reply' }),
      reply({ input: 20, output: 4, costUsd: 0.5, scope: 'reply' }),
      { ...reply(), status: 'cancelled' },
    ]);
    expect(chatSpend(c)).toMatchObject({ input: 30, output: 6, cost: 0.5, partial: true });
    expect(chatSpend(chat('claude', [reply()]))).toMatchObject({ input: null, cost: null });
    // Older replies saved the session's running total: their tokens count, not their cost.
    const older = chatSpend(
      chat('claude', [
        reply({ input: 10, output: 2, costUsd: 0.2 }),
        reply({ input: 20, output: 4, costUsd: 0.5 }),
        reply({ input: 5, output: 1, costUsd: 0.1, scope: 'reply' }),
      ]),
    );
    expect(older).toMatchObject({ input: 35, output: 7, cost: 0.1, partial: true });
    // A reply on a CLI that went on from the chat's saved total counts its own part of it.
    const tokens = { input: 1_100_000, cachedInput: 1_000_000, output: 50_000 };
    const opus = { ...tokens, model: 'claude-opus-5-5', scope: 'reply' } as const;
    const night = chat('claude', [
      { ...reply({ ...opus, costUsd: 2 }), createdAt: '2026-11-02T18:00:00.000Z' },
      { ...reply({ ...opus, costUsd: 4 }), createdAt: '2026-11-03T09:00:00.000Z' },
    ]);
    expect(chatSpend(night)).toMatchObject({ input: 2_200_000, cost: 4, partial: false });
    expect(money(0)).toBe('$0.00');
    expect(money(0.0000001)).toBe('<$0.000001');
    expect(money(null)).toBe('Not reported');
  });
  it("sums scoped Codex replies' own counts but uses only the latest cumulative credit estimate", () => {
    // Scoped readings are the thread's running totals: the second reply added 15 and 2.
    const c = chat('codex', [
      reply({ input: 9999, output: 99 }),
      reply({ input: 10, output: 2, scope: 'reply', sessionCredits: 0.25 }),
      reply({ input: 25, output: 4, scope: 'reply', sessionCredits: 0.5, sessionCostUsd: 0 }),
    ]);
    expect(chatSpend(c)).toMatchObject({
      input: 25,
      output: 4,
      credits: 0.5,
      cost: 0,
      partial: true,
    });
    c.messages.push(reply());
    expect(chatSpend(c)).toMatchObject({ input: 25, credits: null, partial: true });
    expect(chatSpend(chat('codex', [reply({ input: 9999 })])).input).toBeNull();
  });
  it("takes a Codex reply's own counts where its runner kept them, a new thread's totals as they stand", () => {
    const messages = [
      reply({ input: 1000, cachedInput: 600, output: 50, scope: 'reply' }),
      reply({
        input: 1800,
        cachedInput: 1300,
        output: 90,
        scope: 'reply',
        own: { input: 800, cachedInput: 700, output: 40, reasoningOutput: 10 },
      }),
      // A copy that lost `own` on the way keeps the totals, counted from the reply before.
      reply({ input: 2500, cachedInput: 1900, output: 120, reasoningOutput: 30, scope: 'reply' }),
      // A thread that started again, as a rewound one does, counts from nothing.
      reply({ input: 300, cachedInput: 0, output: 20, scope: 'reply' }),
    ];
    const earlier = earlierUsage(messages);
    expect(messages.map((m) => replyTokens('codex', m.usage, earlier.get(m.id)))).toEqual([
      { input: 1000, output: 50, cachedInput: 600, reasoningOutput: null },
      { input: 800, output: 40, cachedInput: 700, reasoningOutput: 10 },
      { input: 700, output: 30, cachedInput: 600, reasoningOutput: 30 },
      { input: 300, output: 20, cachedInput: 0, reasoningOutput: null },
    ]);
    expect(chatSpend(chat('codex', messages))).toMatchObject({ input: 2800, output: 140 });
    // Claude's counts are each reply's own.
    expect(
      replyTokens('claude', { input: 5, output: 1, scope: 'reply' }, earlier.get(messages[3].id)),
    ).toMatchObject({ input: 5, output: 1 });
  });
  it('keeps account credit and extra usage changes signed, from readings in order', () => {
    const m = reply();
    m.accountUsage = observed(m.runId!);
    // How much of each limit a reply used is estimated apart (src/lib/limit-use.ts).
    expect(accountChanges(m)).toEqual([
      { label: 'Account credit balance', value: '-0.25 credits' },
    ]);
    m.accountUsage.before!.extraUsed = 10;
    m.accountUsage.before!.currency = 'USD';
    m.accountUsage.after!.extraUsed = 12.5;
    m.accountUsage.after!.currency = 'USD';
    expect(accountChanges(m)[1]).toEqual({ label: 'Account extra usage', value: '+$2.50' });
    m.accountUsage.after!.checkedAt = 99;
    expect(accountChanges(m)).toEqual([]);
    m.accountUsage.after = null;
    expect(accountChanges(m)).toEqual([]);
  });
  it('accepts only bounded, current-run observations and retains the final revision', () => {
    const m = reply();
    const final = observed(m.runId!);
    applyRunEvent(m, { kind: 'accountusage', accountUsage: final });
    applyRunEvent(m, {
      kind: 'accountusage',
      accountUsage: { ...final, revision: 1, after: null },
    });
    applyRunEvent(m, { kind: 'accountusage', accountUsage: observed(crypto.randomUUID()) });
    expect(m.accountUsage).toEqual(final);
    const events: RunEvent[] = [];
    retainRunEvent(events, { kind: 'accountusage', accountUsage: final });
    retainRunEvent(events, { kind: 'accountusage', accountUsage: { ...final, revision: 1 } });
    expect(events).toHaveLength(1);
    expect(events[0].accountUsage).toEqual(final);
    expect(
      accountUsageSchema.safeParse({ ...final, before: { ...final.before, balance: Infinity } })
        .success,
    ).toBe(false);
  });
  it('preserves observations and estimates through save, export and stale relay checkpoints, outside prompts', () => {
    const m = reply({ revision: 3, scope: 'reply', input: 500, sessionCredits: 0.25 });
    m.accountUsage = observed(m.runId!);
    const c = chat('codex', [m]);
    const workspace = initialWorkspace();
    workspace.conversations = [c];
    const restored = restoreWorkspace(JSON.parse(JSON.stringify(workspace)));
    expect(restored.conversations[0].messages[0].accountUsage).toEqual(m.accountUsage);
    expect(JSON.stringify(historyFor(c))).not.toContain('accountUsage');
    expect(JSON.stringify(historyFor(c))).not.toContain('sessionCredits');
    const base = emptyShared();
    const local = sharedWorkspace(workspace),
      remote = structuredClone(local);
    remote.conversations[0].messages[0].accountUsage = {
      ...m.accountUsage,
      revision: 1,
      after: null,
    };
    remote.conversations[0].messages[0].usage = { revision: 1, input: 100 };
    expect(mergeShared(base, local, remote).conversations[0].messages[0].accountUsage).toEqual(
      m.accountUsage,
    );
    expect(mergeShared(base, remote, local).conversations[0].messages[0].usage).toEqual(m.usage);
    applyRunEvent(m, { kind: 'usage', revision: 2, input: 200 });
    expect(m.usage?.sessionCredits).toBe(0.25);
    remote.conversations[0].messages[0].runId = crypto.randomUUID();
    expect(() => restoreWorkspace({ ...workspace, conversations: remote.conversations })).toThrow();
  });
});
