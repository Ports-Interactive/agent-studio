/**
 * The cost report (requested 2026-12-06: "a report screen which shows the estimated "cost" per
 * account, per model, per hour? So I can visualize which accounts are spending more, which ones are
 * spending less, which time is spending more or less, and which mnodels are spending more or
 * less"): what every chat's replies cost, and how much of each usage limit they used, added up by
 * account, by model and by time.
 *
 * Both are estimates. A cost is what a Claude reply cost by itself at API prices
 * (src/lib/claude-costs.ts), a Codex reply's credits at US$0.04 each, or a Gemini reply's tokens at
 * the Gemini API's list prices (`replyWeight`). Points of a limit are the
 * limit estimate's (src/lib/limit-use.ts): the account's own climbs, split between the replies
 * running while each built up. A reply's cost is spread over the hours it worked, since the replies
 * longer than an hour held 73% of the user's cost that day, and a climb over the hours its reply
 * worked while it built up. Sub-agents count with the reply, and the model, that started them.
 *
 * Everything is derived in the window from the saved replies while the report shows, never saved,
 * synced, exported or replayed.
 */
import type { AccountColor, AccountColorName } from './account-colors';
import { shownAccountColor } from './account-colors';
import type { ProviderId } from './domain';
import type { Fleet } from './fleet';
import {
  estimateLimitUse,
  workedSeconds,
  type AccountKeys,
  type LimitPart,
  type ReplyRecord,
  type Waits,
} from './limit-use';
import { modelMark } from './model-marks';
import { formatModelName } from './replies';
import { CODEX_CREDIT_USD_RATE, type UsageSnapshot } from './usage';

const HOUR_MS = 3_600_000;

/** What the report reads: every reply, and the account readings the window holds. */
export type CostSource = {
  records: readonly ReplyRecord[];
  keys: AccountKeys;
  readings: readonly UsageSnapshot[];
};

/** Amounts added up: over a period, an account, a model, an hour or any of them together. */
export type Tally = {
  usd: number;
  /** Of which dollars of replies whose time was recorded, and the hours those worked. */
  timed: number;
  hours: number;
  /** Points of each limit, in the order of `CostFacts.limits`. */
  points: number[];
  /** Of which points whose cost is known, and the dollars that used them. */
  paidPoints: number[];
  paid: number[];
  /** The points those dollars take at their account and model's own rate over all its replies. */
  expected: number[];
};

/** What the replies of one account and one model did in one hour of the reader's clock. */
export type CostFact = Tally & {
  /** When the hour began, in milliseconds. */
  at: number;
  account: string;
  model: string;
};

export type CostAccount = {
  key: string;
  name: string;
  provider: string;
  usd: number;
  /** What its replies cost through each connection. */
  connections: Map<string, number>;
};
export type CostModel = { key: string; name: string; provider: string; usd: number };

export type CostFacts = {
  facts: CostFact[];
  /** The limits whose climbs the replies built up, as they show: 5-hour, Weekly, Fable weekly. */
  limits: string[];
  accounts: Map<string, CostAccount>;
  models: Map<string, CostModel>;
  /** Replies with no cost here: none was reported, or not yet while the reply runs. */
  uncounted: UncountedReply[];
};
export type UncountedReply = {
  from: number;
  to: number;
  account: string;
  model: string;
  running: boolean;
};

/** A reply's model as the report names it: `Opus 5.5`, `GPT-6.2-Astra`, `Gemini 4 Neon`. */
export function costModelName(provider: string, model: string): string {
  const id = model.trim().replace(/ \(latest\)$/, '');
  if (!id || id === 'cli default') return 'CLI default';
  const name = formatModelName(id);
  return provider === 'codex' ? name.replace(/ /g, '-') : name;
}

const hourStart = (ms: number) => new Date(ms).setMinutes(0, 0, 0);

type Run = { start: number; end: number; waits: Waits };

/**
 * How a reply's work between two moments, in seconds, falls on the hours of the clock, as shares
 * of it.
 */
