import { describe, expect, it, vi } from 'vitest';
import {
  contextPace,
  expectedBy,
  forecastWarning,
  limitTitle,
  paceSentence,
  paceWords,
  quotaPace,
  wholeShare,
} from './pace';
import { contextFor, type LimitWindow, type UsageSnapshot } from './usage';
import { initialWorkspace, settingsFor, type Conversation } from './domain';
import { automaticModel } from './models';

const now = Date.parse('2026-09-08T12:00:00Z');
const window: LimitWindow = {
  id: '5h',
  label: '5-hour',
  bucket: 'claude',
  model: null,
  usedPercent: 70,
  resetsAt: (now + 2.5 * 3_600_000) / 1000,
  windowMinutes: 300,
};
const snapshot: UsageSnapshot = {
  provider: 'claude',
  checkedAt: now / 1000,
  windows: [window],
  context: null,
  detail: '',
};
const settings = {
  ...settingsFor(initialWorkspace().preferences),
  provider: 'claude' as const,
  model: 'haiku',
};
function chat(readings: (number | null)[]): Conversation {
  return {
    id: crypto.randomUUID(),
    settings,
    title: 'Pace fixture',
    createdAt: '',
    updatedAt: '',
    messages: readings.map((n) => ({
      id: crypto.randomUUID(),
      role: 'assistant',
      status: 'complete',
      createdAt: '',
      settings,
      blocks: [{ type: 'markdown', text: 'A measured reply.' }],
      usage: {
        contextInput: n,
        input: 999999,
        output: 100,
        contextWindow: 100000,
        model: 'claude-haiku',
      },
    })),
  };
}
const health = (c: Conversation, draft = '') =>
  contextPace(c, settings, contextFor(c, settings, draft, automaticModel));

