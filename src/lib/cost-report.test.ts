import { describe, expect, it } from 'vitest';
import type { AccountColor } from './account-colors';
import {
  REST,
  axisTicks,
  bucketNames,
  costAccountColors,
  costBuckets,
  costChange,
  costChoices,
  costFacts,
  costHours,
  costMark,
  costModelColors,
  costModelName,
  costPeriod,
  costRanges,
  costRows,
  costText,
  costValue,
  dayLabel,
  fullLimit,
  hourLabel,
  hourSpan,
  hoursAgainstNormal,
  hoursText,
  inPeriod,
  normalMark,
  normalText,
  normalTicks,
  rateNote,
  seriesParts,
  tallyBy,
  tallyOf,
  timedSince,
  topSeries,
  uncountedReplies,
  weekdayLabel,
  type CostFact,
  type CostFacts,
} from './cost-report';
import type { Fleet } from './fleet';
import { accountKeys, type ReplyRecord } from './limit-use';

// Moments on the reader's own clock, whatever zone the tests run in: 2026-11-30 is a Monday.
const at = (day: number, hour = 0, minute = 0) => new Date(2026, 10, day, hour, minute).getTime();
const seconds = (day: number, hour = 0, minute = 0) => at(day, hour, minute) / 1000;
const HOUR = 3600;
const now = at(36, 12); // Sunday 2026-12-06, noon.

const fleet = {
  accounts: [
    { id: 'a1', provider: 'claude', name: 'Main' },
    { id: 'a2', provider: 'claude', name: 'Other' },
    { id: 'a3', provider: 'claude', name: 'main' },
    { id: 'a4', provider: 'codex', name: 'Main' },
  ],
  connections: [
    { id: 'c1', accountId: 'a1' },
    { id: 'c2', accountId: 'a2' },
    { id: 'c3', accountId: 'a3' },
    { id: 'c4', accountId: 'a4' },
  ],
} as unknown as Fleet;
const keys = accountKeys(fleet);

type Limit = [id: string, label: string, usedPercent: number];
const reading = (checkedAt: number, ...windows: Limit[]) => ({
  checkedAt,
  windows: windows.map(([id, label, usedPercent]) => ({
    id,
    label,
    usedPercent,
    resetsAt: '2026-12-10T08:00:00.000Z',
  })),
});
let runs = 0;
const reply = (fields: Partial<ReplyRecord> & Pick<ReplyRecord, 'start'>): ReplyRecord => ({
  run: `run-${++runs}`,
  conversationId: 'chat-a',
  connectionId: 'c1',
  accountLabel: null,
  provider: 'claude',
  model: 'claude-opus-5-5',
  end: fields.start + HOUR,
  waits: [],
  timed: true,
  weight: 1,
  before: null,
  after: null,
  ...fields,
});
const read = (...records: ReplyRecord[]) => costFacts({ records, keys, readings: [] }, now);
const usdAt = (facts: CostFacts) =>
  facts.facts.map((fact) => [new Date(fact.at).getDate(), new Date(fact.at).getHours(), fact.usd]);