function hoursOf(run: Run, from: number, to: number): { at: number; share: number }[] {
  const a = Math.max(run.start, from);
  const b = Math.min(run.end, to);
  const first = hourStart(a * 1000);
  // Nearly every climb, and most replies, stay within an hour.
  if (b * 1000 <= first + HOUR_MS) return [{ at: first, share: 1 }];
  // A reply that only waited there counts as working through all of it.
  const reply = workedSeconds(run, a, b) > 0 ? run : { ...run, waits: [] };
  const total = workedSeconds(reply, a, b);
  const hours: { at: number; share: number }[] = [];
  for (let at = first; at < b * 1000; at += HOUR_MS) {
    const worked = workedSeconds(reply, Math.max(a, at / 1000), Math.min(b, (at + HOUR_MS) / 1000));
    if (worked > 0) hours.push({ at, share: worked / total });
  }
  return hours;
}

const emptyTally = (limits: number): Tally => ({
  usd: 0,
  timed: 0,
  hours: 0,
  points: new Array<number>(limits).fill(0),
  paidPoints: new Array<number>(limits).fill(0),
  paid: new Array<number>(limits).fill(0),
  expected: new Array<number>(limits).fill(0),
});

function addTally(into: Tally, from: Tally, share = 1) {
  into.usd += from.usd * share;
  into.timed += from.timed * share;
  into.hours += from.hours * share;
  for (let n = 0; n < from.points.length; n++) {
    into.points[n] += from.points[n] * share;
    into.paidPoints[n] += from.paidPoints[n] * share;
    into.paid[n] += from.paid[n] * share;
    into.expected[n] += from.expected[n] * share;
  }
}

/** The 5-hour and weekly limits, then the others, those used most first. */
function limitsOf(parts: readonly LimitPart[]): string[] {
  const used = new Map<string, number>();
  for (const { label, percent } of parts) used.set(label, (used.get(label) ?? 0) + percent);
  const order = (label: string) => (label === '5-hour' ? 0 : label === 'Weekly' ? 1 : 2);
  return [...used.keys()].sort(
    (a, b) => order(a) - order(b) || used.get(b)! - used.get(a)! || a.localeCompare(b),
  );
}

/** Reads every reply once into amounts by hour, account and model, which the report adds up. */
export function costFacts(source: CostSource, now = Date.now()): CostFacts {
  const parts: LimitPart[] = [];
  const live = source.readings.map((snapshot) => ({
    connectionId: snapshot.connectionId,
    provider: snapshot.provider,
    snapshot,
  }));
  estimateLimitUse(source.records, source.keys, live, now / 1000, parts);
  const limits = limitsOf(parts);
  const limitAt = new Map(limits.map((label, n) => [label, n]));

  const accounts = new Map<string, CostAccount>();
  const models = new Map<string, CostModel>();
  const uncounted: UncountedReply[] = [];
  // The hours of each account and model.
  type Group = { account: string; model: string; hours: Map<number, CostFact> };
  const groups = new Map<string, Group>();
  const factAt = ({ account, model, hours }: Group, at: number) => {
    let fact = hours.get(at);
    if (!fact) hours.set(at, (fact = { at, account, model, ...emptyTally(limits.length) }));
    return fact;
  };
  const usdOf = (record: ReplyRecord, cost: number) =>
    record.provider === 'codex' ? cost * CODEX_CREDIT_USD_RATE : cost;

  const read = new Map<ReplyRecord, { run: Run; group: Group }>();
  const runs = new Set<string>();
  const names = new Map<string, string>();
  for (const record of source.records) {
    // A fork's or a conflict copy's replies are the same runs.
    if (runs.has(record.run)) continue;
    runs.add(record.run);
    const { key, name } = source.keys(record.connectionId, record.provider, record.accountLabel);
    const id = `${record.provider} ${record.model}`;
    let model = names.get(id);
    if (model === undefined) names.set(id, (model = costModelName(record.provider, record.model)));
    const { start, waits } = record;
    const run = { start, end: Math.max(start, record.end ?? now / 1000), waits };
    let group = groups.get(`${key}\n${model}`);
    if (!group) groups.set(`${key}\n${model}`, (group = { account: key, model, hours: new Map() }));
    read.set(record, { run, group });

    const usd = record.weight == null ? null : usdOf(record, record.weight);
    let account = accounts.get(key);
    if (!account)
      accounts.set(
        key,
        (account = { key, name, provider: record.provider, usd: 0, connections: new Map() }),
      );
    account.name ||= name;
    let known = models.get(model);
    if (!known)
      models.set(model, (known = { key: model, name: model, provider: record.provider, usd: 0 }));
    if (record.connectionId)
      account.connections.set(
        record.connectionId,
        (account.connections.get(record.connectionId) ?? 0) + (usd ?? 0),
      );
    if (usd == null) {
      const running = record.end == null;
      uncounted.push({
        from: run.start * 1000,
        to: run.end * 1000,
        account: key,
        model,
        running,
      });
      continue;
    }
    account.usd += usd;
    known.usd += usd;
    const worked = workedSeconds(run, run.start, run.end) / 3600;
    for (const { at, share } of hoursOf(run, run.start, run.end)) {
      const fact = factAt(group, at);
      fact.usd += usd * share;
      if (!record.timed) continue;
      fact.timed += usd * share;
      fact.hours += worked * share;
    }
  }
  for (const part of parts) {
    const reply = read.get(part.record);
    if (!reply) continue;
    const limit = limitAt.get(part.label)!;
    const usd = part.cost == null ? null : usdOf(part.record, part.cost);
    for (const { at, share } of hoursOf(reply.run, part.from, part.to)) {
      const fact = factAt(reply.group, at);
      fact.points[limit] += part.percent * share;
      if (usd == null) continue;
      fact.paidPoints[limit] += part.percent * share;
      fact.paid[limit] += usd * share;
    }
  }
  for (const { hours } of groups.values()) {
    const own = [...hours.values()];
    const { paidPoints, paid } = tallyOf(own, limits.length);
    for (const fact of own)
      fact.expected = fact.paid.map((usd, n) => (usd > 0 ? (usd * paidPoints[n]) / paid[n] : 0));
  }
  return {
    facts: [...groups.values()]
      .flatMap((group) => [...group.hours.values()])
      .sort((a, b) => a.at - b.at),
    limits,
    accounts,
    models,
    uncounted,
  };
}