describe('quota pace', () => {
  it('compares what is used with what is expected by now and says what is left', () => {
    for (const [used, state, words] of [
      [30, 'under', '20% under'],
      [45, 'on-pace', 'on pace'],
      [55, 'on-pace', 'on pace'],
      [56, 'over', '6% over'],
      [100, 'used-up', 'used up'],
    ] as const) {
      const pace = quotaPace({ ...window, usedPercent: used }, snapshot, now);
      expect(pace.state).toBe(state);
      expect(paceWords(used, pace)).toBe(words);
    }
    expect(quotaPace(window, snapshot, now)).toMatchObject({
      state: 'over',
      expectedPercent: 50,
      allowance: 12,
      allowanceUnit: 'hour',
      tone: 'watch',
    });
    const week = {
      ...window,
      model: 'fable',
      windowMinutes: 10080,
      usedPercent: 50,
      resetsAt: new Date(now + 5 * 86_400_000).toISOString(),
    };
    expect(quotaPace(week, snapshot, now)).toMatchObject({
      state: 'over',
      allowance: 10,
      allowanceUnit: 'day',
    });
  });
  it('shares a limit longer than a day out by day, each ending at its reset’s time of day', () => {
    const day = 86_400_000;
    // Halfway through a week: the reset is 3.5 days away, so today is the fourth of seven days
    // and ends 12 hours from now, when the shares of four days add up to 57.1%.
    const week = (used: number, resetIn = 3.5 * day): LimitWindow => ({
      ...window,
      id: 'week',
      label: 'Weekly',
      windowMinutes: 10080,
      usedPercent: used,
      resetsAt: (now + resetIn) / 1000,
    });
    const pace = quotaPace(week(50), snapshot, now);
    expect(pace).toMatchObject({
      state: 'on-pace',
      guide: { daily: true, until: now + 12 * 3_600_000 },
      allowance: 12.5,
      allowanceUnit: 'day',
    });
    expect(pace.guide!.from).toBeCloseTo(300 / 7, 8);
    expect(pace.expectedPercent).toBeCloseTo(400 / 7, 8);
    // Anywhere between the earlier days' shares and today's is on pace, however little or much of
    // today has passed, by the whole numbers one reads.
    for (const [used, state] of [
      [42.4, 'under'],
      [42.8, 'on-pace'],
      [43, 'on-pace'],
      [57, 'on-pace'],
      [57.4, 'on-pace'],
      [58, 'over'],
      [100, 'used-up'],
    ] as const)
      expect(quotaPace(week(used), snapshot, now).state).toBe(state);
    // A night without use costs nothing: ten hours later the same reading still stands where the
    // day left it, where a clock that never sleeps would have expected 6 points more.
    const later = now + 10 * 3_600_000;
    const night = quotaPace(week(57), { ...snapshot, checkedAt: later / 1000 }, later);
    expect(night.state).toBe('on-pace');
    expect(night.expectedPercent).toBeCloseTo(400 / 7, 8);
    expect(paceSentence(60, quotaPace(week(60), snapshot, now))).toBe('3% over pace');
    // The report of 2026-11-28: 75% used with less than a day to go is short of the earlier
    // days' shares, and all that is left is today's.
    const last = quotaPace(week(75, 20 * 3_600_000), snapshot, now);
    expect(last).toMatchObject({
      state: 'under',
      expectedPercent: 100,
      allowance: 25,
      allowanceUnit: 'day',
      guide: { until: now + 20 * 3_600_000 },
    });
    expect(paceWords(75, last)).toBe('25% under');
    // The first day of a week, from its very start.
    expect(quotaPace(week(10, 7 * day), snapshot, now)).toMatchObject({
      state: 'on-pace',
      guide: { from: 0 },
      allowance: 90 / 7,
    });
    expect(quotaPace(week(15, 7 * day), snapshot, now).state).toBe('over');
  });
  it('never says of two numbers that read alike that one is over or under the other', () => {
    // A seventh of a week is no whole number, and a provider reports whole ones.
    const day = 86_400_000;
    for (let left = 1; left <= 7; left++)
      for (let used = 0; used < 100; used++) {
        const limit = {
          ...window,
          windowMinutes: 10080,
          usedPercent: used,
          resetsAt: (now + (left - 0.5) * day) / 1000,
        };
        const pace = quotaPace(limit, snapshot, now);
        const [from, to] = [pace.guide!.from, pace.guide!.to].map(Math.round);
        expect([left, used, pace.state]).toEqual([
          left,
          used,
          used > to ? 'over' : used < from ? 'under' : 'on-pace',
        ]);
        if (pace.state !== 'on-pace')
          expect(paceWords(used, pace)).toBe(`${Math.abs(used - to)}% ${pace.state}`);
      }
    expect([99.4, 99.7, 100, 0.4].map(wholeShare)).toEqual([99, 99, 100, 0]);
  });
  it('says as one points at it what is used, what is expected and by when, and the reset', () => {
    const day = 86_400_000;
    const week = { ...window, windowMinutes: 10080, resetsAt: (now + 3.5 * day) / 1000 };
    const title = (used: number, old = false) => {
      const limit = { ...week, usedPercent: used };
      return limitTitle(limit, quotaPace(limit, snapshot, now), now, old);
    };
    expect(title(63)).toMatch(
      /^63% used, 57% expected by [^,]+, 6% over pace\. Resets \S+ \d\d:\d\d\.$/,
    );
    expect(title(50)).toMatch(/^50% used, 57% expected by .+, on pace\. Resets /);
    expect(title(100)).toMatch(/^100% used, 57% expected by [^,]+, used up\. Resets /);
    expect(title(63, true)).toMatch(/^Last reported 63% used\. Resets /);
    // One used up as it was read last is only what it was, as any other.
    expect(title(100, true)).toMatch(/^Last reported 100% used\. Resets /);
    // Whatever the language, the sentence ends once: a month's short name can end with a dot.
    const month = { usedPercent: 63, resetsAt: new Date(now + 20 * 86_400_000).toISOString() };
    const shown = vi
      .spyOn(Date.prototype, 'toLocaleDateString')
      .mockImplementation(() => '2 de jan.');
    expect(limitTitle(month, quotaPace({ ...week, ...month }, snapshot, now), now)).toBe(
      '63% used. Resets 2 de jan.',
    );
    shown.mockRestore();
    expect(limitTitle(window, quotaPace(window, snapshot, now), now)).toMatch(
      /^70% used, 50% expected by now, 20% over pace\. Resets /,
    );
    expect(limitTitle({ ...window, resetsAt: null }, quotaPace(window, undefined, now), now)).toBe(
      '70% used. Reset time not reported.',
    );
    expect(
      limitTitle({ ...window, usedPercent: null }, quotaPace(window, undefined, now), now),
    ).toBe('Checking usage');
    // The end of today's share is named by its time today, else by its day too.
    const { guide } = quotaPace({ ...week, usedPercent: 50 }, snapshot, now);
    expect(expectedBy({ guide }, guide!.until!)).toMatch(/^by \d\d:\d\d$/);
    expect(expectedBy({ guide }, guide!.until! - 2 * day)).toMatch(/^by \S+ \d\d:\d\d$/);
  });
  it('aligns the comparison to the reading', () => {
    expect(quotaPace(window, snapshot, now + 120000).expectedPercent).toBe(50);
    const early = { ...window, usedPercent: 20, resetsAt: (now + 4.9 * 3_600_000) / 1000 };
    expect(quotaPace(early, snapshot, now).state).toBe('over');
    const first = { ...window, usedPercent: 0, resetsAt: (now + 5 * 3_600_000) / 1000 };
    expect(quotaPace(first, snapshot, now)).toMatchObject({ state: 'on-pace', allowance: 20 });
  });
  it('never gives a reassuring pace for missing, stale, failed, or invalid readings', () => {
    expect(quotaPace(window, undefined, now).state).toBe('unknown');
    expect(quotaPace(window, snapshot, now, true).state).toBe('unknown');
    expect(quotaPace(window, snapshot, now + 180001).state).toBe('unknown');
    // Nothing left is used up, whatever is known of its reset.
    const spent = { ...window, usedPercent: 100, resetsAt: null };
    const without = quotaPace(spent, snapshot, now);
    expect(without).toMatchObject({ state: 'used-up', tone: 'danger', expectedPercent: null });
    expect(limitTitle(spent, without, now)).toBe('100% used, used up. Reset time not reported.');
    expect(quotaPace(spent, snapshot, now + 180001).state).toBe('unknown');
    // Once its reset is due, a reading taken since that still has it tells nothing.
    const due = { ...spent, resetsAt: now / 1000 - 10, checkedAt: now / 1000 - 5 };
    expect(quotaPace(due, snapshot, now).state).toBe('unknown');
    for (const changed of [
      { ...window, usedPercent: null },
      { ...window, usedPercent: NaN },
      { ...window, resetsAt: null },
      { ...window, resetsAt: 'invalid' },
      { ...window, resetsAt: now / 1000 },
      { ...window, windowMinutes: null },
      { ...window, resetsAt: (now + 6 * 3_600_000) / 1000 },
    ])
      expect(quotaPace(changed, snapshot, now).state).toBe('unknown');
    expect(quotaPace(window, { ...snapshot, checkedAt: now / 1000 + 120 }, now).state).toBe(
      'unknown',
    );
  });
  it('lets a reading stand, however old, while a newer one of its account is under way or due', () => {
    const later = now + 3_600_000;
    expect(quotaPace(window, snapshot, later).state).toBe('unknown');
    expect(quotaPace(window, snapshot, later, false, true)).toMatchObject({
      state: 'over',
      expectedPercent: 50,
    });
    // Not past its reset, which a reading from before it cannot tell, nor once reading it failed.
    expect(quotaPace(window, snapshot, now + 3 * 3_600_000, false, true).state).toBe('unknown');
    expect(quotaPace(window, snapshot, later, true, true).state).toBe('unknown');
  });
});