describe('cost facts', () => {
  it('spreads a reply over the hours it worked and leaves out its waits', () => {
    const steady = reply({
      start: seconds(30, 9, 30),
      end: seconds(30, 11, 30),
      weight: 8,
    });
    expect(usdAt(read(steady))).toEqual([
      [30, 9, 2],
      [30, 10, 4],
      [30, 11, 2],
    ]);
    // Waiting through all of 10 o'clock, it worked half an hour before and half an hour after.
    const waited = {
      ...steady,
      waits: [[seconds(30, 10), seconds(30, 11)]] as [number, number][],
    };
    const facts = read(waited);
    expect(usdAt(facts)).toEqual([
      [30, 9, 4],
      [30, 11, 4],
    ]);
    expect(tallyOf(facts.facts, 0)).toMatchObject({ usd: 8, timed: 8, hours: 1 });
  });

  it('adds up replies by hour, account and model, a copied one once', () => {
    const first = reply({ start: seconds(30, 9), weight: 2 });
    const facts = read(
      first,
      { ...first, conversationId: 'chat-fork' },
      reply({ start: seconds(30, 9, 10), end: seconds(30, 9, 20), weight: 3 }),
      // The same account by another computer's record of it, and another one.
      reply({ start: seconds(30, 9), connectionId: 'c3', weight: 4, model: 'fable 5.2' }),
      reply({ start: seconds(30, 9), connectionId: 'c2', weight: 5 }),
    );
    expect(facts.facts.map(({ account, model, usd }) => [account, model, usd])).toEqual([
      ['claude:main', 'Opus 5.5', 5],
      ['claude:main', 'Fable 5.2', 4],
      ['claude:other', 'Opus 5.5', 5],
    ]);
    expect([...facts.accounts.values()].map(({ name, usd }) => [name, usd])).toEqual([
      ['Main', 9],
      ['Other', 5],
    ]);
    expect([...facts.models.values()].map(({ name, usd }) => [name, usd])).toEqual([
      ['Opus 5.5', 10],
      ['Fable 5.2', 4],
    ]);
  });

  it("gives a Codex reply's credits in dollars, and names its model as Codex does", () => {
    const facts = read(
      reply({
        start: seconds(30, 9),
        provider: 'codex',
        connectionId: 'c4',
        model: 'gpt-6.2-astra',
        weight: 250,
      }),
    );
    expect(facts.facts).toMatchObject([{ account: 'codex:main', model: 'GPT-6.2-Astra', usd: 10 }]);
    expect(costModelName('claude', 'claude-opus-5-5')).toBe('Opus 5.5');
    expect(costModelName('claude', 'opus (latest)')).toBe('Opus');
    expect(costModelName('claude', '')).toBe('CLI default');
  });

  it("counts a Gemini reply's priced tokens as dollars, and names its model as Gemini does", () => {
    const facts = read(
      reply({ start: seconds(30, 9), provider: 'gemini', model: 'gemini-4-neon', weight: 0.5 }),
    );
    expect(facts.facts).toMatchObject([{ model: 'Gemini 4 Neon', usd: 0.5 }]);
    expect(costModelName('gemini', 'gemini 3.8 flash')).toBe('Gemini 3.8 Flash');
    // A reply that reported its model's id and one that saved its catalog name share a row.
    expect(costModelName('gemini', 'gemini-4-neon')).toBe('Gemini 4 Neon');
    expect(costModelName('gemini', 'Gemini 4 Neon')).toBe('Gemini 4 Neon');
  });

  it('puts a climb in the hours its reply worked while it built up', () => {
    const facts = read(
      reply({
        start: seconds(30, 9),
        end: seconds(30, 13),
        weight: 8,
        before: reading(seconds(30, 9), ['seven_day', 'Weekly', 10], ['five_hour', '5-hour', 0]),
        after: reading(seconds(30, 13), ['seven_day', 'Weekly', 14], ['five_hour', '5-hour', 20]),
      }),
    );
    expect(facts.limits).toEqual(['5-hour', 'Weekly']);
    expect(facts.facts.map((fact) => fact.points)).toEqual([
      [5, 1],
      [5, 1],
      [5, 1],
      [5, 1],
    ]);
    const tally = tallyOf(facts.facts, 2);
    expect(tally).toMatchObject({ usd: 8, points: [20, 4], paidPoints: [20, 4], paid: [8, 8] });
    // 4 points for $8 are 50 for $100, and a whole limit takes $200.
    expect(costValue(tally, 1, true)).toBeCloseTo(50);
    expect(fullLimit(tally, 1)).toBeCloseTo(200);
    expect(fullLimit(tally, 'cost')).toBeNull();
  });

  it('lists the 5-hour and weekly limits first, then the others, the most used first', () => {
    const start = seconds(30, 9);
    const limits = (used: number): Limit[] => [
      ['month', '30-day', used],
      ['seven_day', 'Weekly', used * 2],
      ['fable', 'Fable weekly', used * 5],
      ['five_hour', '5-hour', used * 4],
    ];
    const facts = read(
      reply({
        start,
        model: 'claude-fable-5-2',
        before: reading(start, ...limits(1)),
        after: reading(start + HOUR, ...limits(3)),
      }),
    );
    expect(facts.limits).toEqual(['5-hour', 'Weekly', 'Fable weekly', '30-day']);
  });

  it('keeps points without a known cost out of the rate, and counts replies without one', () => {
    const facts = read(
      reply({
        start: seconds(30, 9),
        weight: null,
        before: reading(seconds(30, 9), ['seven_day', 'Weekly', 10]),
        after: reading(seconds(30, 10), ['seven_day', 'Weekly', 14]),
      }),
      // Still running, so its cost may yet come.
      reply({ start: seconds(36, 11), end: null, weight: null, connectionId: 'c2' }),
    );
    const tally = tallyOf(facts.facts, 1);
    expect(tally).toMatchObject({ usd: 0, hours: 0, points: [4], paidPoints: [0], paid: [0] });
    expect(costValue(tally, 0, false)).toBe(4);
    expect(costValue(tally, 0, true)).toBeNull();
    const week = costPeriod('week', facts, now);
    expect(uncountedReplies(facts, week)).toEqual({ running: 1, unpriced: 1 });
    expect(uncountedReplies(facts, week, { account: 'claude:main' })).toEqual({
      running: 0,
      unpriced: 1,
    });
    // One that began the day before still runs today, and one that ended that day does not count.
    const today = costPeriod('today', facts, now);
    expect(uncountedReplies(facts, today)).toEqual({ running: 1, unpriced: 0 });
    const overnight = read(
      reply({ start: seconds(35, 22), end: null, weight: null }),
      reply({ start: seconds(35, 22), end: seconds(35, 23), weight: null }),
      reply({ start: seconds(35, 22), end: seconds(36, 1), weight: null }),
    );
    expect(uncountedReplies(overnight, today)).toEqual({ running: 1, unpriced: 1 });
  });

  it('reads a rate only from replies whose time was recorded, with enough behind it', () => {
    const tally = tallyOf(
      read(
        reply({ start: seconds(30, 9), end: seconds(30, 11), weight: 30 }),
        reply({ start: seconds(30, 9), end: seconds(30, 15), weight: 100, timed: false }),
      ).facts,
      0,
    );
    expect(costValue(tally, 'cost', false)).toBeCloseTo(130);
    expect(costValue(tally, 'cost', true)).toBeCloseTo(15);
    const brief = read(reply({ start: seconds(30, 9), end: seconds(30, 9, 5), weight: 1 }));
    expect(costValue(tallyOf(brief.facts, 0), 'cost', true)).toBeNull();
  });

  it("reads no rate from dollars too few to have used a limit's points", () => {
    const climb = (day: number, from: number, to: number) => ({
      start: seconds(day, 9),
      before: reading(seconds(day, 9), ['seven_day', 'Weekly', from]),
      after: reading(seconds(day, 10), ['seven_day', 'Weekly', to]),
    });
    const { facts } = read(
      reply({ ...climb(30, 0, 40), weight: 99.5 }),
      // Most of these points came from elsewhere, such as a terminal.
      reply({ ...climb(31, 40, 47), weight: 0.5 }),
      // Another account's dollars go a tenth as far, and are judged by its own rate.
      reply({ ...climb(31, 0, 8), weight: 2, connectionId: 'c2' }),
    );
    const [steady, stray, other] = facts.map((fact) => tallyOf([fact], 1));
    expect(costValue(steady, 0, true)).toBeCloseTo(40.2);
    expect(costValue(stray, 0, true)).toBeNull();
    expect(costValue(other, 0, true)).toBeCloseTo(400);
    // Its points count all the same.
    expect(costValue(stray, 0, false)).toBeCloseTo(7);
    expect(costValue(tallyOf(facts.slice(0, 2), 1), 0, true)).toBeCloseTo(47);
  });

  it('says since when replies record their time, while older costs are shown', () => {
    const facts = read(
      reply({ start: seconds(20, 9), weight: 1, timed: false }),
      reply({ start: seconds(24, 9, 30), weight: 1 }),
      // One that recorded none later, as a reply of an older app does, changes nothing.
      reply({ start: seconds(30, 9), weight: 1, timed: false }),
    );
    expect(timedSince(facts, facts.facts)).toBe(at(24, 9));
    expect(timedSince(facts, inPeriod(facts.facts, costPeriod('week', facts, now)))).toBeNull();
    const none = read(reply({ start: seconds(30, 9), weight: 1, timed: false }));
    expect(timedSince(none, none.facts)).toBe(Infinity);
    expect(timedSince(none, [])).toBeNull();
  });
});