export const costRanges = [
  { id: 'today', name: 'Today', days: 1 },
  { id: 'week', name: '7 days', days: 7 },
  { id: 'month', name: '4 weeks', days: 28 },
  { id: 'quarter', name: '12 weeks', days: 84 },
  { id: 'all', name: 'All', days: 0 },
] as const;
export type CostRange = (typeof costRanges)[number]['id'];

/** A day's start on the reader's clock, `shift` days from the day of `ms`. */
function dayStart(ms: number, shift = 0) {
  const day = new Date(ms);
  day.setHours(0, 0, 0, 0);
  day.setDate(day.getDate() + shift);
  return day.getTime();
}

export type CostPeriod = {
  from: number;
  to: number;
  /** Whole days of the reader's clock, today's included. */
  days: number;
  /** As many days before it, up to the same time of day, where the replies go back that far. */
  before: { from: number; to: number } | null;
};

/** The days a range covers: today and those before it, whole weeks so weekdays compare. */
export function costPeriod(range: CostRange, facts: CostFacts, now = Date.now()): CostPeriod {
  const first = facts.facts[0]?.at ?? now;
  const set = costRanges.find((choice) => choice.id === range)!.days;
  const days = set || Math.max(1, Math.round((dayStart(now) - dayStart(first)) / 86_400_000) + 1);
  const from = dayStart(now, 1 - days);
  const earlier = dayStart(from, -days);
  // The same moment that many days ago, whatever the clock did between.
  const then = new Date(now);
  then.setDate(then.getDate() - days);
  return {
    from,
    to: now,
    days,
    before: set && dayStart(first) <= earlier ? { from: earlier, to: then.getTime() } : null,
  };
}

/** What the reader chose to see, which the window keeps while it shows something else. */
export type CostChoices = {
  range: CostRange;
  /** `cost`, or a limit as it shows. */
  measure: string;
  /** Amounts as rates: dollars an hour worked, or points for every $100. */
  rate: boolean;
  split: 'account' | 'model';
  /** The one account or model everything else is about; none for all of them. */
  account: string;
  model: string;
};
export const costChoices = (): CostChoices => ({
  range: 'week',
  measure: 'cost',
  rate: false,
  split: 'account',
  account: '',
  model: '',
});

