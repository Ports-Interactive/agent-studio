import { describe, expect, it } from 'vitest';
import { claudeCosts, ownCosts, type CostedReply } from './claude-costs';
import type { Message } from './domain';

const MINUTE = 60_000;

/**
 * Replies of one chat as the app saved them, from what each really cost: `cli` says where a reply's
 * CLI took its total from, the chat's (`saved`), an older one (`older`) or nothing (`new`), and
 * `rest` how many minutes the chat rested before it. A reply on the CLI before it names none.
 */
function chat(
  steps: {
    own: number;
    cli?: 'saved' | 'older' | 'new';
    tokens?: number | null;
    rest?: number;
    /** Its time was recorded: how long its CLI took to be ready. */
    startup?: number;
    marked?: boolean;
    unknown?: boolean;
  }[],
) {
  let total = 0;
  let saved = 0;
  let at = Date.parse('2026-11-02T09:00:00Z');
  const replies = steps.map((step): CostedReply => {
    let cost = step.own;
    if (step.cli) {
      const began = step.cli === 'new' ? 0 : step.cli === 'older' ? saved : total;
      saved = began;
      total = began + step.own;
      cost = step.marked ? step.own : total;
    } else total += step.own;
    const start = at + (step.rest ?? 2) * MINUTE;
    at = start + 10 * MINUTE;
    return {
      cost: step.unknown ? null : cost,
      from: step.marked ? total - step.own : null,
      tokens: step.tokens === undefined ? step.own : step.tokens,
      start,
      end: at,
      startup: step.startup ?? null,
    };
  });
  return { replies, own: steps.map((step) => (step.unknown ? null : step.own)) };
}
function expectOwn({ replies, own }: ReturnType<typeof chat>) {
  const costs = ownCosts(replies);
  expect(costs.map((cost) => cost && Number(cost.toFixed(6)))).toEqual(own);
}

describe('what a Claude reply cost by itself', () => {
  it('keeps the costs of replies that shared one CLI', () => {
    const one = chat([{ own: 2, cli: 'new' }, { own: 5 }, { own: 1 }, { own: 8, rest: 20 }]);
    expectOwn(one);
    expect(ownCosts(one.replies)).toEqual(one.replies.map((reply) => reply.cost));
  });

  it('takes the total a resumed session brought from the reply that saved it again', () => {
    const night = chat([
      { own: 12, cli: 'new' },
      { own: 30 },
      { own: 4, cli: 'saved', rest: 600 },
      { own: 6 },
      { own: 9, cli: 'saved', rest: 900 },
    ]);
    // The first reply after each night saved the chat's whole cost so far: 46, then 61.
    expect(night.replies.map((reply) => reply.cost)).toEqual([12, 30, 46, 6, 61]);
    expectOwn(night);
  });

  it('reads an older total after a CLI that ended without saving, and none after a lost one', () => {
    expectOwn(
      chat([
        { own: 12, cli: 'new' },
        { own: 30 },
        { own: 20, cli: 'saved', rest: 600 },
        { own: 25 },
        { own: 7, cli: 'older', rest: 600 },
        { own: 3 },
      ]),
    );
    expectOwn(
      chat([
        { own: 12, cli: 'new' },
        { own: 30, rest: 1 },
        { own: 5, cli: 'new', rest: 700 },
      ]),
    );
  });

  it('leaves what sub-agents cost with the reply that ran them', () => {
    // Its own tokens cost $3 of its $40, while the chat had cost $30 before it: it ran on the CLI
    // the reply before it left, which its recorded start tells.
    expectOwn(
      chat([
        { own: 10, cli: 'new', startup: 4000 },
        { own: 20, startup: 0 },
        { own: 40, tokens: 3, startup: 2 },
        { own: 5, startup: 0 },
      ]),
    );
    // The same costs on a CLI that took seconds to start: the $30 are the chat's.
    expectOwn(
      chat([
        { own: 10, cli: 'new', startup: 4000 },
        { own: 20, startup: 0 },
        { own: 10, tokens: 3, cli: 'saved', startup: 5200 },
      ]),
    );
  });

  it('goes on past replies without a cost or a price', () => {
    expectOwn(
      chat([
        { own: 12, cli: 'new' },
        { own: 6, unknown: true },
        { own: 4, cli: 'saved', rest: 600 },
      ]),
    );
    expectOwn(
      chat([
        { own: 12, cli: 'new', tokens: null, startup: 3000 },
        { own: 30, tokens: null, startup: 0 },
        { own: 4, tokens: null, cli: 'saved', startup: 3000 },
      ]),
    );
  });

  it('trusts a cost saved with the total it was counted from, and counts later ones from it', () => {
    const marked = chat([
      { own: 12, cli: 'new', marked: true },
      { own: 30, marked: true },
      { own: 1, cli: 'saved', marked: true, tokens: 0.01, rest: 600 },
    ]);
    expect(marked.replies.map((reply) => reply.cost)).toEqual([12, 30, 1]);
    expect(marked.replies.map((reply) => reply.from)).toEqual([0, 12, 42]);
    expectOwn(marked);
    // An app of before the marks answered next.
    expectOwn(
      chat([
        { own: 12, cli: 'new', marked: true },
        { own: 30, marked: true },
        { own: 4, cli: 'saved', rest: 600 },
      ]),
    );
  });

  it('never charges less than nothing, nor takes a total back that the cost does not hold', () => {
    const costs = ownCosts(
      chat([
        { own: 50, cli: 'new' },
        { own: 3, cli: 'new', rest: 5000 },
        { own: 0, tokens: 0, cli: 'saved', rest: 5000 },
      ]).replies,
    );
    expect(costs[1]).toBeCloseTo(3);
    expect(costs.every((cost) => cost != null && cost >= 0)).toBe(true);
    expect(ownCosts([])).toEqual([]);
  });

  it('reads the replies of a chat by their messages', () => {
    const reply = (n: number, usage: Message['usage'], more: Partial<Message> = {}): Message => ({
      id: `m${n}`,
      role: 'assistant',
      status: 'complete',
      blocks: [],
      createdAt: new Date(Date.parse('2026-11-02T09:00:00Z') + n * 600 * MINUTE).toISOString(),
      durationMs: 10 * MINUTE,
      usage,
      ...more,
    });
    // A million cached, 100,000 fresh and 50,000 written tokens of Opus 5.5 cost $2.
    const tokens = { input: 1_100_000, cachedInput: 1_000_000, output: 50_000 };
    const used = (costUsd: number, model = 'claude-opus-5-5'): Message['usage'] => ({
      ...tokens,
      costUsd,
      model,
      scope: 'reply',
    });
    const messages: Message[] = [
      { ...reply(0, undefined), id: 'asked', role: 'user' },
      reply(0, used(2)),
      // Claude Code's line about a limit names no model: the reply's own name does.
      reply(1, used(4, '<synthetic>'), { modelName: 'Opus 5.5' }),
      // A running total saved before costs were each reply's, and a reply that reported none.
      reply(2, { ...used(99), scope: undefined }),
      reply(3, { input: null, scope: 'reply' }),
      // Fast mode costs twice as much.
      reply(4, used(8), {
        settings: { provider: 'claude', model: 'opus', fastMode: true } as Message['settings'],
      }),
    ];
    const costs = claudeCosts(messages);
    expect([...costs.keys()]).toEqual(['m0', 'm1', 'm4']);
    expect(costs.get('m0')).toBeCloseTo(2);
    expect(costs.get('m1')).toBeCloseTo(2);
    expect(costs.get('m4')).toBeCloseTo(4);
  });
});
