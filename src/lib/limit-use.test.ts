import { proxy } from 'svelte/internal/client';
import { describe, expect, it, vi } from 'vitest';
import type { TokenUsage } from './domain';
import type { Fleet } from './fleet';
import type { UsageSnapshot } from './usage';
import {
  accountKeys,
  changedLimitUse,
  createLimitEstimate,
  estimateLimitUse,
  keepUnchanged,
  limitRows,
  limitTotals,
  noLimitUse,
  shareLabel,
  windowShare,
  workedSeconds,
  type LimitPart,
  type LimitUse,
  type LimitUseEstimate,
  type ReplyRecord,
} from './limit-use';
import {
  codexRates,
  createReplyReader,
  geminiRates,
  inSlices,
  replyWaits,
  replyWeight,
  type ChatReplies,
} from './limit-replies';
import { createLimitThread, type LimitInput } from './limit-thread';

const labels: Record<string, string> = {
  five_hour: '5-hour',
  seven_day: 'Weekly',
  'fable-weekly': 'fable · Fable weekly',
};
type Limit = [id: string, usedPercent: number | null, resetsAt: string | number | null];
const point = (checkedAt: number, ...windows: Limit[]) => ({
  checkedAt,
  windows: windows.map(([id, usedPercent, resetsAt]) => ({
    id,
    label: labels[id] ?? id,
    usedPercent,
    resetsAt,
  })),
});
const WEEK = '2026-12-10T08:00:00.000Z';
let runs = 0;
const reply = (fields: Partial<ReplyRecord> & Pick<ReplyRecord, 'start'>): ReplyRecord => ({
  run: `run-${++runs}`,
  conversationId: 'chat-a',
  connectionId: 'c1',
  accountLabel: null,
  provider: 'claude',
  model: 'claude-opus-5-5',
  end: fields.start + 100,
  waits: [],
  timed: false,
  weight: 1,
  before: null,
  after: null,
  ...fields,
});
const fleet = {
  accounts: [
    { id: 'a1', provider: 'claude', name: 'Main ' },
    { id: 'a2', provider: 'claude', name: 'Other' },
  ],
  connections: [
    { id: 'c1', accountId: 'a1' },
    { id: 'c2', accountId: 'a1' },
    { id: 'c3', accountId: 'a2' },
  ],
} as unknown as Fleet;
const keys = accountKeys(fleet);
// Reads to the end without stopping.
const finish = <T>(reading: Generator<void, T>): T => {
  for (;;) {
    const step = reading.next();
    if (step.done) return step.value;
  }
};
const replyReader = () => {
  const read = createReplyReader();
  return (conversations: unknown, changed?: ReadonlySet<string>) =>
    finish(read(conversations, changed)).flatMap((chat) => chat.records);
};
const points = (estimate: LimitUseEstimate, run: string, window = 'seven_day') =>
  (estimate.byRun.get(run) ?? [])
    .filter((use) => use.window === window)
    .reduce((sum, use) => sum + use.percent, 0);
const chatPoints = (estimate: LimitUseEstimate, chat: string, window = 'seven_day') =>
  (estimate.byChat.get(chat) ?? [])
    .filter((use) => use.window === window)
    .reduce((sum, use) => sum + use.percent, 0);