export type CostFilter = { account?: string; model?: string };
const passes = (item: { account: string; model: string }, filter: CostFilter) =>
  (!filter.account || item.account === filter.account) &&
  (!filter.model || item.model === filter.model);

export const inPeriod = (
  facts: readonly CostFact[],
  period: { from: number; to: number },
  filter: CostFilter = {},
) => facts.filter((fact) => fact.at >= period.from && fact.at < period.to && passes(fact, filter));

/** How many replies of a period are missing from its costs: still running, or never told one. */
export function uncountedReplies(facts: CostFacts, period: CostPeriod, filter: CostFilter = {}) {
  const missing = facts.uncounted.filter(
    (reply) => reply.to >= period.from && reply.from < period.to && passes(reply, filter),
  );
  const running = missing.filter((reply) => reply.running).length;
  return { running, unpriced: missing.length - running };
}

/**
 * Since when replies record the time they worked, when some of these facts' costs are older: an
 * hour's price leaves those out.
 */
export function timedSince(facts: CostFacts, shown: readonly CostFact[]): number | null {
  const since = facts.facts.find((fact) => fact.hours > 0)?.at ?? Infinity;
  return shown.some((fact) => fact.usd > 0 && fact.at < since) ? since : null;
}

/** How much of its hour a fact counts for in a period that ends at `until`. */
const partUntil = (fact: CostFact, until: number) =>
  Math.min(1, Math.max(0, (until - fact.at) / HOUR_MS));

export function tallyOf(facts: readonly CostFact[], limits: number, until = Infinity): Tally {
  const tally = emptyTally(limits);
  for (const fact of facts) addTally(tally, fact, partUntil(fact, until));
  return tally;
}

export function tallyBy(
  facts: readonly CostFact[],
  limits: number,
  key: 'account' | 'model',
  until = Infinity,
): Map<string, Tally> {
  const tallies = new Map<string, Tally>();
  for (const fact of facts) {
    let tally = tallies.get(fact[key]);
    if (!tally) tallies.set(fact[key], (tally = emptyTally(limits)));
    addTally(tally, fact, partUntil(fact, until));
  }
  return tallies;
}

/** What the report shows: dollars, or the limit at this place of `CostFacts.limits`. */
export type CostMeasure = 'cost' | number;

/**
 * A rate needs this much behind it: six minutes of work, or two points of a limit and dollars that
 * normally take as many. Without the dollars, an hour whose limit was mostly used outside Agent
 * Studio stood out instead of being left out: 7 points for $0.50, 54 times that account and model's
 * rate, flattened every other column of the user's report.
 */
const RATE_POINTS = 2;
const RATE_HOURS = 0.1;

/**
 * The amount a tally holds of a measure: dollars or points, or as a rate, dollars an hour of work
 * or points for every $100, when enough is behind it to tell.
 */
export function costValue(tally: Tally, measure: CostMeasure, rate: boolean): number | null {
  if (measure === 'cost')
    return !rate ? tally.usd : tally.hours >= RATE_HOURS ? tally.timed / tally.hours : null;
  if (!rate) return tally.points[measure];
  const behind = Math.min(tally.paidPoints[measure], tally.expected[measure]);
  return behind >= RATE_POINTS ? (100 * tally.paidPoints[measure]) / tally.paid[measure] : null;
}

/** What a rate was read from: `12% for $240`, `$120 in 4.2 h`. */
export const rateNote = (tally: Tally, measure: CostMeasure) =>
  measure === 'cost'
    ? `${costText(tally.timed, 'cost')} in ${hoursText(tally.hours)}`
    : `${costText(tally.paidPoints[measure], measure)} for ${costText(tally.paid[measure], 'cost')}`;

/** What a whole limit took in dollars, when enough of it was used to tell. */
export function fullLimit(tally: Tally, measure: CostMeasure): number | null {
  const rate = measure === 'cost' ? null : costValue(tally, measure, true);
  return rate ? 10_000 / rate : null;
}

export type CostBucket = { start: number; end: number; facts: CostFact[] };
export type CostUnit = 'hour' | 'day' | 'week' | 'month';

/**
 * A period cut into columns: a day's hours, days while they fit in `room` columns, else weeks that
 * end today, else months.
 */
