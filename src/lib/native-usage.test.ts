// What the native window's port of what accounts used (native/src/usage) is compared with: what 1.x
// answers for readings, replies and chats made at random. Recorded in the port's folder, where a
// change of the rules shows as a difference:
//   UPDATE_NATIVE_USAGE=1 npx vitest run src/lib/native-usage.test.ts
//
// Opt-in: many more of them.
//   NATIVE_USAGE_CASES_OUT=<file.jsonl> npx vitest run src/lib/native-usage.test.ts
//   NATIVE_USAGE_CASES=<file.jsonl> cargo test --manifest-path native/Cargo.toml usage::differential -- --ignored
import { readFileSync, writeFileSync } from 'node:fs';
import { expect, test } from 'vitest';
import { poolUsage, type PoolReading } from './account-balance';
import { claudeCosts } from './claude-costs';
import {
  axisTicks,
  costBuckets,
  costFacts,
  costPeriod,
  costRanges,
  costRows,
  costValue,
  fullLimit,
  hoursAgainstNormal,
  costHours,
  inPeriod,
  normalTicks,
  rateNote,
  seriesParts,
  tallyBy,
  tallyOf,
  timedSince,
  topSeries,
  uncountedReplies,
  type CostMeasure,
} from './cost-report';
import type { Conversation, ProviderId } from './domain';
import { chatCache, idleCompactPlan } from './idle-compact';
import { accountKeys, estimateLimitUse, limitTotals, type LimitUse } from './limit-use';
import { createReplyReader } from './limit-replies';
import { contextPace, limitTitle, paceWords, quotaPace } from './pace';
import { accountChanges, chatSpend, earlierUsage, replyTokens } from './spend';
import { timeReport, timeReportMarkdown } from './time-report';
import {
  accountLimits,
  contextFor,
  creditReading,
  isStale,
  limitSlot,
  limitSlots,
  visibleLimits,
  type UsageSnapshot,
} from './usage';

// Hours are the reader's: these are read in UTC on both sides.
process.env.TZ = 'UTC';

/** What a limit says without its moments, in the reader's own hours and words: each side's tests hold those. */
const timeless = (says: string) =>
  says.replace(/ by (?!now,)[^,]+,/, ' by then,').replace(/\. Resets .+$/, '. Resets then.');

const folder = new URL('../../native/src/usage/', import.meta.url);