describe('cost periods', () => {
  const daily = (from: number, to: number) =>
    read(
      ...Array.from({ length: to - from + 1 }, (_, n) =>
        reply({ start: seconds(from + n, 10), weight: 1 }),
      ),
    );

  it('covers today and whole days before it, and the same span before that', () => {
    const facts = daily(20, 36);
    const week = costPeriod('week', facts, now);
    expect(week).toEqual({
      from: at(30),
      to: now,
      days: 7,
      before: { from: at(23), to: at(29, 12) },
    });
    expect(tallyOf(inPeriod(facts.facts, week), 0).usd).toBe(7);
    expect(costPeriod('today', facts, now)).toEqual({
      from: at(36),
      to: now,
      days: 1,
      before: { from: at(35), to: at(35, 12) },
    });
    // The replies do not go back through the four weeks before these.
    expect(costPeriod('month', facts, now)).toMatchObject({ from: at(9), days: 28, before: null });
    expect(costPeriod('all', facts, now)).toMatchObject({ from: at(20), days: 17, before: null });
    expect(costPeriod('all', read(), now)).toMatchObject({ from: at(36), days: 1, before: null });
  });

  it('counts the hour an earlier period ends in up to that moment', () => {
    const facts = read(
      reply({ start: seconds(29, 11), weight: 1 }),
      reply({ start: seconds(29, 12), weight: 4 }),
      reply({ start: seconds(29, 13), weight: 8 }),
    );
    const before = { from: at(23), to: at(29, 12, 15) };
    const some = inPeriod(facts.facts, before);
    expect(tallyOf(some, 0, before.to).usd).toBe(2);
    expect(tallyBy(some, 0, 'account', before.to).get('claude:main')!.usd).toBe(2);
  });

  it('starts on the last seven days, in dollars by account', () => {
    expect(costChoices()).toEqual({
      range: 'week',
      measure: 'cost',
      rate: false,
      split: 'account',
      account: '',
      model: '',
    });
    expect(costRanges.map((range) => range.name)).toContain('7 days');
    // Each report keeps its own.
    expect(costChoices()).not.toBe(costChoices());
  });

  it('filters by account and by model', () => {
    const facts = read(
      reply({ start: seconds(30, 9), weight: 1 }),
      reply({ start: seconds(30, 9), weight: 2, model: 'claude-fable-5-2' }),
      reply({ start: seconds(30, 9), weight: 4, connectionId: 'c2' }),
    );
    const week = costPeriod('week', facts, now);
    const usd = (filter: { account?: string; model?: string }) =>
      tallyOf(inPeriod(facts.facts, week, filter), 0).usd;
    expect(usd({})).toBe(7);
    expect(usd({ account: 'claude:main' })).toBe(3);
    expect(usd({ model: 'Opus 5.5' })).toBe(5);
    expect(usd({ account: 'claude:main', model: 'Opus 5.5' })).toBe(1);
  });

  it("cuts a period into a day's hours, days, weeks that end today, or months", () => {
    const facts = daily(-60, 36);
    const cut = (range: 'today' | 'week' | 'quarter' | 'all', room: number) => {
      const period = costPeriod(range, facts, now);
      const { unit, buckets } = costBuckets(inPeriod(facts.facts, period), period, room);
      const held = buckets.map((bucket) => tallyOf(bucket.facts, 0).usd);
      expect(held.reduce((sum, usd) => sum + usd, 0)).toBe(period.days);
      buckets.forEach((bucket, n) => {
        if (n) expect(bucket.start).toBe(buckets[n - 1].end);
      });
      return { unit, count: buckets.length, first: buckets[0], last: buckets.at(-1)!, held };
    };
    expect(cut('today', 60)).toMatchObject({ unit: 'hour', last: { end: at(37) } });
    expect(cut('week', 3)).toMatchObject({ unit: 'day', count: 7, first: { start: at(30) } });
    expect(cut('quarter', 84)).toMatchObject({ unit: 'day', count: 84 });
    expect(cut('quarter', 40)).toMatchObject({
      unit: 'week',
      count: 12,
      last: { start: at(30), end: at(37) },
    });
    expect(cut('all', 5)).toMatchObject({
      unit: 'month',
      count: 4,
      first: { start: new Date(2026, 8, 1).getTime() },
    });
  });

  it('adds up hours of the day and days of the week, Monday first', () => {
    const facts = read(
      reply({ start: seconds(30, 9), weight: 1 }),
      reply({ start: seconds(23, 9), weight: 2 }),
      reply({ start: seconds(36, 9), weight: 4 }),
      reply({ start: seconds(36, 10), weight: 8 }),
    );
    const { cells, hours, weekdays } = costHours(facts.facts, 0);
    expect(cells[0][9].usd).toBe(3);
    expect(cells[6][9].usd).toBe(4);
    expect(hours.map((hour) => hour.usd).slice(8, 12)).toEqual([0, 7, 8, 0]);
    expect(weekdays.map((day) => day.usd)).toEqual([3, 0, 0, 0, 0, 0, 12]);
    expect(weekdayLabel(0, 'long')).toBe(
      new Date(at(30)).toLocaleDateString([], { weekday: 'long' }),
    );
    expect(hourLabel(9)).toBe(new Date(at(30, 9)).toLocaleTimeString([], { hour: 'numeric' }));
    const time = (hour: number) =>
      new Date(at(30, hour)).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' });
    expect(hourSpan(9)).toBe(`${time(9)} – ${time(10)}`);
    expect(hourSpan(23)).toBe(`${time(23)} – ${time(0)}`);
  });

  it('names its columns by what they hold', () => {
    const on = (ms: number, options: Intl.DateTimeFormatOptions) =>
      new Date(ms).toLocaleDateString([], options);
    const day = { month: 'short', day: 'numeric' } as const;
    const bucket = { start: at(30), end: at(31), facts: [] };
    expect(bucketNames({ ...bucket, start: at(30, 9), end: at(30, 10) }, 'hour', 24)).toEqual({
      mark: hourLabel(9),
      title: hourSpan(9),
    });
    expect(bucketNames(bucket, 'day', 7)).toEqual({
      mark: on(at(30), { weekday: 'short' }),
      title: on(at(30), { weekday: 'long', ...day }),
    });
    expect(bucketNames(bucket, 'day', 28).mark).toBe(on(at(30), day));
    expect(dayLabel(at(30, 9))).toBe(on(at(30), day));
    expect(bucketNames({ ...bucket, end: at(37) }, 'week', 12).title).toBe(
      `${on(at(30), day)} – ${on(at(36), day)}`,
    );
    expect(bucketNames({ ...bucket, start: at(1) }, 'month', 3)).toEqual({
      mark: on(at(1), { month: 'short' }),
      title: on(at(1), { month: 'long', year: 'numeric' }),
    });
  });
});