export function costBuckets(
  facts: readonly CostFact[],
  period: CostPeriod,
  room: number,
): { unit: CostUnit; buckets: CostBucket[] } {
  const { to, days } = period;
  const starts: number[] = [];
  let unit: CostUnit;
  if (days === 1) {
    unit = 'hour';
    const end = dayStart(period.from, 1);
    for (let at = period.from; at < end; at += HOUR_MS) starts.push(at);
    starts.push(end);
  } else if (days <= Math.max(7, room)) {
    unit = 'day';
    for (let n = 0; n <= days; n++) starts.push(dayStart(period.from, n));
  } else if (Math.ceil(days / 7) <= Math.max(1, room)) {
    unit = 'week';
    for (let n = Math.ceil(days / 7); n >= 0; n--) starts.push(dayStart(to, 1 - 7 * n));
  } else {
    unit = 'month';
    const month = new Date(period.from);
    month.setHours(0, 0, 0, 0);
    month.setDate(1);
    while (month.getTime() <= to) {
      starts.push(month.getTime());
      month.setMonth(month.getMonth() + 1);
    }
    starts.push(month.getTime());
  }
  const buckets = starts
    .slice(0, -1)
    .map((start, n): CostBucket => ({ start, end: starts[n + 1], facts: [] }));
  let n = 0;
  for (const fact of facts) {
    while (n < buckets.length && fact.at >= buckets[n].end) n++;
    if (n === buckets.length) break;
    if (fact.at >= buckets[n].start) buckets[n].facts.push(fact);
  }
  return { unit, buckets };
}

/** The hours of the week by day, Monday first, the hours of the day, and the days. */
export type CostHours<T> = { cells: T[][]; hours: T[]; weekdays: T[] };

function byHour<T>(
  facts: readonly CostFact[],
  empty: () => T,
  add: (into: T, fact: CostFact) => void,
): CostHours<T> {
  const cells = Array.from({ length: 7 }, () => Array.from({ length: 24 }, empty));
  const hours = Array.from({ length: 24 }, empty);
  const weekdays = Array.from({ length: 7 }, empty);
  for (const fact of facts) {
    const at = new Date(fact.at);
    const weekday = (at.getDay() + 6) % 7;
    add(cells[weekday][at.getHours()], fact);
    add(hours[at.getHours()], fact);
    add(weekdays[weekday], fact);
  }
  return { cells, hours, weekdays };
}

/** Amounts by day of the week and hour of the day. */
export const costHours = (facts: readonly CostFact[], limits: number): CostHours<Tally> =>
  byHour(facts, () => emptyTally(limits), addTally);

/**
 * Points of normal use that every hour is read with beside its own, so that one with little behind
 * it stays near normal. Hours read from half of the user's days told the other half best with about
 * as many (80 to 160, 2026-12-06) on the 5-hour limit over 12 weeks, where hours do differ, and an
 * amount worked out from the replies shown instead could be off by 50 points of percent.
 */
const NORMAL_POINTS = 100;

/**
 * How much more or less of a limit each hour took than normal, in percent (requested 2026-12-06).
 * Normal is what the same account and model took for their dollars over all of these facts. An
 * hour's plain points for $100 mostly tell who worked then and with what, since the user's accounts
 * differ threefold and their models twofold; beside normal, only the hour is left. None when one
 * account and one model did it all, whose points for $100 already compare.
 */
export function hoursAgainstNormal(
  facts: readonly CostFact[],
  limit: number,
): CostHours<number | null> | null {
  const used = new Map<string, { points: number; usd: number }>();
  const pairOf = (fact: CostFact) => `${fact.account}\n${fact.model}`;
  for (const fact of facts) {
    if (!(fact.paid[limit] > 0)) continue;
    const pair = used.get(pairOf(fact)) ?? { points: 0, usd: 0 };
    pair.points += fact.paidPoints[limit];
    pair.usd += fact.paid[limit];
    used.set(pairOf(fact), pair);
  }
  if (used.size < 2) return null;
  const { cells, hours, weekdays } = byHour(
    facts,
    () => ({ took: 0, normal: 0 }),
    (hour, fact) => {
      if (!(fact.paid[limit] > 0)) return;
      const { points, usd } = used.get(pairOf(fact))!;
      hour.took += fact.paidPoints[limit];
      hour.normal += (fact.paid[limit] * points) / usd;
    },
  );
  const against = ({ took, normal }: { took: number; normal: number }) =>
    normal < RATE_POINTS ? null : 100 * ((took + NORMAL_POINTS) / (normal + NORMAL_POINTS) - 1);
  return {
    cells: cells.map((day) => day.map(against)),
    hours: hours.map(against),
    weekdays: weekdays.map(against),
  };
}