/** A seeded generator, so a run can be made again. */
function random(seed: number) {
  let state = seed >>> 0;
  const next = () => {
    state = (state + 0x6d2b79f5) >>> 0;
    let t = state;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  const below = (n: number) => Math.floor(next() * n);
  const pick = <T>(items: readonly T[]): T => items[below(items.length)];
  const between = (from: number, to: number) => from + next() * (to - from);
  return { next, below, pick, between, chance: (p: number) => next() < p };
}
type Random = ReturnType<typeof random>;

/** Numbers to ten digits, which both sides agree to however each adds them up. */
const digits = (value: unknown): unknown => {
  if (typeof value === 'number')
    return Number.isFinite(value) ? Number(value.toPrecision(10)) : null;
  if (Array.isArray(value)) return value.map(digits);
  if (value && typeof value === 'object')
    return Object.fromEntries(Object.entries(value).map(([key, item]) => [key, digits(item)]));
  return value ?? null;
};

const DAY = 86_400;
const NOW = Date.parse('2026-12-22T15:20:30.000Z');
const cents = (value: number) => Math.round(value * 100) / 100;

// ---- Readings ------------------------------------------------------------------------------------

function someWindow(
  r: Random,
  provider: string,
  id: string,
  minutes: number,
  model: string | null,
) {
  const at = NOW / 1000;
  const reset = at + r.between(-0.1, 1) * minutes * 60;
  const names: Record<number, string> = {
    180: '3-hour',
    300: '5-hour',
    10080: 'Weekly',
    40320: '28-day',
    43200: '30-day',
  };
  return {
    id,
    label: model && minutes !== 300 ? `${model} weekly` : names[minutes],
    usedPercent: r.chance(0.07) ? null : r.pick([0, 100, r.below(101), cents(r.between(0, 104))]),
    resetsAt: r.pick([Math.round(reset), new Date(reset * 1000).toISOString(), null]),
    windowMinutes: r.chance(0.05) ? null : minutes,
    model,
    bucket: provider === 'codex' && !model ? 'codex' : (model ?? provider),
    ...(r.chance(0.3) ? { checkedAt: Math.round(at - r.below(600)) } : {}),
  };
}

function someSnapshot(r: Random, provider: ProviderId): UsageSnapshot {
  const scoped = { claude: 'fable', codex: 'GPT-5.3-Codex-Spark', gemini: 'pro' }[provider];
  const windows = [
    ...(r.chance(0.8)
      ? [someWindow(r, provider, 'five_hour', r.pick([300, 300, 300, 180]), null)]
      : []),
    ...(r.chance(0.9) ? [someWindow(r, provider, 'seven_day', 10080, null)] : []),
    ...(r.chance(0.5) ? [someWindow(r, provider, 'scoped', r.pick([300, 10080]), scoped)] : []),
    ...(r.chance(0.3)
      ? [someWindow(r, provider, 'month', r.pick([43200, 43200, 40320]), null)]
      : []),
  ];
  const maybe = <T>(value: T) => (r.chance(0.15) ? null : value);
  return {
    provider,
    connectionId: 'c1',
    checkedAt: Math.round(NOW / 1000 - r.pick([0, 20, 170, 190, 4000])),
    windows: windows as UsageSnapshot['windows'],
    context: r.chance(0.5)
      ? { model: r.pick(['claude-fable-5-2', 'claude-opus-5-5']), tokens: 1_000_000, source: 'CLI' }
      : null,
    credits: r.chance(0.3)
      ? null
      : provider === 'codex'
        ? {
            kind: 'codex',
            balance: maybe(r.pick([0, 0.2, 4322.4487, 25000, cents(r.between(0, 9000))])),
            hasCredits: maybe(r.chance(0.5)),
            unlimited: maybe(r.chance(0.2)),
            resetCredits: maybe(r.below(4)),
          }
        : {
            kind: 'claude',
            enabled: maybe(r.chance(0.7)),
            used: maybe(cents(r.between(0, 200))),
            limit: maybe(cents(r.between(0, 300))),
            currency: maybe(r.pick(['USD', 'BRL', 'JPY', 'usd'])),
            usedPercent: maybe(cents(r.between(0, 120))),
          },
    ...(r.chance(0.2) ? { partial: true } : {}),
    detail: '',
  };
}

function limitCase(r: Random) {
  const provider = r.pick(['claude', 'codex', 'gemini'] as const);
  const snapshot = r.chance(0.9) ? someSnapshot(r, provider) : undefined;
  const model = r.pick(['', 'opus', 'fable', 'gpt-5.3-codex-spark']);
  const [checking, failed, renewing] = [r.chance(0.4), r.chance(0.15), r.chance(0.4)];
  const expected = r.chance(0.3) ? limitSlots.filter(() => r.chance(0.6)) : null;
  const settings = { provider, model, reasoning: '' as const, instructions: '' };
  const visible = visibleLimits(snapshot, settings, checking, expected ?? undefined);
  const windows = snapshot?.windows ?? [];
  const shown = (window: (typeof windows)[number]) => [window.id, window.label, window.usedPercent];
  return {
    rule: 'limits',
    ...{
      provider,
      model,
      checking,
      failed,
      renewing,
      expected,
      snapshot: snapshot ?? null,
      now: NOW,
    },
    visible: visible.map((window) => [...shown(window), limitSlot(window)]),
    account: accountLimits(snapshot, provider, checking).map(shown),
    paces: digits(
      windows.map((window) => {
        const pace = quotaPace(window, snapshot, NOW, failed, renewing);
        const { state, guide, allowance, allowanceUnit } = pace;
        const old = failed || isStale(snapshot, window, NOW, renewing);
        return {
          state,
          words: paceWords(window.usedPercent, pace),
          says: timeless(limitTitle(window, pace, NOW, old)),
          guide,
          allowance,
          unit: allowance == null ? null : allowanceUnit,
        };
      }),
    ),
    stale: windows.map((window) => isStale(snapshot, window, NOW, renewing)),
    credits: creditReading(provider, snapshot),
  };
}

function poolCase(r: Random) {
  const provider = r.pick(['claude', 'codex'] as const);
  const readings: PoolReading[] = Array.from({ length: 1 + r.below(4) }, (_, n) => ({
    connectionId: `c${n}`,
    snapshot: r.chance(0.8) ? someSnapshot(r, provider) : undefined,
    loading: r.chance(0.3),
    failed: r.chance(0.15),
    expected: r.chance(0.6) ? limitSlots.filter(() => r.chance(0.6)) : undefined,
  }));
  return {
    rule: 'pool',
    ...{ provider, now: NOW, readings },
    limits: digits(
      poolUsage(provider, readings, NOW).map(
        ({ id, counted, unread, usedPercent, pace: { state, expectedPercent } }) => ({
          ...{ id, counted, unread, usedPercent, expectedPercent, state },
        }),
      ),
    ),
  };
}

// ---- Replies -------------------------------------------------------------------------------------

const models = {
  claude: ['claude-opus-5-5', 'claude-fable-5-2', 'claude-haiku-4-5-20251001', 'claude-sonnet-5-5'],
  codex: ['gpt-6.2-astra', 'gpt-6.3-sol', 'gpt-6-luna'],
  gemini: ['gemini-4-neon', 'gemini-3.7-flash', 'gemini-9-ultra'],
};
const kinds = [
  ...['startup', 'waiting', 'thinking', 'writing', 'calls', 'commands', 'tools', 'agents'],
  ...['user', 'background', 'held', 'resting', 'hooks', 'compaction', 'later-kind'],
];

/** Where a reply's time went, as its ledger has it. The first version has none of reading. */
function someTime(r: Random, durationMs: number, steps: boolean) {
  const version = r.pick([1, 2]);
  const known = version === 1 ? kinds : [...kinds, 'reading', 'reading'];
  const named: string[] = [];
  const runs: number[] = [];
  const spent: Record<string, number> = {};
  let left = durationMs;
  for (let n = 3 + r.below(14); n > 0 && left > 0; n--) {
    const ms = n === 1 ? left : Math.min(left, 1 + r.below(Math.ceil((2 * left) / n)));
    const kind = r.pick(known);
    if (!named.includes(kind)) named.push(kind);
    runs.push(named.indexOf(kind), ms);
    spent[kind] = (spent[kind] ?? 0) + ms;
    left -= ms;
  }
  const marks = (count: number) =>
    Array.from({ length: count }, () => r.below(durationMs)).sort((a, b) => a - b);
  return {
    ...{ version, revision: 1, runId: 'r', spent, requests: r.below(40), retries: r.below(2) },
    ...(r.chance(0.9) ? { timeline: { kinds: named, runs } } : {}),
    ...(steps
      ? {
          steps: marks(r.below(6)).map((at) => ({
            at,
            ...(r.chance(0.85) ? { title: r.pick(['Read', 'Write', 'Check it']) } : {}),
          })),
          notes: marks(r.below(5)).map((at, n) => ({ at, id: `note-${n}` })),
        }
      : {}),
  };
}

type Reply = {
  id: string;
  chat: number;
  provider: ProviderId;
  connection: string;
  account: string;
  model: string;
  start: number;
  end: number;
  cost: number;
};

/** Weeks of chats of a few accounts, whose limits climb with what the replies cost. */
function someWorkspace(r: Random, replies: number) {
  const accounts = [
    { id: 'a1', provider: 'claude', name: 'Main', purpose: 'work' },
    { id: 'a2', provider: 'claude', name: 'main ', purpose: 'work' },
    { id: 'a3', provider: 'claude', name: 'Other', purpose: 'work' },
    { id: 'a4', provider: 'codex', name: 'Main', purpose: 'work' },
    { id: 'a5', provider: 'gemini', name: 'Lab', purpose: 'work' },
  ] as const;
  const connections = accounts.map(({ id }, n) => ({
    ...{ id: `c${n + 1}`, accountId: id, environmentId: 'e', profile: 'existing' },
  }));
  const span = r.pick([2, 12, 45]) * DAY;
  const from = NOW / 1000 - span;
  const chats = 2 + r.below(6);
  // A dollar of Fable takes more of a limit than one of Opus, and each account's limits differ.
  const scale = new Map(
    accounts.map(({ name, provider }) => [
      `${provider}:${name.trim().toLowerCase()}`,
      r.between(0.4, 2),
    ]),
  );
  const made: Reply[] = Array.from({ length: replies }, (_, n) => {
    const owner = r.pick([0, 0, 0, 1, 2, 2, 3, 3, 4]);
    const { provider, name } = accounts[owner];
    const start = Math.floor(from + r.next() * span * 0.98);
    const long = r.chance(0.2) ? r.between(3600, 5 * 3600) : r.between(5, 2400);
    return {
      id: `m${n}`,
      chat: r.below(chats),
      provider,
      connection: connections[owner].id,
      account: `${provider}:${name.trim().toLowerCase()}`,
      model: r.pick(models[provider]),
      start,
      end: Math.floor(Math.min(NOW / 1000, start + long)),
      cost: cents(r.between(0.05, 20)),
    };
  }).sort((a, b) => a.start - b.start);
  const limits = [
    { id: 'five_hour', label: '5-hour', long: 5 * 3600, rate: 3, model: '' },
    { id: 'seven_day', label: 'Weekly', long: 7 * DAY, rate: 0.4, model: '' },
    { id: 'fable-weekly', label: 'fable · Fable weekly', long: 7 * DAY, rate: 0.7, model: 'fable' },
  ];
  // Now and then a provider gives some of a week back.
  const gift = r.chance(0.4) ? { at: from + r.next() * span, left: r.between(0, 0.6) } : undefined;
  const reading = (account: string, provider: string, at: number) => ({
    checkedAt: Math.floor(at),
    windows: limits
      .filter((limit) => !limit.model || provider === 'claude')
      .map(({ id, label, long, rate, model }) => {
        const began = Math.floor(at / long) * long;
        let level = 0;
        for (const reply of made) {
          if (reply.account !== account || reply.start >= at || reply.end <= began) continue;
          if (model && !reply.model.includes(model)) continue;
          const ran = Math.min(reply.end, at) - Math.max(reply.start, began);
          const line = reply.model.includes('fable') ? 2 : 1;
          level += (reply.cost * line * rate * ran) / Math.max(1, reply.end - reply.start);
        }
        level *= scale.get(account)!;
        if (gift && long > DAY && began < gift.at && gift.at <= at) level *= gift.left;
        const reset = began + long;
        return {
          ...{ id, label },
          usedPercent: Math.min(100, Math.floor(level)),
          resetsAt:
            provider === 'codex'
              ? reset
              : new Date(reset * 1000 - r.below(900)).toISOString().replace('Z', '+00:00'),
        };
      }),
    balance: null,
    extraUsed: null,
    currency: null,
  });
  const totals = new Map<number, { input: number; output: number; cachedInput: number }>();
  const running = new Map<string, number>();
  const conversations = Array.from({ length: chats }, (_, n) => ({
    id: `chat-${n}`,
    title: `Chat ${n}`,
    settings: {
      provider: 'claude',
      model: 'opus',
      reasoning: '',
      instructions: '',
      connectionId: 'c1',
    },
    messages: [] as Record<string, unknown>[],
  }));
  for (const [n, reply] of made.entries()) {
    const { provider, connection, account, model, start, end, cost } = reply;
    const durationMs = (end - start) * 1000 + r.below(900);
    const live = n > made.length - 4 && r.chance(0.5);
    const timed = r.chance(0.6);
    const usage: Record<string, unknown> = {
      revision: 1,
      scope: r.chance(0.93) ? 'reply' : 'session',
      ...(r.chance(0.9) ? { model } : {}),
      input: Math.round(cost * 90_000),
      cachedInput: Math.round(cost * 60_000),
      output: Math.round(cost * 9_000),
    };
    if (provider === 'claude') {
      // A CLI of its own goes on from the chat's total, where the reply did not save its start.
      const before = running.get(connection) ?? 0;
      const own = r.chance(0.12);
      if (r.chance(0.92)) usage.costUsd = own && !r.chance(0.5) ? cents(before + cost) : cost;
      if (r.chance(0.5)) usage.costFrom = before;
      running.set(connection, before + cost);
    } else if (provider === 'codex') {
      if (r.chance(0.2)) usage.replyCredits = cost;
      const was = totals.get(reply.chat) ?? { input: 0, output: 0, cachedInput: 0 };
      const now = {
        input: was.input + (usage.input as number),
        output: was.output + (usage.output as number),
        cachedInput: was.cachedInput + (usage.cachedInput as number),
      };
      if (r.chance(0.4)) usage.own = { input: usage.input, output: usage.output };
      Object.assign(usage, now);
      totals.set(reply.chat, r.chance(0.1) ? { input: 0, output: 0, cachedInput: 0 } : now);
    }
    const read = r.chance(0.94);
    conversations[reply.chat].messages.push({
      id: reply.id,
      role: 'assistant',
      blocks: [],
      status: live ? 'running' : r.pick(['complete', 'complete', 'complete', 'error', 'cancelled']),
      createdAt: new Date(start * 1000 + r.below(900)).toISOString(),
      ...(live ? {} : { durationMs }),
      ...(r.chance(0.97) ? { runId: r.chance(0.02) ? 'm1' : reply.id } : {}),
      ...(r.chance(0.9) ? { modelName: model.includes('opus') ? 'Opus 5.5' : model } : {}),
      executionLabel: `${account.split(':')[1]} · Desktop / Windows`,
      ...(r.chance(0.95)
        ? {
            settings: {
              ...{ provider, model: '', reasoning: '', instructions: '' },
              connectionId: r.chance(0.95) ? connection : 'gone',
              ...(r.chance(0.1) ? { fastMode: true } : {}),
            },
          }
        : {}),
      ...(r.chance(0.95) ? { usage } : {}),
      ...(read
        ? {
            accountUsage: {
              ...{ version: 1, revision: 2, runId: reply.id },
              before: r.chance(0.97) ? reading(account, provider, start) : null,
              after: live || r.chance(0.04) ? null : reading(account, provider, end),
            },
          }
        : {}),
      ...(timed && !live ? { timeSpent: someTime(r, durationMs, false) } : {}),
    });
  }
  const live = accounts.slice(0, 4).flatMap(({ provider, name }, n) => {
    if (r.chance(0.3)) return [];
    const { checkedAt, windows } = reading(
      `${provider}:${name.trim().toLowerCase()}`,
      provider,
      NOW / 1000,
    );
    return [
      {
        ...{ provider, connectionId: `c${n + 1}`, checkedAt, context: null, detail: '' },
        windows: windows.map((window) => ({
          ...window,
          windowMinutes: null,
          model: window.id === 'fable-weekly' ? 'fable' : null,
          bucket: provider,
        })),
      } as UsageSnapshot,
    ];
  });
  return { fleet: { accounts, connections }, conversations, live };
}

const used = ({ account, window, label, reset, percent, left }: LimitUse) => [
  ...[account, window, label, reset, percent, left],
];

function estimateCase(r: Random, replies: number, views: number) {
  const { fleet, conversations, live } = someWorkspace(r, replies);
  const reading = createReplyReader()(conversations);
  let step = reading.next();
  while (!step.done) step = reading.next();
  const records = step.value.flatMap((chat) => chat.records);
  const keys = accountKeys(fleet as never);
  const readings = live.map((snapshot) => ({
    ...{ connectionId: snapshot.connectionId, provider: snapshot.provider, snapshot },
  }));
  const estimate = estimateLimitUse(records, keys, readings, NOW / 1000);
  const facts = costFacts({ records, keys, readings: live }, NOW);
  const limits = facts.limits.length;
  const first = <T>(items: Iterable<T>) => r.pick([...items]);
  return {
    rule: 'estimate',
    ...{ now: NOW, fleet, conversations, live },
    records: digits(
      records.map(({ run, model, start, end, waits, timed, weight }) => [
        ...[run, model, start, end, waits.flat(), timed, weight],
      ]),
    ),
    runs: digits([...estimate.byRun].map(([run, uses]) => [run, uses.map(used)])),
    chats: digits(
      [...estimate.byChat].map(([chat, uses]) => [
        chat,
        limitTotals(uses).map(({ account, label, percent, windows }) => [
          ...[account, label, percent, windows],
        ]),
      ]),
    ),
    facts: digits({
      limits: facts.limits,
      hours: facts.facts.length,
      accounts: [...facts.accounts.values()].map(({ key, name, usd }) => [key, name, usd]),
      models: [...facts.models.values()].map(({ key, usd }) => [key, usd]),
      uncounted: facts.uncounted.length,
      whole: tallyOf(facts.facts, limits),
    }),
    views: Array.from({ length: views }, () => {
      const range = r.pick(costRanges).id;
      const measure: CostMeasure = limits && r.chance(0.6) ? r.below(limits) : 'cost';
      const rate = r.chance(0.5);
      const account = r.chance(0.25) ? first(facts.accounts.keys()) : '';
      const model = r.chance(0.25) ? first(facts.models.keys()) : '';
      const split = r.pick(['account', 'model'] as const);
      const room = r.pick([1, 6, 30, 90]);
      const period = costPeriod(range, facts, NOW);
      const filter = { account, model };
      const shown = inPeriod(facts.facts, period, filter);
      const before = period.before && inPeriod(facts.facts, period.before, filter);
      const until = period.before?.to;
      const { unit, buckets } = costBuckets(shown, period, room);
      const tallies = tallyBy(shown, limits, split);
      const series = topSeries(tallies, measure, 3);
      const holders = [...series.top, ...(series.rest ? [''] : [])].map((key) => ({ key }));
      const hours = costHours(shown, limits);
      const normal = measure === 'cost' ? null : hoursAgainstNormal(shown, measure);
      const amount = (tally: ReturnType<typeof tallyOf>) => costValue(tally, measure, rate);
      const total = tallyOf(shown, limits);
      return {
        ...{
          range,
          measure: measure === 'cost' ? null : measure,
          rate,
          account,
          model,
          split,
          room,
        },
        out: digits({
          period: [period.from, period.days, period.before?.from, until],
          total: amount(total),
          full: fullLimit(total, measure),
          note: rateNote(total, measure),
          before: before && amount(tallyOf(before, limits, until)),
          rows: costRows(
            tallies,
            before && tallyBy(before, limits, split, until),
            ...([limits, measure, rate, ['claude:other']] as const),
          ).map(({ key, value, share, change }) => [key, value, share, change]),
          unit,
          columns: buckets.map((bucket) => amount(tallyOf(bucket.facts, limits))),
          top: [series.top, series.rest],
          parts: seriesParts(shown, limits, measure, split, holders),
          hours: hours.hours.map(amount),
          day: hours.cells[1].map(amount),
          weekdays: (normal?.weekdays ?? []).concat(normal?.hours ?? []),
          ticks: axisTicks(amount(total) ?? 0),
          sides: normalTicks(normal?.hours ?? []),
          since: timedSince(facts, shown),
          missing: Object.values(uncountedReplies(facts, period, filter)),
        }),
      };
    }),
  };
}

// ---- Chats ---------------------------------------------------------------------------------------

function contextCase(r: Random) {
  const provider = r.pick(['claude', 'claude', 'codex'] as const);
  const settings = {
    ...{ provider, model: 'opus', reasoning: '' as const, instructions: '' },
    connectionId: 'c1',
  };
  const other = { ...settings, model: 'haiku' };
  const capacity = r.pick([200_000, 1_000_000]);
  let tokens = r.below(capacity / 2);
  const messages = Array.from({ length: r.below(7) }, (_, n) => {
    tokens = Math.max(0, tokens + Math.round(r.between(-0.05, 0.25) * capacity));
    const compacts = r.chance(0.3) ? capacity * 0.4 : undefined;
    return {
      id: `m${n}`,
      role: r.chance(0.25) ? 'user' : 'assistant',
      blocks: [],
      status: n > 4 && r.chance(0.5) ? 'running' : r.pick(['complete', 'complete', 'cancelled']),
      createdAt: new Date(NOW - (8 - n) * 600_000).toISOString(),
      settings: r.chance(0.9) ? settings : other,
      ...(r.chance(0.5) ? { promptTokensEstimate: 1000 } : {}),
      ...(r.chance(0.05) ? { compact: true } : {}),
      ...(r.chance(0.12)
        ? {
            compactions: [
              {
                ...{ id: 'c', revision: 1, trigger: 'auto' },
                status: r.pick(['running', 'complete']),
                usageRevision: r.pick([1, 3]),
              },
            ],
          }
        : {}),
      ...(r.chance(0.9)
        ? {
            usage: {
              revision: 2,
              model: r.pick([
                'claude-opus-5-5',
                'claude-opus-5-5',
                'claude-opus-5-5',
                '<synthetic>',
              ]),
              input: 5,
              ...(r.chance(0.9) ? { contextInput: tokens } : {}),
              ...(r.chance(0.8) ? { contextWindow: capacity } : {}),
              ...(compacts ? { compactWindow: compacts, compactAt: compacts * 0.92 } : {}),
              ...(r.chance(0.7)
                ? {
                    cache: {
                      at: new Date(NOW - r.below(80) * 60_000).toISOString(),
                      ttl: r.pick([300, 3600]),
                    },
                  }
                : {}),
            },
          }
        : {}),
    };
  });
  const own = r.chance(0.3)
    ? {
        running: r.chance(0.2),
        requested: new Date(NOW - r.below(80) * 60_000).toISOString(),
        ...(r.chance(0.5) ? { ttl: 3600 } : {}),
        compacted: r.chance(0.2),
      }
    : null;
  const listed = r.chance(0.5) ? capacity : null;
  const read = r.chance(0.4) ? { model: 'claude-opus-5-5', tokens: 200_000, source: 'CLI' } : null;
  const chat = { id: 'chat', title: '', settings, messages, archived: r.chance(0.1) };
  const conversation = chat as unknown as Conversation;
  const model = {
    ...{ id: 'opus', name: 'Opus', reasoningLevels: [], defaultReasoning: '' },
    ...{ contextWindow: listed, contextSource: listed ? 'Catalog' : null },
  };
  const context = contextFor(
    conversation,
    settings,
    '',
    model as never,
    {
      context: read,
    } as UsageSnapshot,
  );
  const pace = contextPace(conversation, settings, context);
  const requestedAt = own ? Date.parse(own.requested) : undefined;
  const turns = own ? { ...own, requestedAt } : undefined;
  const threshold = r.pick([1, 100_000]);
  const cache = chatCache(conversation, turns);
  const plan = idleCompactPlan(conversation, threshold, turns);
  return {
    rule: 'context',
    ...{ chat, settings, own, listed, read, threshold },
    out: digits({
      reported: context.reported,
      reportedModel: context.reportedModel,
      missing: context.reported == null ? context.unavailableReason : null,
      capacity: context.capacity,
      source: context.source,
      compactAt: context.compactAt,
      percent: context.percent,
      streaming: context.streaming,
      state: pace.state,
      label: pace.label,
      advice: pace.advice,
      left: pace.remainingTokens,
      exchanges: pace.repliesToWarning,
      cache: cache && [cache.ttl, cache.expiresAt],
      plan: plan && [Math.trunc(plan.due), Math.trunc(plan.until)],
    }),
  };
}

function spendCase(r: Random) {
  const { conversations } = someWorkspace(r, 10);
  const cases = conversations.map((chat) => {
    const provider = r.pick(['claude', 'codex', 'gemini'] as const);
    const messages = chat.messages as unknown as Conversation['messages'];
    for (const message of messages) {
      const points = [message.accountUsage?.before, message.accountUsage?.after];
      for (const point of points)
        if (point && r.chance(0.7))
          Object.assign(point, {
            balance: r.chance(0.7) ? cents(r.between(0, 500)) : null,
            extraUsed: r.chance(0.7) ? cents(r.between(0, 50)) : null,
            currency: 'USD',
          });
      if (message.usage && r.chance(0.3))
        Object.assign(message.usage, { sessionCredits: 12.5, sessionCostUsd: 0.5 });
    }
    const conversation = { settings: { ...chat.settings, provider }, messages };
    const earlier = earlierUsage(messages);
    const costs = claudeCosts(messages);
    return {
      ...{ provider, messages },
      out: digits({
        tokens: messages.map((message) =>
          Object.values(replyTokens(provider, message.usage, earlier.get(message.id))),
        ),
        spend: chatSpend(conversation as unknown as Conversation),
        costs: messages.map((message) => costs.get(message.id) ?? null),
        changes: messages.map((message) => accountChanges(message)),
      }),
    };
  });
  return { rule: 'spend', chats: cases.filter(({ messages }) => messages.length) };
}

const commands = [
  ...['npm run test', 'cargo build --release', 'git status', 'rg "a|b" src', 'sleep 5'],
  ...['cd app && npx vitest run\nsecond line', 'node scripts/a.mjs', 'echo `done`'],
  ...["cd /c/work/src && sed -n '95,330p' lib/story/items.rs", 'ls src; cat a.txt | head -5'],
];

function timeCase(r: Random) {
  let calls = 0;
  const some = (durationMs: number, parent?: string) => {
    const elapsedMs = r.below(Math.min(durationMs, 90_000));
    const startMs = r.below(Math.max(1, durationMs - elapsedMs));
    const command = r.chance(0.6) ? r.pick(commands) : undefined;
    const name = command
      ? 'Bash'
      : r.pick(['Read', 'Edit', 'WebSearch', 'AskUserQuestion', 'Wait for chats']);
    return {
      type: 'activity',
      text: name,
      tool: {
        id: `t${++calls}`,
        revision: 1,
        category: name === 'WebSearch' ? 'search' : 'tool',
        name,
        status: r.pick(['complete', 'complete', 'complete', 'error', 'blocked', 'running']),
        ...(command ? { command, commandRun: true } : {}),
        ...(name === 'Read' ? { operation: 'read', path: `C:\\work\\src\\${r.below(3)}.ts` } : {}),
        ...(name === 'WebSearch' ? { query: 'a | b' } : {}),
        ...(r.chance(0.95) ? { elapsedMs } : {}),
        ...(r.chance(0.8) ? { startMs } : {}),
        ...(r.chance(0.5) ? { writeMs: r.below(20_000) } : {}),
        ...(r.chance(0.2) ? { waitMs: r.below(5000) } : {}),
        ...(parent ? { parentId: parent } : {}),
        ...(r.chance(0.05) ? { background: true } : {}),
        ...{ sources: [], agents: [], facts: [] },
      },
    };
  };
  const messages = Array.from({ length: 1 + r.below(3) }, (_, n) => {
    const durationMs = 1000 + r.below(900_000);
    const agents = Array.from({ length: r.below(3) }, (_, at) => ({
      id: `agent-${n}-${at}`,
      name: `Explore ${at}`,
      status: r.pick(['complete', 'error', 'running', 'unknown']),
      ...(r.chance(0.5) ? { task: 'Look around' } : {}),
      ...(r.chance(0.8) ? { startMs: r.below(durationMs), elapsedMs: r.below(300_000) } : {}),
      ...(r.chance(0.2) ? { background: true } : {}),
    }));
    const notes = ['**Reading** the files', '# Plan', '- `one` item\nmore', ''];
    return [
      {
        ...{ id: `u${n}`, role: 'user', status: 'complete', createdAt: '' },
        blocks: [{ type: 'markdown', text: r.pick(['\n\n## Fix it\nplease', '1. **Do** it', '']) }],
      },
      {
        id: `a${n}`,
        role: 'assistant',
        status: r.chance(0.95) ? 'complete' : 'running',
        createdAt: '',
        ...(r.chance(0.9) ? { durationMs: durationMs + r.below(3000) } : {}),
        ...(r.chance(0.85) ? { timeSpent: someTime(r, durationMs, true) } : {}),
        blocks: [
          ...notes.map((text, at) => ({
            ...{ type: 'activity', text, progress: { id: `note-${at}`, revision: 1 } },
          })),
          ...Array.from({ length: r.below(8) }, () => some(durationMs)),
          ...agents.flatMap(({ id }) =>
            Array.from({ length: r.below(4) }, () => some(durationMs, id)),
          ),
          ...(agents.length
            ? [
                {
                  ...{ type: 'activity', text: 'Agents' },
                  tool: {
                    ...{ id: `g${n}`, revision: 1, category: 'agent', name: 'Agents' },
                    ...{ status: 'complete', sources: [], facts: [], agents },
                  },
                },
              ]
            : []),
          ...(r.chance(0.3)
            ? [
                {
                  ...{ type: 'activity', text: 'Release' },
                  tool: {
                    ...{ id: `p${n}`, revision: 1, category: 'tool', status: 'complete' },
                    ...{ name: 'Release the computer', sources: [], agents: [] },
                    facts: [
                      { label: 'Measurement', value: r.pick(['Clean', 'Beside other work']) },
                      ...(r.chance(0.5) ? [{ label: 'Ran beside', value: 'a\nb' }] : []),
                    ],
                  },
                },
              ]
            : []),
        ],
      },
    ];
  }).flat();
  const folder = r.chance(0.7) ? 'C:/work' : null;
  const report = timeReport(messages as unknown as Conversation['messages'], {
    folder: folder ?? undefined,
  });
  const { timeline, stepSpans, agentSpans } = report;
  return {
    rule: 'time',
    ...{ messages, folder },
    out: digits({
      ...{ ms: report.ms, replies: report.replies, missing: report.missing },
      timeline: timeline?.map(({ kind, start, ms }) => [
        kind === 'other' ? 'other' : kind,
        start,
        ms,
      ]),
      spans: [...(stepSpans ?? []), ...(agentSpans ?? [])].map(({ title, start, ms }) => [
        ...[title, start, ms],
      ]),
      steps: [...report.steps, ...report.notes].map(
        ({ title, ms, start, stretches, reply, rest }) => [
          ...[title, ms, start, stretches, reply, !!rest],
        ],
      ),
      markdown: timeReportMarkdown(report, { title: 'A | chat', scope: 'Whole chat', rows: 4 }),
    }),
  };
}

function cases(seed: number, times: number) {
  const r = random(seed);
  const many = <T>(count: number, make: (r: Random) => T) =>
    Array.from({ length: Math.round(count * times) }, () => make(r));
  return [
    ...many(30, limitCase),
    ...many(10, poolCase),
    ...many(24, contextCase),
    ...many(2, spendCase),
    ...many(6, timeCase),
    ...many(1, (r) => estimateCase(r, 40, 8)),
    ...many(2, (r) => estimateCase(r, 12, 4)),
  ];
}

test('the native window works out what accounts used alike', { timeout: 60_000 }, () => {
  expect(new Date(NOW).getHours()).toBe(15);
  const text = cases(7, 1)
    .map((item) => `${JSON.stringify(item)}\n`)
    .join('');
  const file = new URL('cases.jsonl', folder);
  if (process.env.UPDATE_NATIVE_USAGE) writeFileSync(file, text);
  expect(readFileSync(file, 'utf8').replaceAll('\r\n', '\n')).toBe(text);
});

const out = process.env.NATIVE_USAGE_CASES_OUT;
test.runIf(out)('records many more made at random', { timeout: 600_000 }, () => {
  const seed = Number(process.env.NATIVE_USAGE_SEED ?? 1);
  const many = cases(seed, Number(process.env.NATIVE_USAGE_TIMES ?? 40));
  // Months of several chats side by side, as a real workspace has them.
  const r = random(seed + 1);
  const large = Array.from({ length: 6 }, () => estimateCase(r, 600, 12));
  const lines = [...many, ...large].map((item) => `${JSON.stringify(item)}\n`);
  writeFileSync(out!, lines.join(''));
});