describe('hours against normal', () => {
  const fact = (
    [day, hour]: [number, number],
    account: string,
    usd: number,
    points: number,
    model = 'Opus 5.5',
  ): CostFact => ({
    at: at(day, hour),
    account,
    model,
    usd,
    timed: usd,
    hours: 1,
    points: [points],
    paidPoints: [points],
    paid: [usd],
    expected: [points],
  });

  it('keeps who worked at an hour, and with what, out of it', () => {
    // One account's limit goes a third as far, and one model takes twice as much of the other's.
    const facts = [
      fact([30, 9], 'small', 100, 300),
      fact([30, 15], 'large', 100, 100),
      fact([30, 21], 'large', 50, 100, 'Fable 5.2'),
    ];
    const plain = costHours(facts, 1).hours;
    expect([9, 15, 21].map((hour) => costValue(plain[hour], 0, true))).toEqual([300, 100, 200]);
    const { hours } = hoursAgainstNormal(facts, 0)!;
    for (const hour of [9, 15, 21]) expect(hours[hour]).toBeCloseTo(0);
  });

  it('says how much more or less than normal an hour took', () => {
    // Either account takes twice as much for its dollars at 10 as at 20.
    const facts = [
      fact([30, 10], 'small', 100, 600),
      fact([30, 20], 'small', 100, 300),
      fact([31, 10], 'large', 100, 200),
      fact([31, 20], 'large', 100, 100),
    ];
    const { hours, cells, weekdays } = hoursAgainstNormal(facts, 0)!;
    // 800 points and 400 where 600 are normal, with 100 normal ones beside each.
    expect(hours[10]).toBeCloseTo(100 * (900 / 700 - 1));
    expect(hours[20]).toBeCloseTo(100 * (500 / 700 - 1));
    expect(hours[11]).toBeNull();
    // Of the first account's 600 and 300, 450 are normal, and of the other's 150.
    expect(cells[0][10]).toBeCloseTo(100 * (700 / 550 - 1));
    expect(cells[1][20]).toBeCloseTo(100 * (200 / 250 - 1));
    expect(cells[1][11]).toBeNull();
    // Both days hold both hours.
    expect(weekdays.map((day) => day && Math.round(day))).toEqual([0, 0, ...Array(5).fill(null)]);
  });

  it('keeps an hour with little behind it near normal, and says nothing of one with less', () => {
    const { hours } = hoursAgainstNormal(
      [
        fact([30, 10], 'a', 1000, 1000),
        fact([30, 10], 'b', 1000, 1000),
        // Four times what is normal, of 3 points and of 1.
        fact([30, 20], 'a', 3, 12),
        fact([30, 22], 'a', 1, 4),
      ],
      0,
    )!;
    expect(hours[10]).toBeCloseTo(-0.6, 1);
    expect(hours[20]).toBeCloseTo(8.7, 1);
    expect(hours[22]).toBeNull();
  });

  it("leaves one account and one model to their limit's points", () => {
    const one = [fact([30, 9], 'a', 10, 10), fact([30, 10], 'a', 10, 30)];
    expect(hoursAgainstNormal([], 0)).toBeNull();
    expect(hoursAgainstNormal(one, 0)).toBeNull();
    // Points without a known cost compare with nothing.
    const unknown = { ...fact([30, 9], 'b', 0, 0), points: [50] };
    expect(hoursAgainstNormal([...one, unknown], 0)).toBeNull();
    const other = fact([30, 9], 'a', 10, 20, 'Fable 5.2');
    expect(hoursAgainstNormal([...one, other], 0)).not.toBeNull();
  });

  it('says it in words, and in signs where there is little room', () => {
    const some = [15.4, -3.6, 0.4, -0.4, null];
    expect(some.map(normalText)).toEqual(['15% more', '4% less', 'Normal', 'Normal', '—']);
    expect(some.map(normalMark)).toEqual(['+15%', '−4%', '0%', '0%', '']);
    expect(normalTicks([])).toEqual([-20, -10, 0, 10, 20]);
    expect(normalTicks([3, null, -12])).toEqual([-20, -10, 0, 10, 20]);
    expect(normalTicks([12, -36])).toEqual([-40, -20, 0, 20, 40]);
  });
});