/** An account or a model in a list of them. */
export type CostRow = {
  key: string;
  value: number | null;
  /** Its part of the list's total; none of a rate. */
  share: number | null;
  change: string;
  tally: Tally;
};

/**
 * The accounts or models that had any of a measure, and those `always` listed, the one with the
 * most first. One whose rate too little tells comes after the others.
 */
export function costRows(
  tallies: ReadonlyMap<string, Tally>,
  before: ReadonlyMap<string, Tally> | null,
  limits: number,
  measure: CostMeasure,
  rate: boolean,
  always: readonly string[] = [],
): CostRow[] {
  const none = emptyTally(limits);
  const amount = (tally: Tally) => costValue(tally, measure, false) ?? 0;
  let total = 0;
  for (const tally of tallies.values()) total += amount(tally);
  const used = [...tallies.keys()].filter((key) => amount(tallies.get(key)!) > 0);
  return [...new Set([...used, ...always])]
    .map((key): CostRow => {
      const tally = tallies.get(key) ?? none;
      const value = costValue(tally, measure, rate);
      const was = before && costValue(before.get(key) ?? none, measure, rate);
      const share = rate || !total ? null : amount(tally) / total;
      return { key, value, share, change: costChange(value, was), tally };
    })
    .sort(
      (a, b) =>
        (b.value ?? -1) - (a.value ?? -1) ||
        amount(b.tally) - amount(a.tally) ||
        a.key.localeCompare(b.key),
    );
}

/** A part of a chart: an account or a model, or the rest of them together. */
export type CostSeries = { key: string; name: string; color: string };
export const REST = '';

/**
 * The accounts or models a stacked chart shows: those with the most of the measure, the rest
 * together as Other once there are more than `most`.
 */
export function topSeries(
  tallies: ReadonlyMap<string, Tally>,
  measure: CostMeasure,
  most = 7,
): { top: string[]; rest: boolean } {
  const ranked = [...tallies]
    .map(([key, tally]) => ({ key, value: costValue(tally, measure, false) ?? 0 }))
    .filter((item) => item.value > 0)
    .sort((a, b) => b.value - a.value || a.key.localeCompare(b.key));
  if (ranked.length <= most) return { top: ranked.map((item) => item.key), rest: false };
  return { top: ranked.slice(0, most - 1).map((item) => item.key), rest: true };
}

/** What each series had of a measure in some facts; the rest of them is what no other had. */
export function seriesParts(
  facts: readonly CostFact[],
  limits: number,
  measure: CostMeasure,
  split: 'account' | 'model',
  series: readonly { key: string }[],
): number[] {
  const amounts = new Map<string, number>();
  for (const [key, tally] of tallyBy(facts, limits, split)) {
    const own = series.some((item) => item.key === key) ? key : REST;
    amounts.set(own, (amounts.get(own) ?? 0) + (costValue(tally, measure, false) ?? 0));
  }
  return series.map(({ key }) => amounts.get(key) ?? 0);
}

/** How much of its color a chart gives the first, second, … holder of the same one. */
const SHADES = [100, 62, 40, 26];
const shaded = (color: string, shade: number) =>
  shade === 0
    ? color
    : `color-mix(in oklab, ${color} ${SHADES[Math.min(shade, SHADES.length - 1)]}%, var(--surface-1))`;

const bySpend = (a: { key: string; usd: number }, b: { key: string; usd: number }) =>
  b.usd - a.usd || a.key.localeCompare(b.key);

/**
 * Each account's color in the report: its own, that of the record its replies used most when each
 * computer holds one of it, else another of its records' when an account that spent more has that
 * one, else a paler shade of it. All of its replies decide, whatever the report shows, so a color
 * never changes hands as the range or the filters do. Accounts without a reply come last.
 */