describe('context capacity and measured growth', () => {
  it('provides room and capacity guidance without inventing a timed reset', () => {
    for (const [reading, state] of [
      [0, 'room'],
      [79000, 'room'],
      [80000, 'watch'],
      [90000, 'near'],
      [100000, 'full'],
    ] as const)
      expect(health(chat([reading])).state).toBe(state);
    expect(health(chat([90000]))).toMatchObject({
      remainingTokens: 10000,
      growthPerReply: null,
      tone: 'danger',
    });
    expect(health(chat([null]))).toMatchObject({ state: 'unknown', remainingTokens: null });
  });
  it('projects from consecutive measured growth and flags rapidly filling context', () => {
    expect(health(chat([20000, 30000, 40000]))).toMatchObject({
      state: 'room',
      growthPerReply: 10000,
      growthSamples: 2,
      repliesToWarning: 4,
    });
    expect(health(chat([20000, 40000, 60000]))).toMatchObject({
      state: 'growing',
      growthPerReply: 20000,
      repliesToWarning: 1,
      tone: 'watch',
    });
    expect(health(chat([1000, 1000, 1000]))).toMatchObject({
      growthPerReply: 0,
      repliesToWarning: null,
    });
    expect(health(chat([1000, 2000])).growthPerReply).toBeNull();
  });
  it('restarts trends after missing data, changed models/settings/windows, or a context decrease', () => {
    expect(health(chat([1000, 2000, 500])).growthPerReply).toBeNull();
    expect(health(chat([1000, null, 3000])).growthPerReply).toBeNull();
    for (const change of ['provider', 'resolved-model', 'window', 'compact-window'] as const) {
      const c = chat([1000, 2000, 3000]);
      if (change === 'provider') c.messages[1].settings = { ...settings, provider: 'gemini' };
      if (change === 'resolved-model') c.messages[1].usage!.model = 'different-model';
      if (change === 'window') c.messages[1].usage!.contextWindow = 200000;
      if (change === 'compact-window') c.messages[1].usage!.compactWindow = 50000;
      expect(health(c).growthPerReply).toBeNull();
    }
  });
  it('measures room until Claude Code compacts by itself, when it said where', () => {
    const compacting = (readings: (number | null)[]) => {
      const c = chat(readings);
      for (const m of c.messages)
        m.usage = { ...m.usage, contextWindow: 1e6, compactWindow: 400000, compactAt: 367000 };
      return c;
    };
    for (const [reading, state] of [
      [290000, 'room'],
      [294000, 'watch'],
      [331000, 'near'],
      [367000, 'full'],
    ] as const)
      expect(health(compacting([reading])).state).toBe(state);
    expect(health(compacting([300000]))).toMatchObject({
      remainingTokens: 67000,
      tone: 'watch',
      advice: 'Claude compacts this chat soon.',
    });
    expect(health(compacting([340000]))).toMatchObject({
      label: 'Nearly full',
      advice: 'Claude compacts this chat soon.',
    });
    expect(health(compacting([200000])).advice).toBe('There is room to continue this chat.');
    expect(health(compacting([380000]))).toMatchObject({
      remainingTokens: 0,
      label: 'Compacts next',
      advice: 'Claude compacts this chat at its next request.',
    });
    // Exchanges are projected to compaction rather than to 80% of the window.
    expect(health(compacting([150000, 200000, 250000]))).toMatchObject({
      state: 'growing',
      growthPerReply: 50000,
      repliesToWarning: 3,
    });
    expect(health(compacting([100000, 150000, 200000]))).toMatchObject({
      state: 'room',
      repliesToWarning: 4,
    });
  });
  it('measures room until Codex compacts by itself, named as Codex', () => {
    const codex = { ...settings, provider: 'codex' as const, model: 'gpt-6.3-astra' };
    const c = chat([230000]);
    c.settings = codex;
    for (const m of c.messages) {
      m.settings = codex;
      // Codex reports the part of its window requests may use, and compacts at 90% of it all.
      m.usage = { ...m.usage, contextWindow: 258400, compactWindow: 258400, compactAt: 244800 };
    }
    const context = contextFor(c, codex, '', automaticModel);
    expect([context.capacity, context.compactAt]).toEqual([258400, 244800]);
    expect(contextPace(c, codex, context)).toMatchObject({
      label: 'Nearly full',
      remainingTokens: 14800,
      advice: 'Codex compacts this chat soon.',
    });
    c.messages[0].usage = { ...c.messages[0].usage, contextInput: 250000 };
    expect(contextPace(c, codex, contextFor(c, codex, '', automaticModel))).toMatchObject({
      label: 'Compacts next',
      advice: 'Codex compacts this chat at its next request.',
    });
  });
  it('keeps draft forecasts separate from measured status and preserves pending-reply trends', () => {
    const c = chat([20000, 30000, 40000]);
    const initial = health(c);
    c.messages.push({
      ...c.messages.at(-1)!,
      id: crypto.randomUUID(),
      status: 'running',
      usage: undefined,
    });
    expect(health(c)).toEqual(initial);
    const context = contextFor(c, settings, 'a'.repeat(410000), {
      ...automaticModel,
      contextWindow: 100000,
    });
    expect(contextPace(c, settings, context)).toEqual(initial);
    expect(forecastWarning(context)).toMatchObject({
      label: 'Estimate exceeds window',
      tone: 'danger',
    });
    expect(forecastWarning(contextFor(c, settings, '', automaticModel))).toBeNull();
  });
});