describe('cost rows', () => {
  const start = seconds(30, 9);
  const climb = (from: number, to: number) => ({
    before: reading(start, ['seven_day', 'Weekly', from]),
    after: reading(start + HOUR, ['seven_day', 'Weekly', to]),
  });
  const facts = read(
    reply({ start, weight: 60, ...climb(10, 16) }),
    // Less of it in dollars, and more of its limit for each.
    reply({ start, weight: 20, connectionId: 'c2', ...climb(50, 54) }),
    // Too little of its limit to read a rate from.
    reply({ start, weight: 10, connectionId: 'c4', provider: 'codex', ...climb(1, 2) }),
  );
  const tallies = tallyBy(facts.facts, 1, 'account');
  const before = tallyBy(
    read(
      reply({ start, weight: 40 }),
      reply({ start, weight: 40, connectionId: 'c2' }),
      reply({ start, weight: 1, connectionId: 'gone', accountLabel: 'Former' }),
    ).facts,
    1,
    'account',
  );

  it('lists those that had any, the most first, with their share and change', () => {
    const rows = costRows(tallies, before, 1, 'cost', false);
    expect(rows.map(({ key, value, change }) => [key, value, change])).toEqual([
      ['claude:main', 60, '+50%'],
      ['claude:other', 20, '−50%'],
      ['codex:main', expect.closeTo(0.4), ''],
    ]);
    expect(rows.reduce((sum, row) => sum + row.share!, 0)).toBeCloseTo(1);
    expect(rows[0].share).toBeCloseTo(60 / 80.4);
    expect(costRows(tallies, null, 1, 'cost', false).map((row) => row.change)).toEqual([
      '',
      '',
      '',
    ]);
    expect(costRows(new Map(), null, 1, 'cost', false)).toEqual([]);
  });

  it('lists an account that had none when told to, after the others', () => {
    const rows = costRows(tallies, before, 1, 'cost', false, ['claude:idle', 'claude:main']);
    expect(rows.map((row) => row.key)).toEqual([
      'claude:main',
      'claude:other',
      'codex:main',
      'claude:idle',
    ]);
    expect(rows[3]).toMatchObject({ value: 0, share: 0, change: '' });
  });

  it('ranks rates by how much they take, those too little tells last', () => {
    const rows = costRows(tallies, null, 1, 0, true);
    expect(rows.map(({ key, value, share }) => [key, value, share])).toEqual([
      ['claude:other', expect.closeTo(20), null],
      ['claude:main', expect.closeTo(10), null],
      ['codex:main', null, null],
    ]);
    expect(rows.map((row) => rateNote(row.tally, 0))).toEqual([
      '4% for $20.00',
      '6% for $60.00',
      '1% for $0.40',
    ]);
    expect(rateNote(tallies.get('claude:main')!, 'cost')).toBe('$60.00 in 1 h');
  });
});