export function costAccountColors(
  facts: CostFacts,
  fleet: Pick<Fleet, 'accounts' | 'connections'>,
  colors: ReadonlyMap<string, AccountColor>,
): Map<string, { mark: AccountColorName; color: string }> {
  const owner = new Map(
    fleet.connections.map((connection) => [connection.id, connection.accountId]),
  );
  const keyOf = (account: Fleet['accounts'][number]) =>
    `${account.provider}:${account.name.trim().toLowerCase()}`;
  const taken = new Map<AccountColorName, number>();
  const chosen = new Map<string, { mark: AccountColorName; color: string }>();
  const choose = (key: string, connections?: ReadonlyMap<string, number>) => {
    const spent = new Map<string, number>();
    for (const [connection, usd] of connections ?? []) {
      const id = owner.get(connection);
      if (id) spent.set(id, (spent.get(id) ?? 0) + usd);
    }
    const own = fleet.accounts
      .filter((account) => keyOf(account) === key)
      .sort((a, b) => (spent.get(b.id) ?? -1) - (spent.get(a.id) ?? -1))
      .map((account) => shownAccountColor(colors.get(account.id)?.color));
    const mark = own.find((name) => !taken.has(name)) ?? own[0] ?? 'gray';
    const shade = taken.get(mark) ?? 0;
    taken.set(mark, shade + 1);
    chosen.set(key, { mark, color: shaded(`var(--account-${mark})`, shade) });
  };
  for (const { key, connections } of [...facts.accounts.values()].sort(bySpend))
    choose(key, connections);
  for (const account of fleet.accounts) if (!chosen.has(keyOf(account))) choose(keyOf(account));
  return chosen;
}

// The lines with a chart color of their own (`--chart-<line>` in theme.css); others share Other's.
const chartLines = new Set<string>([
  'opus',
  'fable',
  'sonnet',
  'haiku',
  'mythos',
  'astra',
  'sol',
  'luna',
  'terra',
  'gpt',
]);

/**
 * Each model's color in the report: its line's, paler for the line's less used versions. Gemini's
 * models share one color as GPT's of no named line do, since no color per Gemini line stays apart
 * from the others on the palette's checks.
 */
export function costModelColors(facts: CostFacts): Map<string, string> {
  const taken = new Map<string, number>();
  const chosen = new Map<string, string>();
  for (const model of [...facts.models.values()].sort(bySpend)) {
    const line = modelMark(model.provider as ProviderId, model.name).line;
    const token =
      model.provider === 'gemini'
        ? 'var(--chart-gemini)'
        : line && chartLines.has(line)
          ? `var(--chart-${line})`
          : 'var(--chart-rest)';
    const shade = taken.get(token) ?? 0;
    taken.set(token, shade + 1);
    chosen.set(model.key, shaded(token, shade));
  }
  return chosen;
}

const usd = (digits: number) =>
  new Intl.NumberFormat('en-US', {
    style: 'currency',
    currency: 'USD',
    minimumFractionDigits: digits,
    maximumFractionDigits: digits,
  });
const whole = usd(0);
const cents = usd(2);
const compactUsd = new Intl.NumberFormat('en-US', {
  style: 'currency',
  currency: 'USD',
  notation: 'compact',
  minimumFractionDigits: 0,
  maximumFractionDigits: 1,
});
const compact = new Intl.NumberFormat('en-US', { notation: 'compact', maximumFractionDigits: 1 });

/** `$12,345`, `$38.20`, `<$0.01`; `2.4%`, `1,420%`. */
export function costText(value: number | null, measure: CostMeasure): string {
  if (value == null) return '—';
  if (measure === 'cost') {
    if (value <= 0) return '$0';
    if (value < 0.005) return '<$0.01';
    return value >= 99.995 ? whole.format(value) : cents.format(value);
  }
  if (value <= 0) return '0%';
  if (value < 0.05) return '<0.1%';
  return `${value.toLocaleString('en-US', { maximumFractionDigits: value < 9.95 ? 1 : 0 })}%`;
}

/** The same where there is little room, as on an axis: `$1.2K`, `1.4K%`. */
export function costMark(value: number | null, measure: CostMeasure): string {
  if (value == null) return '';
  if (value > 0 && value < 1000) return costText(value, measure).replace(/\.00$|\.0%$/, '');
  return measure === 'cost' ? compactUsd.format(value) : `${compact.format(value)}%`;
}