describe('limit use estimate', () => {
  it('gives a reply running alone the climb its readings show, across reset jitter', () => {
    const r = reply({
      start: 1000,
      end: 1100,
      before: point(1000, ['five_hour', 10, '2026-12-06T15:00:00.000Z'], ['seven_day', 40, WEEK]),
      after: point(
        1100,
        ['five_hour', 12, '2026-12-06T14:59:59.530Z'],
        ['seven_day', 41, '2026-12-10T07:59:59.612Z'],
      ),
    });
    const estimate = estimateLimitUse([r], keys, [], 2000);
    const account = { account: 'claude:main', accountName: 'Main ' };
    expect(estimate.byRun.get(r.run)).toEqual([
      {
        ...account,
        window: 'five_hour',
        label: '5-hour',
        reset: Date.parse('2026-12-06T15:00:00.000Z'),
        percent: 2,
        alone: 2,
        left: 2,
      },
      {
        ...account,
        window: 'seven_day',
        label: 'Weekly',
        reset: Date.parse(WEEK),
        percent: 1,
        alone: 1,
        left: 1,
      },
    ]);
    expect(estimate.byChat.get('chat-a')).toEqual(estimate.byRun.get(r.run));
  });

  it('splits a climb between replies running side by side by what each cost', () => {
    const readings = {
      before: point(1000, ['seven_day', 10, WEEK]),
      after: point(1200, ['seven_day', 14, WEEK]),
    };
    const a = reply({ start: 1000, end: 1200, weight: 3, ...readings });
    const b = reply({ conversationId: 'chat-b', start: 1000, end: 1200, weight: 1, ...readings });
    const estimate = estimateLimitUse([a, b], keys, [], 2000);
    expect(points(estimate, a.run)).toBe(3);
    expect(points(estimate, b.run)).toBe(1);
    expect(estimate.byRun.get(a.run)![0].alone).toBe(0);
    expect(chatPoints(estimate, 'chat-b')).toBe(1);
  });

  it('spreads a climb over the readings where the share did not move', () => {
    const first = reply({
      start: 0,
      end: 100,
      before: point(0, ['seven_day', 10, WEEK]),
      after: point(100, ['seven_day', 10, WEEK]),
    });
    const second = reply({
      conversationId: 'chat-b',
      start: 100,
      end: 200,
      before: point(100, ['seven_day', 10, WEEK]),
      after: point(200, ['seven_day', 11, WEEK]),
    });
    const estimate = estimateLimitUse([first, second], keys, [], 1000);
    expect(points(estimate, first.run)).toBe(0.5);
    expect(points(estimate, second.run)).toBe(0.5);
  });

  it('counts a 5-hour window that starts during the reply', () => {
    const reset = '2026-12-06T20:00:00.000Z';
    const r = reply({
      start: 0,
      end: 300,
      before: point(0, ['five_hour', 0, null]),
      after: point(300, ['five_hour', 3, reset]),
    });
    const estimate = estimateLimitUse([r], keys, [], 1000);
    expect(estimate.byRun.get(r.run)).toMatchObject([{ percent: 3, reset: Date.parse(reset) }]);
  });

  it('starts a new window once the old one resets, leaving out what no reply used', () => {
    const old = reply({
      start: 1000,
      end: 1100,
      before: point(1000, ['five_hour', 80, 2000]),
      after: point(1100, ['five_hour', 82, 2000]),
    });
    const spanning = reply({
      conversationId: 'chat-b',
      start: 1900,
      end: 2100,
      before: point(1900, ['five_hour', 82, 2000]),
      after: point(2100, ['five_hour', 4, 20000]),
    });
    const later = reply({
      conversationId: 'chat-c',
      start: 2200,
      end: 2300,
      before: point(2200, ['five_hour', 9, 20000]),
      after: point(2300, ['five_hour', 11, 20000]),
    });
    const estimate = estimateLimitUse([old, spanning, later], keys, [], 3000);
    expect(estimate.byRun.get(old.run)).toMatchObject([{ percent: 2, reset: 2_000_000 }]);
    expect(estimate.byRun.get(spanning.run)).toMatchObject([{ percent: 4, reset: 20_000_000 }]);
    // The 5 points between 2100 and 2200 came while none of the account's replies ran.
    expect(estimate.byRun.get(later.run)).toMatchObject([{ percent: 2, reset: 20_000_000 }]);
  });

  it('goes on from what is left when the provider gives part of a window back', () => {
    const first = reply({
      start: 0,
      weight: 60,
      before: point(0, ['seven_day', 20, WEEK]),
      after: point(100, ['seven_day', 80, WEEK]),
    });
    // Half of it came back meanwhile.
    const second = reply({
      conversationId: 'chat-b',
      start: 1000,
      weight: 10,
      before: point(1000, ['seven_day', 40, WEEK]),
      after: point(1100, ['seven_day', 50, WEEK]),
    });
    const bar = { id: 'seven_day', resetsAt: WEEK };
    const left = (estimate: LimitUseEstimate, chat: string) =>
      windowShare(estimate.byChat.get(chat), 'claude:main', bar);
    let estimate = estimateLimitUse([first, second], keys, [], 2000);
    expect(points(estimate, first.run)).toBe(60);
    expect(points(estimate, second.run)).toBe(10);
    // The bar, at 50%, still holds half of the first chat's.
    expect(left(estimate, 'chat-a')).toBe(30);
    expect(left(estimate, 'chat-b')).toBe(10);
    // Then all of it came back, and a reply used less than a point since.
    const third = reply({
      conversationId: 'chat-c',
      start: 2000,
      weight: 0.5,
      before: point(2000, ['seven_day', 0, WEEK]),
      after: point(2100, ['seven_day', 0, WEEK]),
    });
    estimate = estimateLimitUse([first, second, third], keys, [], 3000);
    expect(chatPoints(estimate, 'chat-a')).toBe(60);
    expect(chatPoints(estimate, 'chat-b')).toBe(10);
    expect(points(estimate, third.run)).toBe(0.5);
    expect(['chat-a', 'chat-b', 'chat-c'].map((chat) => left(estimate, chat))).toEqual([0, 0, 0.5]);
  });

  it('counts a point once when a reading falls short of the one before', () => {
    const r = reply({
      start: 0,
      before: point(0, ['seven_day', 50, WEEK]),
      after: point(100, ['seven_day', 49, WEEK]),
    });
    const next = reply({
      start: 100,
      before: point(100, ['seven_day', 50, WEEK]),
      after: point(200, ['seven_day', 51, WEEK]),
    });
    expect(chatPoints(estimateLimitUse([r, next], keys, [], 1000), 'chat-a')).toBe(1);
  });

  it("gives a model's limit to that model's replies", () => {
    const readings = {
      before: point(0, ['seven_day', 10, WEEK], ['fable-weekly', 20, WEEK]),
      after: point(100, ['seven_day', 14, WEEK], ['fable-weekly', 22, WEEK]),
    };
    const fable = reply({ model: 'claude-fable-5-2', start: 0, weight: 1, ...readings });
    const opus = reply({ conversationId: 'chat-b', start: 0, weight: 3, ...readings });
    const estimate = estimateLimitUse([fable, opus], keys, [], 1000);
    expect(points(estimate, fable.run)).toBe(1);
    expect(points(estimate, opus.run)).toBe(3);
    expect(points(estimate, fable.run, 'fable-weekly')).toBe(2);
    expect(points(estimate, opus.run, 'fable-weekly')).toBe(0);
    expect(estimate.byRun.get(fable.run)!.find((use) => use.window === 'fable-weekly')!.label).toBe(
      'Fable weekly',
    );
  });

  it('names a window by days where an earlier reading gave its minutes', () => {
    const label = (name: string) => {
      const only = (checkedAt: number, usedPercent: number) => ({
        checkedAt,
        windows: [{ id: 'codex-primary', label: name, usedPercent, resetsAt: WEEK }],
      });
      const r = reply({ start: 0, before: only(0, 1), after: only(100, 3) });
      return estimateLimitUse([r], keys, [], 1000).byRun.get(r.run)![0].label;
    };
    expect(label('43200-minute')).toBe('30-day');
    expect(label('45-minute')).toBe('45-minute');
    expect(label('Weekly')).toBe('Weekly');
  });

  it('counts a copied reply once, and in every chat that holds it', () => {
    const original = reply({
      start: 0,
      before: point(0, ['seven_day', 10, WEEK]),
      after: point(100, ['seven_day', 12, WEEK]),
    });
    const fork = { ...original, conversationId: 'chat-fork' };
    const estimate = estimateLimitUse([original, fork], keys, [], 1000);
    expect(points(estimate, original.run)).toBe(2);
    expect(chatPoints(estimate, 'chat-a')).toBe(2);
    expect(chatPoints(estimate, 'chat-fork')).toBe(2);
  });

  it('weighs replies without a cost by how long they ran', () => {
    const unpriced = reply({
      start: 0,
      end: 300,
      weight: null,
      before: point(0, ['seven_day', 10, WEEK]),
      after: point(300, ['seven_day', 14, WEEK]),
    });
    const priced = reply({
      conversationId: 'chat-b',
      start: 200,
      end: 300,
      weight: 5,
      before: point(200, ['seven_day', 10, WEEK]),
      after: point(300, ['seven_day', 14, WEEK]),
    });
    const estimate = estimateLimitUse([unpriced, priced], keys, [], 1000);
    expect(points(estimate, unpriced.run)).toBe(3);
    expect(points(estimate, priced.run)).toBe(1);
  });

  it('estimates what built up since the share last moved at the recent rate', () => {
    const first = reply({
      start: 0,
      weight: 2,
      before: point(0, ['seven_day', 10, WEEK]),
      after: point(100, ['seven_day', 12, WEEK]),
    });
    const second = reply({
      conversationId: 'chat-b',
      start: 100,
      weight: 0.5,
      before: point(100, ['seven_day', 12, WEEK]),
      after: point(200, ['seven_day', 12, WEEK]),
    });
    let estimate = estimateLimitUse([first, second], keys, [], 1000);
    expect(points(estimate, first.run)).toBe(2);
    expect(points(estimate, second.run)).toBe(0.5);
    // Less than a point built up, or the share would have moved.
    estimate = estimateLimitUse([first, { ...second, weight: 3 }], keys, [], 1000);
    expect(points(estimate, second.run)).toBeCloseTo(0.99);
  });

  // Weekly windows of two accounts in turn, each with six replies one after another, Opus and
  // Fable alternately, each climbing `perDollar` points for each dollar it cost.
  const windows = (count: number, perDollar: (window: number, model: string) => number) => {
    const records: ReplyRecord[] = [];
    let t = 0;
    for (let w = 0; w < count; w++) {
      const reset = Date.parse('2026-11-01T08:00:00.000Z') + w * 7 * 86_400_000;
      let level = 0;
      for (let n = 0; n < 6; n++) {
        const model = n % 2 ? 'claude-fable-5-2' : 'claude-opus-5-5';
        const weight = 1 + (n % 3);
        const climb = weight * perDollar(w, model);
        records.push(
          reply({
            connectionId: w % 2 ? 'c3' : 'c1',
            conversationId: `chat-${w}-${n}`,
            model,
            start: t,
            end: t + 100,
            weight,
            before: point(t, ['seven_day', level, reset]),
            after: point(t + 100, ['seven_day', level + climb, reset]),
          }),
        );
        level += climb;
        t += 100;
      }
    }
    return {
      records,
      t,
      reset: (w: number) => Date.parse('2026-11-01T08:00:00.000Z') + w * 7 * 86_400_000,
    };
  };
  // An Opus and a Fable reply side by side, a dollar each, while the share climbs 3 points.
  const sideBySide = (t: number, reset: number) => {
    const readings = {
      before: point(t, ['seven_day', 0, reset]),
      after: point(t + 100, ['seven_day', 3, reset]),
    };
    return [
      reply({ conversationId: 'chat-opus', start: t, end: t + 100, weight: 1, ...readings }),
      reply({
        conversationId: 'chat-fable',
        model: 'claude-fable-5-2',
        start: t,
        end: t + 100,
        weight: 1,
        ...readings,
      }),
    ];
  };

  it('weighs each model line by what a unit of its cost used of the limit, across accounts', () => {
    // A dollar of Fable climbs 8 points where a dollar of Opus climbs 4.
    const { records, t, reset } = windows(12, (_, model) => (model.includes('fable') ? 8 : 4));
    const [opus, fable] = sideBySide(t, reset(12));
    // Then two Opus climbs in a window of the other account, and a Fable reply under a point.
    const opusFirst = reply({
      connectionId: 'c3',
      start: t + 200,
      before: point(t + 200, ['seven_day', 0, reset(13)]),
      after: point(t + 300, ['seven_day', 4, reset(13)]),
    });
    const opusSecond = reply({
      connectionId: 'c3',
      conversationId: 'chat-b',
      start: t + 300,
      before: point(t + 300, ['seven_day', 4, reset(13)]),
      after: point(t + 400, ['seven_day', 8, reset(13)]),
    });
    const pending = reply({
      connectionId: 'c3',
      conversationId: 'chat-c',
      model: 'claude-fable-5-2',
      start: t + 400,
      weight: 0.1,
      before: point(t + 400, ['seven_day', 8, reset(13)]),
      after: point(t + 500, ['seven_day', 8, reset(13)]),
    });
    const estimate = estimateLimitUse(
      [...records, opus, fable, opusFirst, opusSecond, pending],
      keys,
      [],
      t + 1000,
    );
    // Twice, held a little towards 1 by the prior.
    const weight = estimate.weights.get('claude seven_day')?.get('fable');
    expect(weight).toBeGreaterThan(1.85);
    expect(weight).toBeLessThan(2);
    expect(estimate.weights.get('claude seven_day')?.get('opus')).toBe(1);
    // Side by side, each Fable dollar takes twice the points of an Opus dollar.
    expect(points(estimate, fable.run)).toBeCloseTo((3 * weight!) / (1 + weight!));
    expect(points(estimate, opus.run)).toBeCloseTo(3 / (1 + weight!));
    // And what built up since the share last moved counts Fable's dollar at its weight.
    expect(points(estimate, pending.run)).toBeCloseTo(0.1 * weight! * 4);
    // The 5-hour limit of the same replies has nothing to fit.
    expect(estimate.weights.has('claude five_hour')).toBe(false);
  });

  it('keeps cost alone where the climbs show no difference between lines', () => {
    const { records, t, reset } = windows(12, () => 4);
    const [opus, fable] = sideBySide(t, reset(12));
    const estimate = estimateLimitUse([...records, opus, fable], keys, [], t + 1000);
    expect(estimate.weights.size).toBe(0);
    expect(points(estimate, opus.run)).toBe(1.5);
    expect(points(estimate, fable.run)).toBe(1.5);
  });

  it('keeps cost alone when weights fitted to earlier climbs did not predict later ones', () => {
    // Only the first window shows Fable taking more.
    const { records, t, reset } = windows(12, (w, model) =>
      w === 0 && model.includes('fable') ? 16 : 4,
    );
    const [opus, fable] = sideBySide(t, reset(12));
    const estimate = estimateLimitUse([...records, opus, fable], keys, [], t + 1000);
    expect(estimate.weights.size).toBe(0);
    expect(points(estimate, opus.run)).toBe(1.5);
    // Climbs that show a difference again are fitted again.
    const differ = windows(12, (_, model) => (model.includes('fable') ? 8 : 4));
    const again = estimateLimitUse(differ.records, keys, [], differ.t + 1000);
    expect(again.weights.get('claude seven_day')?.get('fable')).toBeGreaterThan(1.85);
  });

  it("reads a running reply's part from the account's latest reading", () => {
    const running = reply({
      start: 1000,
      end: null,
      weight: null,
      before: point(1000, ['seven_day', 10, WEEK]),
    });
    const snapshot = (connectionId: string, usedPercent: number): UsageSnapshot => ({
      connectionId,
      provider: 'claude',
      checkedAt: 1060,
      windows: [
        {
          id: 'seven_day',
          label: 'Weekly',
          usedPercent,
          resetsAt: WEEK,
          windowMinutes: 10080,
          model: null,
          bucket: 'claude',
        },
      ],
      context: null,
      detail: '',
    });
    const estimate = estimateLimitUse(
      [running],
      keys,
      [
        { connectionId: 'c2', provider: 'claude', snapshot: snapshot('c2', 13) },
        { connectionId: 'c3', provider: 'claude', snapshot: snapshot('c3', 90) },
      ],
      1100,
    );
    expect(points(estimate, running.run)).toBe(3);
  });

  it('never counts a reading that went back, or one of a window already over', () => {
    const r = reply({
      start: 0,
      before: point(0, ['five_hour', 50, 20000]),
      after: point(100, ['five_hour', 52, 20000]),
    });
    const stale = reply({
      conversationId: 'chat-b',
      start: 40,
      end: 50,
      before: point(40, ['five_hour', 49, 20000]),
      after: point(50, ['five_hour', 90, 2000]),
    });
    const estimate = estimateLimitUse([r, stale], keys, [], 1000);
    const uses = [...estimate.byRun.values()].flat();
    expect(uses.every((use) => use.reset === 20_000_000 && use.percent >= 0)).toBe(true);
    expect(uses.reduce((sum, use) => sum + use.percent, 0)).toBe(2);
  });

  it('leaves out of a climb the time a reply only waited', () => {
    const building = reply({
      start: 1000,
      end: 1200,
      weight: 2,
      waits: [[1000, 1100]],
      before: point(1000, ['seven_day', 10, WEEK]),
      after: point(1200, ['seven_day', 19, WEEK]),
    });
    const working = reply({ start: 1000, end: 1100, weight: 2 });
    const later = reply({
      start: 1100,
      end: 1200,
      weight: 1,
      before: point(1100, ['seven_day', 16, WEEK]),
    });
    const parts: LimitPart[] = [];
    const estimate = estimateLimitUse([building, working, later], keys, [], 2000, parts);
    // Six points climbed while one built, three while its whole cost ran beside half of it.
    expect(points(estimate, working.run)).toBe(6);
    expect(points(estimate, building.run)).toBe(2);
    expect(points(estimate, later.run)).toBe(1);
    expect(parts).toEqual([
      {
        record: working,
        window: 'seven_day',
        label: 'Weekly',
        from: 1000,
        to: 1100,
        percent: 6,
        cost: 2,
      },
      {
        record: building,
        window: 'seven_day',
        label: 'Weekly',
        from: 1100,
        to: 1200,
        percent: 2,
        cost: 2,
      },
      {
        record: later,
        window: 'seven_day',
        label: 'Weekly',
        from: 1100,
        to: 1200,
        percent: 1,
        cost: 1,
      },
    ]);
    // A climb while every reply there waited still goes to them, its cost there being none.
    const idle = reply({
      start: 1000,
      end: 1300,
      weight: 2,
      waits: [[1000, 1200]],
      before: point(1000, ['seven_day', 10, WEEK]),
      after: point(1300, ['seven_day', 12, WEEK]),
    });
    const read = reply({ start: 1100, end: 1100, before: point(1100, ['seven_day', 11, WEEK]) });
    expect(points(estimateLimitUse([idle, read], keys, [], 2000), idle.run)).toBe(2);
  });

  it('reads when a reply only waited from its recorded time', () => {
    const spent = { user: 20_000, commands: 50_000, thinking: 100_000, held: 10_000 };
    const kinds = ['thinking', 'commands', 'user', 'held'];
    const runs = [0, 60_000, 1, 50_000, 2, 20_000, 0, 40_000, 3, 10_000];
    const waits = replyWaits({ spent, timeline: { kinds, runs } }, 1000);
    expect(waits).toEqual([
      [1060, 1130],
      [1170, 1180],
    ]);
    const run = { start: 1000, end: 1180, waits };
    expect(workedSeconds(run, 1000, 1180)).toBe(100);
    expect(workedSeconds(run, 1100, 1150)).toBe(20);
    expect(workedSeconds(run, 1070, 1120)).toBe(0);
    expect(workedSeconds(run, 0, 1010)).toBe(10);
    expect(workedSeconds(run, 1200, 1300)).toBe(0);
    // Less than a minute in all, no order recorded, or no time recorded.
    expect(replyWaits({ spent: { commands: 59_000 }, timeline: { kinds, runs } }, 1000)).toEqual(
      [],
    );
    expect(replyWaits({ spent }, 1000)).toEqual([]);
    expect(replyWaits(undefined, 1000)).toEqual([]);
  });

  it('keeps accounts apart by agent and name, whichever computer connects them', () => {
    const windows = reply({
      start: 0,
      before: point(0, ['seven_day', 10, WEEK]),
      after: point(100, ['seven_day', 12, WEEK]),
    });
    const wsl = reply({ ...windows, run: 'run-wsl', connectionId: 'c2', conversationId: 'chat-b' });
    const other = reply({
      connectionId: 'c3',
      conversationId: 'chat-c',
      start: 0,
      before: point(0, ['seven_day', 70, WEEK]),
      after: point(100, ['seven_day', 75, WEEK]),
    });
    const estimate = estimateLimitUse([windows, wsl, other], keys, [], 1000);
    expect(points(estimate, windows.run)).toBe(1);
    expect(points(estimate, wsl.run)).toBe(1);
    expect(estimate.byRun.get(other.run)).toMatchObject([
      { account: 'claude:other', accountName: 'Other', percent: 5, alone: 5 },
    ]);
    expect(keys('gone', 'codex')).toEqual({ key: 'codex:gone', name: '' });
    // A removed connection's replies stay their account's, by the name each saved.
    expect(keys('gone', 'claude', 'Main')).toEqual({ key: 'claude:main', name: 'Main' });
    expect(keys('c3', 'claude', 'Main')).toEqual({ key: 'claude:other', name: 'Other' });
  });

  it('weighs a reply by its cost, or a Codex reply by the credits it used', () => {
    expect(replyWeight('claude', { costUsd: 1.5, scope: 'reply' })).toBe(1.5);
    expect(replyWeight('claude', { costUsd: 1.5, scope: 'session' })).toBeNull();
    // Codex's own estimate, where it reports one.
    expect(
      replyWeight('codex', {
        input: 1000,
        output: 100,
        replyCredits: 0.75,
        scope: 'reply',
        model: 'gpt-6.2-sol',
      }),
    ).toBe(0.75);
    // Otherwise its own tokens at its model's rates: GPT-6.2 Sol's 50, 2.5 and 250 credits a
    // million of fresh input, cached input and output.
    const sol = {
      input: 1_000_000,
      cachedInput: 800_000,
      output: 100_000,
      scope: 'reply' as const,
      model: 'GPT-6.2-Sol',
    };
    expect(replyWeight('codex', sol)).toBeCloseTo(10 + 2 + 25);
    expect(replyWeight('codex', sol, undefined, true)).toBeCloseTo(74);
    // Counted from the reply before it, whose running totals it carries on.
    const before = {
      input: 500_000,
      cachedInput: 400_000,
      output: 50_000,
      scope: 'reply' as const,
    };
    expect(replyWeight('codex', sol, before)).toBeCloseTo(5 + 1 + 12.5);
    expect(replyWeight('codex', { input: 1000, scope: 'reply' })).toBeNull();
    // A Gemini model nobody prices tells nothing.
    expect(replyWeight('gemini', { input: 1, output: 1, scope: 'reply' })).toBeNull();
  });

  it("prices a Gemini reply's own tokens at the Gemini API's list prices, whatever its scope", () => {
    // Gemini 4 Neon: $3, $0.15 and $15 a million of fresh input, cached input and output, the
    // input counted without its cached part.
    const counts = { input: 1_000_000, cachedInput: 2_000_000, output: 100_000 };
    const neon = { ...counts, model: 'gemini-4-neon' };
    expect(replyWeight('gemini', { ...neon, scope: 'reply' })).toBeCloseTo(3 + 0.3 + 1.5);
    // Saved by print mode, without a scope, and its model only in the reply's settings.
    expect(replyWeight('gemini', counts, undefined, false, 'gemini-4-neon-high')).toBeCloseTo(4.8);
    expect(replyWeight('gemini', { output: 1, model: 'gemini-4-neon' })).toBeNull();
    expect(replyWeight('gemini', undefined, undefined, false, 'gemini-4-neon')).toBeNull();
  });

  it('reads a Gemini reply print mode saved, without a scope or a model, at its price', () => {
    const records = replyReader()([
      {
        id: 'chat-g',
        settings: { provider: 'gemini', connectionId: 'g1', model: 'gemini-4-neon' },
        messages: [
          { id: 'u1', role: 'user', status: 'complete', createdAt: '2026-12-06T10:00:00.000Z' },
          {
            id: 'g-reply',
            runId: 'run-g',
            role: 'assistant',
            status: 'complete',
            createdAt: '2026-12-06T10:00:00.000Z',
            durationMs: 30_000,
            modelName: 'Gemini 4 Neon',
            usage: { input: 1_000_000, cachedInput: 2_000_000, output: 100_000 },
            settings: { provider: 'gemini', connectionId: 'g1', model: 'gemini-4-neon' },
          },
        ],
      },
    ]);
    expect(records).toHaveLength(1);
    expect(records[0].provider).toBe('gemini');
    expect(records[0].weight).toBeCloseTo(4.8);
  });

  it("prices Gemini models by Google's list, a newer one at its line's nearest version", () => {
    expect(geminiRates('gemini-4-carbon')).toEqual([4, 0.2, 20]);
    expect(geminiRates('gemini-4-hydrogen-low')).toEqual([1.5, 0.075, 7.5]);
    expect(geminiRates('Gemini 4 Neon')).toEqual([3, 0.15, 15]);
    expect(geminiRates('gemini-3.5-flash-lite-medium')).toEqual([0.3, 0.03, 2.5]);
    expect(geminiRates('gemini-3.7-flash')).toEqual([0.75, 0.075, 3.75]);
    expect(geminiRates('gemini-5-neon')).toEqual([3, 0.15, 15]);
    // No line to borrow a price from.
    expect(geminiRates('gemini-4-xenon')).toBeNull();
    expect(geminiRates('claude-opus-5-5')).toBeNull();
    expect(geminiRates(undefined)).toBeNull();
  });

  it("prices Codex models by the rate card, a newer one at its line's nearest version", () => {
    expect(codexRates('gpt-6.2-astra')).toEqual([200, 10, 1000]);
    expect(codexRates('GPT-6.1 Terra')).toEqual([25, 1.25, 125]);
    expect(codexRates('gpt-6.2-astra-law')).toEqual([200, 10, 1000]);
    expect(codexRates('gpt-6-sol')).toEqual([50, 5, 250]);
    expect(codexRates('gpt-6-luna')).toEqual([2.5, 0.25, 12.5]);
    expect(codexRates('gpt-5.3-codex-spark')).toEqual([43.75, 4.375, 350]);
    expect(codexRates('gpt-5.2')).toEqual([43.75, 4.375, 350]);
    expect(codexRates('gpt-6.3-astra')).toEqual([200, 10, 1000]);
    expect(codexRates('gpt-5.9-luna')).toEqual([2.5, 0.25, 12.5]);
    expect(codexRates('gpt-7-terra')).toEqual([25, 1.25, 125]);
    expect(codexRates('o4-mini')).toEqual([50, 2.5, 250]);
    expect(codexRates(undefined)).toEqual([50, 2.5, 250]);
  });

  it('weighs a Codex reply by what its own turn added, in Fast mode twice', () => {
    const read = replyReader();
    const observed = (runId: string, at: number) => ({
      version: 1,
      revision: 2,
      runId,
      before: point(at, ['seven_day', 10, WEEK]),
      after: point(at + 60, ['seven_day', 11, WEEK]),
    });
    const settings = { provider: 'codex', connectionId: 'c1', model: 'gpt-6.2-sol' };
    const first = {
      id: 'x1',
      runId: 'run-x1',
      role: 'assistant',
      status: 'complete',
      createdAt: '2026-12-06T10:00:00.000Z',
      usage: {
        input: 400_000,
        cachedInput: 0,
        output: 20_000,
        scope: 'reply',
        model: 'gpt-6.2-sol',
      },
      accountUsage: observed('run-x1', 1000),
      settings,
    };
    // Saved before replies kept their own counts: the thread's totals, which go on.
    const second = {
      id: 'x2',
      runId: 'run-x2',
      role: 'assistant',
      status: 'complete',
      createdAt: '2026-12-06T10:05:00.000Z',
      usage: {
        input: 1_400_000,
        cachedInput: 800_000,
        output: 60_000,
        scope: 'reply',
        model: 'gpt-6.2-sol',
      },
      accountUsage: observed('run-x2', 2000),
      settings: { ...settings, fastMode: true },
    };
    const conversations = [{ id: 'chat-x', settings, messages: [first, second] }];
    const records = read(conversations);
    expect(records.map((record) => record.weight)).toEqual([
      expect.closeTo(400_000 * 50e-6 + 20_000 * 250e-6),
      expect.closeTo(2 * (200_000 * 50e-6 + 800_000 * 2.5e-6 + 40_000 * 250e-6)),
    ]);
    // The reply before it changed, so it counts again.
    first.usage = { ...first.usage, input: 600_000 };
    expect(read(conversations)[1].weight).toBeCloseTo(
      2 * (0 * 50e-6 + 800_000 * 2.5e-6 + 40_000 * 250e-6),
    );
  });

  it("finds a chat's part of a bar's window and adds up its limits", () => {
    const main = { account: 'claude:main', accountName: 'Main' };
    const uses: LimitUse[] = [
      {
        ...main,
        window: 'seven_day',
        label: 'Weekly',
        reset: Date.parse(WEEK),
        percent: 1.5,
        alone: 1.5,
        left: 1.5,
      },
      {
        ...main,
        window: 'seven_day',
        label: 'Weekly',
        reset: Date.parse('2026-12-03T08:00:00.000Z'),
        percent: 4,
        alone: 0,
        left: 4,
      },
      {
        ...main,
        window: 'five_hour',
        label: '5-hour',
        reset: Date.parse('2026-12-06T15:00:00.000Z'),
        percent: 0.25,
        alone: 0.25,
        left: 0.25,
      },
      {
        account: 'claude:other',
        accountName: 'Other',
        window: 'seven_day',
        label: 'Weekly',
        reset: Date.parse(WEEK),
        percent: 2,
        alone: 2,
        left: 2,
      },
    ];
    expect(
      windowShare(uses, 'claude:main', { id: 'seven_day', resetsAt: '2026-12-10T07:59:59.530Z' }),
    ).toBe(1.5);
    expect(windowShare(uses, 'claude:main', { id: 'seven_day', resetsAt: null })).toBe(0);
    expect(windowShare(undefined, 'claude:main', { id: 'seven_day', resetsAt: WEEK })).toBe(0);
    expect(
      limitTotals(uses).map((total) => [
        total.accountName,
        total.label,
        total.percent,
        total.windows,
      ]),
    ).toEqual([
      ['Main', '5-hour', 0.25, 1],
      ['Main', 'Weekly', 5.5, 2],
      ['Other', 'Weekly', 2, 1],
    ]);
    expect(shareLabel(0.04)).toBe('<0.1%');
    expect(shareLabel(0.06)).toBe('≈ 0.1%');
    expect(shareLabel(2.44)).toBe('≈ 2.4%');
    expect(shareLabel(23.4)).toBe('≈ 23%');
    expect(limitRows(limitTotals(uses))).toEqual([
      { key: 'claude:main five_hour', label: '5-hour limit used · Main', value: '≈ 0.3%' },
      {
        key: 'claude:main seven_day',
        label: 'Weekly limit used · Main',
        value: '≈ 5.5%',
        title: 'Across 2 windows',
      },
      { key: 'claude:other seven_day', label: 'Weekly limit used · Other', value: '≈ 2%' },
    ]);
    expect(limitRows(limitTotals(uses.slice(0, 1)))[0].label).toBe('Weekly limit used');
  });

  it('reads replies from live conversations, again only when one changed', () => {
    const read = replyReader();
    const message = {
      id: 'm1',
      runId: 'run-read',
      role: 'assistant',
      status: 'complete',
      createdAt: '2026-12-06T10:00:00.000Z',
      durationMs: 60_000,
      usage: { costUsd: 0.5, scope: 'reply', model: 'Claude-Opus-5-5' },
      accountUsage: {
        version: 1,
        revision: 2,
        runId: 'run-read',
        before: point(1000, ['seven_day', 10, WEEK]),
        after: point(1060, ['seven_day', 11, WEEK]),
      },
      settings: { provider: 'claude', connectionId: 'c2', model: 'opus' },
      executionLabel: 'Main · Desktop / Windows',
    };
    const running = {
      id: 'm2',
      role: 'assistant',
      status: 'running',
      createdAt: '2026-12-06T10:05:00.000Z',
    };
    const conversations = [
      {
        id: 'chat-a',
        settings: { provider: 'claude', connectionId: 'c1', model: 'opus' },
        messages: [
          { id: 'u1', role: 'user', status: 'complete', createdAt: '2026-12-06T10:00:00.000Z' },
          message,
          {
            id: 'm0',
            role: 'assistant',
            status: 'complete',
            createdAt: '2026-12-06T09:00:00.000Z',
          },
          running,
        ],
      },
    ];
    const first = read(conversations);
    expect(first).toEqual([
      {
        run: 'run-read',
        conversationId: 'chat-a',
        connectionId: 'c2',
        accountLabel: 'Main',
        provider: 'claude',
        model: 'claude-opus-5-5',
        start: 1000,
        end: 1060,
        waits: [],
        timed: false,
        weight: 0.5,
        before: message.accountUsage.before,
        after: message.accountUsage.after,
      },
      {
        run: 'm2',
        conversationId: 'chat-a',
        connectionId: 'c1',
        accountLabel: null,
        provider: 'claude',
        model: 'opus',
        start: Date.parse('2026-12-06T10:05:00.000Z') / 1000,
        end: null,
        waits: [],
        timed: false,
        weight: null,
        before: null,
        after: null,
      },
    ]);
    expect(read(conversations)[0]).toBe(first[0]);
    message.accountUsage = { ...message.accountUsage, after: point(1090, ['seven_day', 12, WEEK]) };
    const second = read(conversations);
    expect(second[0]).not.toBe(first[0]);
    expect(second[0].end).toBe(1090);
    expect(second[1]).toBe(first[1]);
    // A running reply's usage, replaced at each request, changes nothing the estimate reads.
    message.usage = { ...message.usage, model: 'claude-opus-5-5' };
    expect(read(conversations)[0]).toBe(second[0]);
  });

  it('reads a reply without account readings only when its cost is known', () => {
    const answered = (id: string, usage: TokenUsage) => ({
      id,
      role: 'assistant',
      status: 'complete',
      createdAt: '2026-12-06T10:00:00.000Z',
      durationMs: 60_000,
      usage,
      settings: { provider: 'claude', connectionId: 'c1', model: 'opus' },
    });
    const start = Date.parse('2026-12-06T10:00:00.000Z') / 1000;
    expect(
      replyReader()([
        {
          id: 'chat-a',
          messages: [
            answered('priced', { input: 10, costUsd: 1, scope: 'reply' }),
            // As an imported chat's replies save theirs.
            answered('imported', { input: 10, scope: 'reply' }),
          ],
        },
      ]),
    ).toMatchObject([
      { run: 'priced', start, end: start + 60, weight: 1, before: null, after: null },
    ]);
  });

  it('counts what each Claude reply of a live chat cost by itself', () => {
    const read = replyReader();
    // A million cached, 100,000 fresh and 50,000 written tokens of Opus 5.5 cost $2.
    const used = (costUsd: number, model = 'claude-opus-5-5'): TokenUsage => ({
      input: 1_100_000,
      cachedInput: 1_000_000,
      output: 50_000,
      costUsd,
      model,
      scope: 'reply',
    });
    const answered = (id: string, createdAt: string, usage: TokenUsage) => ({
      id,
      role: 'assistant',
      status: 'complete',
      createdAt,
      durationMs: 60_000,
      modelName: 'Opus 5.5',
      usage,
      settings: { provider: 'claude', connectionId: 'c1', model: 'opus' },
    });
    const first = answered('m1', '2026-11-02T10:00:00.000Z', used(2));
    // Answered the next day by a CLI that went on from the chat's total, and by the same one.
    const second = answered('m2', '2026-11-03T10:00:00.000Z', used(4, '<synthetic>'));
    const third = answered('m3', '2026-11-03T10:05:00.000Z', used(2));
    const chats = [
      { id: 'chat-a', settings: { provider: 'claude' }, messages: [first, second, third] },
    ];
    const records = read(chats);
    expect(records.map((record) => record.weight)).toEqual([2, 2, 2]);
    // Claude Code's own messages name no model: the reply's name does.
    expect(records[1].model).toBe('opus 5.5');
    const again = read(chats);
    expect(again.every((record, n) => record === records[n])).toBe(true);
    // Worked out again once one of them says more: this one was counted from a total.
    second.usage = { ...used(4), costFrom: 3 };
    expect(read(chats).map((record) => record.weight)).toEqual([2, 4, 2]);
    expect(read(chats)[0]).toBe(records[0]);
    expect(read(chats)[2]).toBe(records[2]);
  });

  it('keeps the parts of an earlier estimate that stayed the same', () => {
    const first = reply({
      start: 0,
      before: point(0, ['seven_day', 10, WEEK]),
      after: point(100, ['seven_day', 12, WEEK]),
    });
    const second = reply({
      conversationId: 'chat-b',
      start: 1000,
      before: point(1000, ['seven_day', 12, WEEK]),
      after: point(1100, ['seven_day', 13, WEEK]),
    });
    const earlier = estimateLimitUse([first, second], keys, [], 2000);
    const third = reply({
      conversationId: 'chat-b',
      start: 2000,
      before: point(2000, ['seven_day', 13, WEEK]),
      after: point(2100, ['seven_day', 15, WEEK]),
    });
    const next = keepUnchanged(earlier, estimateLimitUse([first, second, third], keys, [], 3000));
    expect(next.byRun.get(first.run)).toBe(earlier.byRun.get(first.run));
    expect(next.byRun.get(second.run)).toBe(earlier.byRun.get(second.run));
    expect(next.byChat.get('chat-a')).toBe(earlier.byChat.get('chat-a'));
    expect(chatPoints(next, 'chat-b')).toBe(3);
  });
});