describe('cost series and colors', () => {
  it('keeps those with the most of the measure and folds the rest', () => {
    const tallies = tallyBy(
      read(
        ...[5, 9, 1, 7].map((weight, n) =>
          reply({ start: seconds(30, 9), weight, model: `claude-opus-4-${n + 5}` }),
        ),
      ).facts,
      0,
      'model',
    );
    expect(topSeries(tallies, 'cost', 4)).toEqual({
      top: ['Opus 4.6', 'Opus 4.8', 'Opus 4.5', 'Opus 4.7'],
      rest: false,
    });
    expect(topSeries(tallies, 'cost', 3)).toEqual({ top: ['Opus 4.6', 'Opus 4.8'], rest: true });
  });

  it('gives each series its part, and the rest what no other had', () => {
    const { facts } = read(
      reply({ start: seconds(30, 9), weight: 1 }),
      reply({ start: seconds(30, 9), weight: 2, model: 'claude-fable-5-2' }),
      reply({ start: seconds(30, 9), weight: 4, model: 'claude-sonnet-5-5' }),
    );
    const parts = (...series: string[]) =>
      seriesParts(
        facts,
        0,
        'cost',
        'model',
        series.map((key) => ({ key })),
      );
    expect(parts('Fable 5.2', 'Opus 5.5', 'Sonnet 5.5')).toEqual([2, 1, 4]);
    expect(parts('Sonnet 5.5', REST)).toEqual([4, 3]);
    // A column can hold none of a series.
    expect(parts('Haiku 5.5', REST)).toEqual([0, 7]);
  });

  it("takes each account's own color, another record's or a paler shade once one has it", () => {
    const facts = read(
      reply({ start: seconds(30, 9), connectionId: 'c1', weight: 5 }),
      reply({ start: seconds(30, 9), connectionId: 'c3', weight: 6 }),
      reply({ start: seconds(30, 9), connectionId: 'c2', weight: 3 }),
      reply({ start: seconds(30, 9), connectionId: 'c4', weight: 25, provider: 'codex' }),
      reply({ start: seconds(30, 9), connectionId: 'gone', accountLabel: 'Former', weight: 2 }),
    );
    const colors = (list: Record<string, string>) =>
      new Map(
        Object.entries(list).map(([accountId, color]): [string, AccountColor] => [
          accountId,
          { accountId, color },
        ]),
      );
    const chosen = costAccountColors(
      facts,
      fleet,
      colors({ a1: 'blue', a3: 'green', a2: 'green', a4: 'blue' }),
    );
    // Its record on the other computer answered for more of it.
    expect(chosen.get('claude:main')).toEqual({ mark: 'green', color: 'var(--account-green)' });
    expect(chosen.get('claude:other')).toEqual({
      mark: 'green',
      color: 'color-mix(in oklab, var(--account-green) 62%, var(--surface-1))',
    });
    expect(chosen.get('codex:main')!.mark).toBe('blue');
    expect(chosen.get('claude:former')!.mark).toBe('gray');
    // An account nobody used yet has its own too.
    expect(costAccountColors(read(), fleet, colors({ a2: 'pink' })).get('claude:other')).toEqual({
      mark: 'pink',
      color: 'var(--account-pink)',
    });
    // Once another account that spent more has its color, an account takes its other record's.
    expect(
      costAccountColors(
        read(
          reply({ start: seconds(30, 9), connectionId: 'c2', weight: 50 }),
          reply({ start: seconds(30, 9), connectionId: 'c1', weight: 5 }),
        ),
        fleet,
        colors({ a1: 'green', a3: 'blue', a2: 'green' }),
      ).get('claude:main'),
    ).toEqual({ mark: 'blue', color: 'var(--account-blue)' });
  });

  it("gives a model its line's color, paler for the versions used less", () => {
    const chosen = costModelColors(
      read(
        reply({ start: seconds(30, 9), model: 'claude-opus-5', weight: 1 }),
        reply({ start: seconds(30, 9), model: 'claude-opus-5-5', weight: 9 }),
        reply({ start: seconds(30, 9), model: '', weight: 2 }),
      ),
    );
    expect(chosen.get('Opus 5.5')).toBe('var(--chart-opus)');
    expect(chosen.get('Opus 5')).toBe(
      'color-mix(in oklab, var(--chart-opus) 62%, var(--surface-1))',
    );
    expect(chosen.get('CLI default')).toBe('var(--chart-rest)');
  });

  it("gives Gemini's models one color, paler for the ones used less", () => {
    // No color per Gemini line stays apart from the palette's others, as GPT's lines of no name.
    const chosen = costModelColors(
      read(
        reply({ start: seconds(30, 9), provider: 'gemini', model: 'gemini-4-neon', weight: 1 }),
        reply({ start: seconds(30, 9), provider: 'gemini', model: 'gemini-4-hydrogen', weight: 9 }),
      ),
    );
    expect(chosen.get('Gemini 4 Hydrogen')).toBe('var(--chart-gemini)');
    expect(chosen.get('Gemini 4 Neon')).toBe(
      'color-mix(in oklab, var(--chart-gemini) 62%, var(--surface-1))',
    );
  });
});