const signed = (percent: number) => {
  const whole = Math.round(percent);
  return whole > 0 ? `+${whole}%` : whole < 0 ? `−${-whole}%` : '0%';
};

/**
 * How far an amount moved from the period before, as `+18%`: nothing when there is none to compare
 * with, or so little that the share says only that.
 */
export const costChange = (now: number | null, before: number | null) =>
  now == null || !before || before < now / 10 ? '' : signed((now / before - 1) * 100);

/** How far an hour is from normal: `15% more`, `4% less`, `Normal`. */
export function normalText(percent: number | null): string {
  if (percent == null) return '—';
  const whole = Math.round(percent);
  return whole > 0 ? `${whole}% more` : whole < 0 ? `${-whole}% less` : 'Normal';
}

/** The same where there is little room, as on an axis: `+15%`, `−4%`. */
export const normalMark = (percent: number | null) => (percent == null ? '' : signed(percent));

/** Round values up an axis, from 0 to the first that covers `max`. */
export function axisTicks(max: number, count = 4): number[] {
  if (!(max > 0)) return [0];
  const rough = max / count;
  const unit = 10 ** Math.floor(Math.log10(rough));
  const step = [1, 2, 2.5, 5, 10].map((n) => n * unit).find((n) => n >= rough * 0.999)!;
  const ticks = [0];
  while (ticks[ticks.length - 1] < max * 0.999)
    ticks.push(Number((ticks.length * step).toPrecision(12)));
  return ticks;
}

/**
 * Round values both ways from normal, to the first that covers the furthest of these: at least 20%,
 * so that small differences look small.
 */
export function normalTicks(values: readonly (number | null)[]): number[] {
  const furthest = Math.max(20, ...values.map((value) => Math.abs(value ?? 0)));
  const up = axisTicks(furthest, 2).slice(1);
  return [...up.map((tick) => -tick).reverse(), 0, ...up];
}

/** `4.2 h`, `<0.1 h`. */
export const hoursText = (hours: number) =>
  hours > 0 && hours < 0.05
    ? '<0.1 h'
    : `${hours.toLocaleString('en-US', { maximumFractionDigits: hours < 99.95 ? 1 : 0 })} h`;

const on = (ms: number, options: Intl.DateTimeFormatOptions) =>
  new Date(ms).toLocaleDateString([], options);
const hourName = (ms: number) => new Date(ms).toLocaleTimeString([], { hour: 'numeric' });
const timeName = (ms: number) =>
  new Date(ms).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' });

const hourOf = (hour: number) => new Date(2026, 0, 5, hour).getTime();
/** An hour of the day on the reader's clock: `10 AM`, or `10`. */
export const hourLabel = (hour: number) => hourName(hourOf(hour));
/** The same whole: `10:00 AM – 11:00 AM`, or `10:00 – 11:00`. */
export const hourSpan = (hour: number) =>
  `${timeName(hourOf(hour))} – ${timeName(hourOf(hour + 1))}`;
/** `Nov 24`. */
export const dayLabel = (ms: number) => on(ms, { month: 'short', day: 'numeric' });
/** A day of the week, Monday first. */
export const weekdayLabel = (weekday: number, style: 'short' | 'long' = 'short') =>
  on(new Date(2026, 0, 5 + weekday).getTime(), { weekday: style });

/** A column's name: under it, where there is room, and whole. */
export function bucketNames(bucket: CostBucket, unit: CostUnit, count: number) {
  if (unit === 'hour')
    return {
      mark: hourName(bucket.start),
      title: `${timeName(bucket.start)} – ${timeName(bucket.end)}`,
    };
  if (unit === 'day')
    return {
      mark: count <= 7 ? on(bucket.start, { weekday: 'short' }) : dayLabel(bucket.start),
      title: on(bucket.start, { weekday: 'long', month: 'short', day: 'numeric' }),
    };
  if (unit === 'week')
    return {
      mark: dayLabel(bucket.start),
      title: `${dayLabel(bucket.start)} – ${dayLabel(bucket.end - 1)}`,
    };
  return {
    mark: on(bucket.start, { month: 'short' }),
    title: on(bucket.start, { month: 'long', year: 'numeric' }),
  };
}