describe('limit use estimate, kept off the window', () => {
  // Chats as the page holds them, in Svelte state: each reply costs a dollar and uses a point.
  const saved = (id: string, ...starts: number[]) => ({
    id,
    settings: { provider: 'claude', connectionId: 'c1', model: 'opus' },
    messages: starts.map((start) => ({
      id: `${id}-${start}`,
      runId: `${id}-${start}`,
      role: 'assistant',
      status: 'complete',
      createdAt: new Date(start * 1000).toISOString(),
      usage: { costUsd: 1, costFrom: 0, scope: 'reply', model: 'claude-opus-5-5' },
      accountUsage: {
        before: point(start, ['seven_day', start / 100, WEEK]),
        after: point(start + 100, ['seven_day', start / 100 + 1, WEEK]),
      },
    })),
  });
  const ids = (chats: ChatReplies[]) => chats.map(({ id, records }) => [id, records.length]);
  const input = (chats: ChatReplies[]): LimitInput => ({
    chats,
    accounts: fleet,
    live: [],
    now: 9000,
  });

  it('reads only the chats that changed, and those it never read', () => {
    const read = createReplyReader();
    const list = proxy([saved('a', 100), saved('b', 200), saved('c', 300)]);
    const looked: string[] = [];
    const reading = (changed?: Set<string>) => {
      looked.length = 0;
      const chats = list.map((chat) => chat.id);
      const steps = read(list, changed);
      // Each stop follows a chat that was looked at.
      for (;;) {
        const step = steps.next();
        if (step.done) return step.value;
        looked.push(chats[looked.length]);
      }
    };
    const first = reading();
    expect(looked).toHaveLength(3);
    expect(ids(first)).toEqual([
      ['a', 1],
      ['b', 1],
      ['c', 1],
    ]);
    const none = reading(new Set());
    expect(looked).toHaveLength(0);
    expect(none.every((chat, n) => chat === first[n])).toBe(true);
    // Named, but none of its replies changed.
    expect(reading(new Set(['b']))[1]).toBe(first[1]);
    expect(looked).toHaveLength(1);
    list[1].messages.push(...saved('b', 400).messages);
    list.unshift(saved('d', 500));
    const second = reading(new Set(['b']));
    expect(looked).toHaveLength(2);
    expect(ids(second)).toEqual([
      ['d', 1],
      ['a', 1],
      ['b', 2],
      ['c', 1],
    ]);
    expect(second[1]).toBe(first[0]);
    expect(second[2].records[0]).toBe(first[1].records[0]);
    // A chat that another took the place of, as when a sync brings one, and one that is gone.
    list[1] = saved('a', 100, 600);
    list.pop();
    expect(ids(reading(new Set()))).toEqual([
      ['d', 1],
      ['a', 2],
      ['b', 2],
    ]);
    expect(looked).toHaveLength(1);
  });

  it('lets the window go on while it reads every chat', async () => {
    const read = createReplyReader();
    const list = proxy([saved('a', 100), saved('b', 200), saved('c', 300)]);
    let now = 0;
    const clock = vi.spyOn(performance, 'now').mockImplementation(() => (now += 4));
    try {
      const reading = inSlices(read(list));
      // Chats that come and go meanwhile wait for the next reading.
      list.unshift(saved('d', 400));
      list.pop();
      expect(ids((await reading)!)).toEqual([
        ['a', 1],
        ['b', 1],
        ['c', 1],
      ]);
      expect(ids((await inSlices(read(list)))!)).toEqual([
        ['d', 1],
        ['a', 1],
        ['b', 1],
      ]);
      // One that is no longer wanted ends at its next stop, and the next reads what it left.
      expect(await inSlices(read(list, new Set(['d', 'a', 'b'])), () => false)).toBeUndefined();
      expect(ids((await inSlices(read(list, new Set())))!)).toEqual([
        ['d', 1],
        ['a', 1],
        ['b', 1],
      ]);
    } finally {
      clock.mockRestore();
    }
  });

  it('comes to the same from what changed as from every reply', () => {
    const work = createLimitEstimate();
    const held = new Map<string, ReplyRecord[]>();
    let estimate: LimitUseEstimate = noLimitUse;
    const step = (now: number, ...chats: [string, ReplyRecord[] | null][]) => {
      for (const [chat, records] of chats)
        if (records) held.set(chat, records);
        else held.delete(chat);
      const changes = work({
        changed: chats,
        order: [...held.keys()],
        accounts: fleet,
        live: [],
        now,
      });
      estimate = changedLimitUse(estimate, structuredClone(changes));
      const whole = estimateLimitUse([...held.values()].flat(), keys, [], now);
      expect(estimate.byRun).toEqual(whole.byRun);
      expect(estimate.byChat).toEqual(whole.byChat);
      expect(estimate.weights).toEqual(whole.weights);
      return changes;
    };
    const used = (chat: string, start: number, from: number, to: number) =>
      reply({
        run: `${chat}-${start}`,
        conversationId: chat,
        start,
        end: start + 100,
        before: point(start, ['seven_day', from, WEEK]),
        after: point(start + 100, ['seven_day', to, WEEK]),
      });
    const a = [used('chat-a', 1000, 10, 12)];
    const b = [used('chat-b', 2000, 12, 15)];
    expect(step(5000, ['chat-a', a], ['chat-b', b]).runs).toHaveLength(2);
    // Nothing moved.
    expect(step(5001)).toMatchObject({ runs: [], chats: [] });
    // One more reply changes its own chat alone.
    const more = step(6000, ['chat-b', [...b, used('chat-b', 3000, 15, 16)]]);
    expect(more.runs.map(([run]) => run)).toEqual(['chat-b-3000']);
    expect(more.chats.map(([chat]) => chat)).toEqual(['chat-b']);
    // A chat that is gone takes its estimate along.
    expect(step(7000, ['chat-a', null]).chats).toEqual([['chat-a', null]]);
    expect(estimate.byRun.has('chat-a-1000')).toBe(false);
  });

  // A thread: it takes copies, and answers later.
  class Thread {
    static started: Thread[] = [];
    onmessage: ((event: { data: unknown }) => void) | null = null;
    onmessageerror: (() => void) | null = null;
    onerror: ((event: { preventDefault(): void }) => void) | null = null;
    sent: Parameters<ReturnType<typeof createLimitEstimate>>[0][] = [];
    ended = false;
    work = createLimitEstimate();
    constructor() {
      Thread.started.push(this);
    }
    postMessage(change: (typeof this.sent)[number]) {
      const copy = structuredClone(change);
      this.sent.push(copy);
      queueMicrotask(() => this.onmessage?.({ data: structuredClone(this.work(copy)) }));
    }
    terminate() {
      this.ended = true;
    }
  }
  const threads = async (test: () => Promise<void>) => {
    Thread.started = [];
    vi.stubGlobal('Worker', Thread);
    try {
      await test();
    } finally {
      vi.unstubAllGlobals();
    }
  };

  it('hands the thread the replies that changed and takes what changed of the estimate', () =>
    threads(async () => {
      const told: LimitUseEstimate[] = [];
      const thread = createLimitThread((estimate) => told.push(estimate));
      const read = createReplyReader();
      const list = proxy([saved('a', 100), saved('b', 200)]);
      thread.update(input(finish(read(list))));
      expect(told).toHaveLength(0);
      await Promise.resolve();
      expect(chatPoints(told[0], 'a')).toBe(1);
      expect(chatPoints(told[0], 'b')).toBe(1);
      // Only what changed goes there, and nothing is told while the estimate stays the same.
      thread.update(input(finish(read(list, new Set()))));
      await Promise.resolve();
      expect(told).toHaveLength(1);
      list[1].messages.push(...saved('b', 300).messages);
      list.splice(0, 1);
      thread.update(input(finish(read(list, new Set(['b'])))));
      await Promise.resolve();
      const [{ sent }] = Thread.started;
      expect(sent.map((change) => change.changed.map(([id]) => id))).toEqual([
        ['a', 'b'],
        [],
        ['b', 'a'],
      ]);
      expect(sent[2].changed[1][1]).toBeNull();
      expect(told[1].byChat.has('a')).toBe(false);
      expect(chatPoints(told[1], 'b')).toBe(2);
      // Another workspace starts with none of it.
      const [first] = Thread.started;
      thread.update(input(finish(read(list, new Set(['b'])))));
      thread.clear();
      await Promise.resolve();
      expect(first.ended).toBe(true);
      expect(told).toHaveLength(3);
      expect(told[2].byChat.size).toBe(0);
      thread.update(input(finish(read([saved('z', 100)]))));
      await Promise.resolve();
      expect(Thread.started).toHaveLength(2);
      expect([...told[3].byChat.keys()]).toEqual(['z']);
    }));

  it('works the estimate out in the window where no thread runs', () =>
    threads(async () => {
      const told: LimitUseEstimate[] = [];
      const read = createReplyReader();
      const chats = finish(read([saved('a', 100)]));
      vi.stubGlobal('Worker', undefined);
      const alone = createLimitThread((estimate) => told.push(estimate));
      alone.update(input(chats));
      expect(chatPoints(told[0], 'a')).toBe(1);
      alone.update(input([...chats, ...finish(read([saved('b', 200)]))]));
      expect(chatPoints(told[1], 'b')).toBe(1);
      // A thread that fails, as one whose file is gone does, leaves its work to the window.
      vi.stubGlobal('Worker', Thread);
      told.length = 0;
      const thread = createLimitThread((estimate) => told.push(estimate));
      thread.update(input(chats));
      const [failed] = Thread.started;
      failed.onerror?.({ preventDefault() {} });
      expect(failed.ended).toBe(true);
      expect(chatPoints(told[0], 'a')).toBe(1);
      await Promise.resolve();
      thread.update(input([...chats, ...finish(read([saved('b', 200)]))]));
      expect(told).toHaveLength(2);
      expect(chatPoints(told[1], 'b')).toBe(1);
      expect(Thread.started).toHaveLength(1);
    }));
});