describe('cost labels', () => {
  it('writes amounts whole, and short where there is little room', () => {
    expect([0, 0.004, 0.42, 38.2, 99.99, 99.996, 12345.6].map((n) => costText(n, 'cost'))).toEqual([
      '$0',
      '<$0.01',
      '$0.42',
      '$38.20',
      '$99.99',
      '$100',
      '$12,346',
    ]);
    expect([0, 0.04, 2.44, 9.97, 23.4, 1420].map((n) => costText(n, 0))).toEqual([
      '0%',
      '<0.1%',
      '2.4%',
      '10%',
      '23%',
      '1,420%',
    ]);
    expect(costText(null, 'cost')).toBe('—');
    expect([0, 50, 2.5, 250, 1000, 2500].map((n) => costMark(n, 'cost'))).toEqual([
      '$0',
      '$50',
      '$2.50',
      '$250',
      '$1K',
      '$2.5K',
    ]);
    expect([0, 5, 1000].map((n) => costMark(n, 0))).toEqual(['0%', '5%', '1K%']);
    expect(costMark(null, 0)).toBe('');
    expect([0, 0.04, 0.1, 4.25, 99.97, 1234.5].map(hoursText)).toEqual([
      '0 h',
      '<0.1 h',
      '0.1 h',
      '4.3 h',
      '100 h',
      '1,235 h',
    ]);
  });

  it('tells how far an amount moved only beside one worth comparing', () => {
    expect(costChange(118, 100)).toBe('+18%');
    expect(costChange(60, 100)).toBe('−40%');
    expect(costChange(100, 100)).toBe('0%');
    expect(costChange(0, 100)).toBe('−100%');
    expect(costChange(100, 5)).toBe('');
    expect(costChange(100, 0)).toBe('');
    expect(costChange(null, 10)).toBe('');
  });

  it('marks an axis with round values up to the first that covers it', () => {
    expect(axisTicks(0)).toEqual([0]);
    expect(axisTicks(100)).toEqual([0, 25, 50, 75, 100]);
    expect(axisTicks(1909)).toEqual([0, 500, 1000, 1500, 2000]);
    expect(axisTicks(0.7)).toEqual([0, 0.2, 0.4, 0.6, 0.8]);
    expect(axisTicks(9, 2)).toEqual([0, 5, 10]);
  });
});
