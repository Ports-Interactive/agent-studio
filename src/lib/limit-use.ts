/**
 * How much of each usage limit a chat, and each of its replies, used: an estimate (requested
 * 2026-12-06: "is it possible to see exactly how much of a 5h or weekly limit did a chat used? Or
 * at least a estimation?", then the chat's part as a pattern on the composer's 5-hour and weekly
 * bars).
 *
 * No provider says how much of a limit a request used: Claude Code and Codex report only the
 * account's share used, in whole points. Every reply saves a reading of its account before and
 * after it runs (`accountUsage`, docs/USAGE.md), so the readings of all the replies of an account
 * trace that share as it climbs. Each climb goes to the replies that ran while it built up, from
 * the reading where the share last moved to the one where it moved again, in proportion to what
 * each cost meanwhile, spread evenly over its run: Claude's API-equivalent cost, the credits a
 * Codex reply used as Codex estimates them or at its model's rates, and how long each ran when one
 * cost is unknown. A chat running alone on its account so gets the climb the account reports,
 * within a point that evens out over the chat, and chats running side by side share each climb by
 * cost. A fixed rate would not do: on 2026-12-06 one account's weekly point cost between $27 and
 * $81 of API-equivalent use from one week to another. What built up since the share last moved,
 * under a point, is estimated at the rate of the account's recent climbs.
 *
 * That day nearly all of the user's limit use came through the app (1.4% of the 5-hour climbs and
 * 3.3% of the weekly ones happened while none of the account's replies ran), and 71% of replies
 * ran beside another reply of the same account.
 */
import { untrack } from 'svelte';
import { detached, liveField } from './detached';
import type { Fleet } from './fleet';
import { replyTokens, type AccountUsage } from './spend';
import type { TokenUsage } from './domain';
import type { UsageSnapshot } from './usage';

/** Readings within this of each other name the same reset: Claude's moves by under a second. */
const SAME_RESET_MS = 5 * 60_000;
/** A rate of points per cost needs this many points behind it. */
const RATE_POINTS = 2;

type Window = {
  id: string;
  label: string;
  usedPercent: number | null;
  resetsAt: string | number | null;
  model?: string | null;
  checkedAt?: number;
};
type Reading = { checkedAt: number; windows: Window[] };

/** One reply, as the estimate reads it from its saved message. */
export type ReplyRecord = {
  /** Its run, which forks and conflict copies keep, so a copied reply counts once. */
  run: string;
  conversationId: string;
  connectionId: string | null;
  provider: string;
  /** The model that answered, for a limit of one model such as Fable weekly. */
  model: string;
  /** Seconds. */
  start: number;
  /** Seconds; none while it runs, when it ends now. */
  end: number | null;
  /** What it cost: Claude's reported USD, or the credits a Codex reply used (`replyWeight`). */
  weight: number | null;
  before: Reading | null;
  after: Reading | null;
};

export type LimitUse = {
  /** The account by agent and name, which each computer it is connected on shares. */
  account: string;
  accountName: string;
  /** The limit, as readings name it: `five_hour`, `seven_day`, `fable-weekly`, … */
  window: string;
  label: string;
  /** When the limit's window resets, in milliseconds, which tells its windows apart. */
  reset: number | null;
  /** Points of the limit. */
  percent: number;
  /** Of which built up while no other chat used the account. */
  alone: number;
};

export type LimitUseEstimate = {
  /** By run, or by message for a reply without one. */
  byRun: Map<string, LimitUse[]>;
  /** By conversation: its replies' together, a fork's copied replies included. */
  byChat: Map<string, LimitUse[]>;
};

export const noLimitUse: LimitUseEstimate = { byRun: new Map(), byChat: new Map() };

/** A reset as milliseconds: Codex reports seconds, Claude a date. */
export function resetMs(value: string | number | null | undefined): number | null {
  if (value == null) return null;
  const ms = typeof value === 'number' ? (value < 1e12 ? value * 1000 : value) : Date.parse(value);
  return Number.isFinite(ms) && ms > 0 ? ms : null;
}

function sameReset(a: number | null, b: number | null) {
  return a == null ? b == null : b != null && Math.abs(a - b) <= SAME_RESET_MS;
}

/**
 * Codex's credits per million tokens of fresh input, cached input and output, by model, from its
 * rate card (https://help.openai.com/en/articles/20001106-codex-rate-card, read 2026-12-06), which
 * charges nothing for cache writes. Fast mode spends twice as much.
 */
const CODEX_RATES: Record<string, readonly [number, number, number]> = {
  '6.2-astra': [200, 10, 1000],
  '6.2-sol': [50, 2.5, 250],
  '6.1-sol': [50, 2.5, 250],
  '6.1-terra': [25, 1.25, 125],
  '6-astra': [250, 25, 1250],
  '6-sol': [50, 5, 250],
  '6-luna': [2.5, 0.25, 12.5],
  '5.6-sol': [125, 12.5, 750],
  '5.6-terra': [50, 5, 300],
  '5.6-luna': [5, 0.5, 30],
  '5.3-codex': [43.75, 4.375, 350],
  '5.2': [43.75, 4.375, 350],
};
const FAST_RATE = 2;

/**
 * A Codex model's rates, named as its replies save it (`gpt-6.2-astra`, `GPT-6.1 Terra`,
 * `gpt-6.2-astra-law`): those of the longest name it starts with, else those of its line's nearest
 * version for a model the card does not list yet, else GPT-6.2 Sol's.
 */
export function codexRates(model: string | null | undefined): readonly [number, number, number] {
  const name = (model ?? '')
    .trim()
    .toLowerCase()
    .replace(/[\s_]+/g, '-')
    .replace(/^gpt-/, '');
  const names = Object.keys(CODEX_RATES);
  const listed = names
    .filter((key) => name === key || name.startsWith(`${key}-`))
    .sort((a, b) => b.length - a.length)[0];
  if (listed) return CODEX_RATES[listed];
  const [, version, line] = /^(\d+(?:\.\d+)?)-([a-z]+)/.exec(name) ?? [];
  const nearest = names
    .filter((key) => line && key.endsWith(`-${line}`))
    .map((key) => ({ key, off: Math.abs(parseFloat(key) - parseFloat(version)) }))
    .sort((a, b) => a.off - b.off || parseFloat(b.key) - parseFloat(a.key))[0];
  return CODEX_RATES[nearest?.key ?? '6.2-sol'];
}

/**
 * What a reply cost: Claude's reported USD, or the credits a Codex reply used, as Codex estimated
 * them where it reports them, otherwise its own tokens at its model's rates (`replyTokens`, from
 * `previous`, the usage of the chat's latest earlier reply that reported tokens).
 */
export function replyWeight(
  provider: string,
  usage: TokenUsage | undefined,
  previous?: TokenUsage,
  fast = false,
): number | null {
  if (!usage || usage.scope !== 'reply') return null;
  if (provider === 'claude') return usage.costUsd ?? null;
  if (provider !== 'codex') return null;
  if (usage.replyCredits != null && usage.replyCredits > 0) return usage.replyCredits;
  const tokens = replyTokens(provider, usage, previous);
  if (tokens.input == null || tokens.output == null) return null;
  const [fresh, cached, output] = codexRates(usage.model);
  const reused = Math.min(tokens.cachedInput ?? 0, tokens.input);
  const credits =
    ((tokens.input - reused) * fresh + reused * cached + tokens.output * output) / 1e6;
  return fast ? credits * FAST_RATE : credits;
}

export type AccountKey = { key: string; name: string };
export type AccountKeys = (connectionId: string | null | undefined, provider: string) => AccountKey;

/**
 * Accounts by agent and name: the same account connected on Windows, in WSL and on the VPS shares
 * one set of limits under one name, though each computer may hold its own record of it.
 */
export function accountKeys(fleet: Pick<Fleet, 'accounts' | 'connections'>): AccountKeys {
  const accounts = new Map(fleet.accounts.map((account) => [account.id, account]));
  const owners = new Map(
    fleet.connections.map((connection) => [connection.id, accounts.get(connection.accountId)]),
  );
  return (connectionId, provider) => {
    const account = connectionId ? owners.get(connectionId) : undefined;
    return account
      ? { key: `${account.provider}:${account.name.trim().toLowerCase()}`, name: account.name }
      : { key: `${provider}:${connectionId ?? 'default'}`, name: '' };
  };
}

/** The model a limit applies to: its own field, or the prefix a saved reading's label carries. */
function windowModel(window: Window) {
  if (window.model) return window.model.toLowerCase();
  const at = window.label.indexOf(' · ');
  return at > 0 ? window.label.slice(0, at).toLowerCase() : null;
}
/** A saved reading names a model's limit `fable · Fable weekly`; it shows as `Fable weekly`. */
function windowLabel(window: Window) {
  const at = window.label.indexOf(' · ');
  if (at < 0) return window.label;
  const rest = window.label.slice(at + 3);
  return rest.toLowerCase().includes(window.label.slice(0, at).toLowerCase()) ? rest : window.label;
}

function add(map: Map<string, LimitUse[]>, key: string, use: LimitUse) {
  let uses = map.get(key);
  if (!uses) map.set(key, (uses = []));
  const same = uses.find(
    (u) => u.account === use.account && u.window === use.window && sameReset(u.reset, use.reset),
  );
  if (same) {
    same.percent += use.percent;
    same.alone += use.alone;
  } else uses.push({ ...use });
}

type Entry = { record: ReplyRecord; start: number; end: number };
type Sample = { t: number; pct: number; reset: number | null; label: string; model: string | null };
/** Points and cost of climbs whose replies all had a cost. */
type Rate = { points: number; cost: number };

/**
 * Splits the climbs of one limit of an account between the replies running while each built up.
 * `entries` are the account's replies by start, `samples` the limit's readings by time.
 */
function splitLimit(
  entries: readonly Entry[],
  samples: readonly Sample[],
  model: string | null,
  use: (record: ReplyRecord, reset: number | null, percent: number, alone: boolean) => void,
) {
  // Stretches only move later, so the replies running in each are found in one sweep.
  let next = 0;
  let open: Entry[] = [];
  const running = (s: number, e: number) => {
    while (next < entries.length && entries[next].start < e) open.push(entries[next++]);
    open = open.filter((entry) => entry.end > s - 1);
    const active = open.filter((entry) => entry.start < e && entry.end > s);
    const matching = model ? active.filter((entry) => entry.record.model.includes(model)) : [];
    return { active, matching };
  };
  // What each reply cost within the stretch, its cost spread evenly over its run, or how long it
  // ran in it.
  const weigh = (shared: Entry[], s: number, e: number, priced: boolean) =>
    shared.map((entry) => {
      const overlap = Math.max(0, Math.min(entry.end, e) - Math.max(entry.start, s));
      return priced
        ? (entry.record.weight! * overlap) / Math.max(1, entry.end - entry.start)
        : overlap;
    });
  const alone = (shared: Entry[]) =>
    new Set(shared.map((entry) => entry.record.conversationId)).size === 1;

  let rate: Rate = { points: 0, cost: 0 };
  let earlier: Rate | undefined;
  const share = (points: number, s: number, e: number, reset: number | null) => {
    if (e - s < 1) s = e - 1;
    const { active, matching } = running(s, e);
    // A model's limit climbs with that model's replies, or with another's sub-agents.
    const shared = matching.length ? matching : active;
    if (!shared.length) return;
    const priced = shared.every((entry) => entry.record.weight != null);
    let weights = weigh(shared, s, e, priced);
    let total = weights.reduce((sum, weight) => sum + weight, 0);
    if (total <= 0) {
      weights = shared.map(() => 1);
      total = shared.length;
    } else if (priced) {
      rate.points += points;
      rate.cost += total;
    }
    const by = alone(shared);
    shared.forEach((entry, n) => use(entry.record, reset, (points * weights[n]) / total, by));
  };

  type Instance = { reset: number | null; level: number; since: number; last: number };
  let instance: Instance | undefined;
  const begin = (reset: number | null, level: number, t: number): Instance => {
    if (rate.points >= RATE_POINTS) earlier = rate;
    rate = { points: 0, cost: 0 };
    return { reset, level, since: t, last: t };
  };
  for (const x of samples) {
    if (x.reset == null) {
      // The window has not started: the account's next use starts it.
      if (x.pct === 0) instance = begin(null, 0, x.t);
      continue;
    }
    if (instance && sameReset(x.reset, instance.reset)) {
      if (x.pct > instance.level) {
        share(x.pct - instance.level, instance.since, x.t, instance.reset);
        instance.level = x.pct;
        instance.since = x.t;
      }
      instance.last = Math.max(instance.last, x.t);
      continue;
    }
    // A reading of a window already over, read late.
    if (instance?.reset != null && x.reset < instance.reset) continue;
    // A window that began since the last reading holds what built up since then; one whose
    // predecessor had not ended moved its reset, and what it holds has no known start.
    const from =
      !instance || x.pct <= 0
        ? null
        : instance.reset == null
          ? instance.last
          : instance.reset <= x.t * 1000
            ? Math.max(instance.last, instance.reset / 1000)
            : null;
    instance = begin(x.reset, x.pct, x.t);
    if (from != null) share(x.pct, from, x.t, x.reset);
  }

  // What built up since the share last moved is under a point. It is estimated at the rate of
  // this window's climbs, or of the window before when this one has had too few.
  const known = rate.points >= RATE_POINTS ? rate : earlier;
  if (!instance || instance.reset == null || !known || known.cost <= 0) return;
  const s = instance.since;
  const e = Math.max(instance.last, s + 1);
  const { active, matching } = running(s, e);
  const shared = (model ? matching : active).filter((entry) => entry.record.weight != null);
  const weights = weigh(shared, s, e, true);
  const pending = weights.reduce((sum, weight) => sum + weight, 0) * (known.points / known.cost);
  if (pending <= 0) return;
  const scale = (known.points / known.cost) * Math.min(1, 0.99 / pending);
  const by = alone(shared);
  shared.forEach((entry, n) => use(entry.record, instance!.reset, weights[n] * scale, by));
}

/**
 * Splits each account's climbs between its replies. `live` adds the account readings the window
 * holds, newer than any reply's, so a running reply's part shows as it runs.
 */
export function estimateLimitUse(
  records: readonly ReplyRecord[],
  keys: AccountKeys,
  live: readonly { connectionId?: string | null; provider: string; snapshot: UsageSnapshot }[] = [],
  now = Date.now() / 1000,
): LimitUseEstimate {
  const byRun = new Map<string, LimitUse[]>();
  const holders = new Map<string, Set<string>>();
  const runs = new Map<string, ReplyRecord>();
  for (const record of records) {
    let chats = holders.get(record.run);
    if (!chats) holders.set(record.run, (chats = new Set()));
    chats.add(record.conversationId);
    if (!runs.has(record.run)) runs.set(record.run, record);
  }
  const accounts = new Map<string, { name: string; entries: Entry[]; readings: Reading[] }>();
  for (const record of runs.values()) {
    const { key, name } = keys(record.connectionId, record.provider);
    let account = accounts.get(key);
    if (!account) accounts.set(key, (account = { name, entries: [], readings: [] }));
    account.entries.push({
      record,
      start: record.start,
      end: Math.max(record.start, record.end ?? now),
    });
    if (record.before) account.readings.push(record.before);
    if (record.after) account.readings.push(record.after);
  }
  for (const { connectionId, provider, snapshot } of live)
    accounts.get(keys(connectionId, provider).key)?.readings.push(snapshot);

  for (const [key, account] of accounts) {
    const entries = account.entries.sort((a, b) => a.start - b.start);
    const limits = new Map<string, Sample[]>();
    for (const reading of account.readings)
      for (const window of reading.windows) {
        if (window.usedPercent == null || !Number.isFinite(window.usedPercent)) continue;
        let samples = limits.get(window.id);
        if (!samples) limits.set(window.id, (samples = []));
        samples.push({
          t: window.checkedAt ?? reading.checkedAt,
          pct: window.usedPercent,
          reset: resetMs(window.resetsAt),
          label: windowLabel(window),
          model: windowModel(window),
        });
      }
    for (const [id, samples] of limits) {
      samples.sort((a, b) => a.t - b.t || a.pct - b.pct);
      const { label, model } = samples[samples.length - 1];
      splitLimit(entries, samples, model, (record, reset, percent, alone) =>
        add(byRun, record.run, {
          account: key,
          accountName: account.name,
          window: id,
          label,
          reset,
          percent,
          alone: alone ? percent : 0,
        }),
      );
    }
  }
  const byChat = new Map<string, LimitUse[]>();
  for (const [run, uses] of byRun)
    for (const chat of holders.get(run) ?? []) for (const use of uses) add(byChat, chat, use);
  return { byRun, byChat };
}

const sameUse = (a: LimitUse, b: LimitUse) =>
  a.account === b.account &&
  a.accountName === b.accountName &&
  a.window === b.window &&
  a.label === b.label &&
  a.reset === b.reset &&
  Math.abs(a.percent - b.percent) < 1e-9 &&
  Math.abs(a.alone - b.alone) < 1e-9;

/**
 * `next` with the parts of `earlier` that did not change, so the replies and chats whose estimate
 * stayed the same keep the same object and render nothing again.
 */
export function keepUnchanged(earlier: LimitUseEstimate, next: LimitUseEstimate) {
  for (const [was, now] of [
    [earlier.byRun, next.byRun],
    [earlier.byChat, next.byChat],
  ])
    for (const [key, uses] of now) {
      const old = was.get(key);
      if (old?.length === uses.length && old.every((use, n) => sameUse(use, uses[n])))
        now.set(key, old);
    }
  return next;
}

/** A chat's part of the window a bar shows: the same account, limit and reset. */
export function windowShare(
  uses: readonly LimitUse[] | undefined,
  account: string,
  window: { id: string; resetsAt: string | number | null },
): number {
  const reset = resetMs(window.resetsAt);
  if (!uses || reset == null) return 0;
  let percent = 0;
  for (const use of uses)
    if (use.account === account && use.window === window.id && sameReset(use.reset, reset))
      percent += use.percent;
  return percent;
}

export type LimitTotal = {
  account: string;
  accountName: string;
  window: string;
  label: string;
  percent: number;
  alone: number;
  /** How many windows of the limit it spans. */
  windows: number;
};

const order = (use: { window: string; label: string }) =>
  use.window === 'five_hour' || use.label === '5-hour'
    ? 0
    : use.window === 'seven_day' || use.label === 'Weekly'
      ? 1
      : 2;

/** Each limit's windows together, 5-hour, then weekly, then the rest, account by account. */
export function limitTotals(uses: readonly LimitUse[] | undefined): LimitTotal[] {
  const totals: LimitTotal[] = [];
  for (const use of uses ?? []) {
    const total = totals.find((t) => t.account === use.account && t.window === use.window);
    if (total) {
      total.percent += use.percent;
      total.alone += use.alone;
      total.windows++;
    } else totals.push({ ...use, windows: 1 });
  }
  const accounts = [...new Set(totals.map((t) => t.account))];
  return totals.sort(
    (a, b) =>
      accounts.indexOf(a.account) - accounts.indexOf(b.account) ||
      order(a) - order(b) ||
      a.label.localeCompare(b.label),
  );
}

/**
 * Rows of a usage list: how much of each limit a reply or a chat used, naming the account when
 * there are several.
 */
export function limitRows(limits: readonly LimitTotal[]) {
  const accounts = new Set(limits.map((limit) => limit.account)).size;
  return limits.map((limit) => ({
    key: `${limit.account} ${limit.window}`,
    label: `${limit.label} limit used${accounts > 1 && limit.accountName ? ` · ${limit.accountName}` : ''}`,
    value: shareLabel(limit.percent),
    title: limit.windows > 1 ? `Across ${limit.windows} windows` : undefined,
  }));
}

/** `≈ 2.4%`, `≈ 23%`, `<0.1%`: an estimate of points of a limit. */
export function shareLabel(percent: number) {
  if (percent < 0.05) return '<0.1%';
  return `≈ ${percent.toLocaleString('en-US', { maximumFractionDigits: percent < 10 ? 1 : 0 })}%`;
}

type Kept = { inputs: unknown[]; record: ReplyRecord | null };

/**
 * Reads the replies of the page's live conversations for the estimate, through
 * src/lib/detached.ts: a reply is read again only when a field the estimate uses was replaced, as
 * every change of a message replaces the part it changes (src/lib/chat-snapshots.ts).
 */
export function createReplyReader() {
  const kept = new WeakMap<object, Kept>();
  return (conversations: unknown): ReplyRecord[] =>
    untrack(() => {
      const records: ReplyRecord[] = [];
      if (!conversations || typeof conversations !== 'object') return records;
      const count = (liveField(conversations, 'length') as number | undefined) ?? 0;
      for (let c = 0; c < count; c++) {
        const chat = liveField(conversations, c) as object | undefined;
        const messages = chat && (liveField(chat, 'messages') as object | undefined);
        if (!chat || !messages) continue;
        const chatId = liveField(chat, 'id') as string;
        const chatSettings = liveField(chat, 'settings') as object | undefined;
        const length = (liveField(messages, 'length') as number | undefined) ?? 0;
        // The usage of the latest reply that reported tokens, which a Codex reply's own count from.
        let previous: object | undefined;
        for (let m = 0; m < length; m++) {
          const message = liveField(messages, m) as object | undefined;
          if (!message || liveField(message, 'role') !== 'assistant') continue;
          const settings = (liveField(message, 'settings') as object | undefined) ?? chatSettings;
          const usage = liveField(message, 'usage') as object | undefined;
          const earlier = previous;
          if (usage && liveField(usage, 'input') != null) previous = usage;
          const inputs = [
            chatId,
            liveField(message, 'accountUsage'),
            usage,
            settings,
            settings && liveField(settings, 'connectionId'),
            chatSettings && liveField(chatSettings, 'connectionId'),
            liveField(message, 'status'),
            liveField(message, 'durationMs'),
            liveField(message, 'runId'),
            earlier,
            settings && liveField(settings, 'fastMode'),
          ];
          const was = kept.get(message);
          let record = was?.record ?? null;
          if (!was || was.inputs.some((value, n) => value !== inputs[n])) {
            const readings = was?.inputs[1] === inputs[1] ? was?.record : null;
            const next = readReply(message, chatId, settings, chatSettings, readings, earlier);
            // A running reply replaces its usage with each request; its record stays the same
            // object while nothing the estimate reads changed.
            record = record && next && sameRecord(record, next) ? record : next;
            kept.set(message, { inputs, record });
          }
          if (record) records.push(record);
        }
      }
      return records;
    });
}

const sameRecord = (a: ReplyRecord, b: ReplyRecord) =>
  a.run === b.run &&
  a.conversationId === b.conversationId &&
  a.connectionId === b.connectionId &&
  a.provider === b.provider &&
  a.model === b.model &&
  a.start === b.start &&
  a.end === b.end &&
  a.weight === b.weight &&
  a.before === b.before &&
  a.after === b.after;

/**
 * `readings` are the record's readings read before, when its `accountUsage` is the same, and
 * `earlier` the usage of the chat's latest earlier reply that reported tokens.
 */
function readReply(
  message: object,
  conversationId: string,
  settings: object | undefined,
  chatSettings: object | undefined,
  readings: Pick<ReplyRecord, 'before' | 'after'> | null | undefined,
  earlier?: object,
): ReplyRecord | null {
  const status = liveField(message, 'status');
  if (!liveField(message, 'accountUsage') && status !== 'running') return null;
  const observed = readings
    ? undefined
    : (detached(liveField(message, 'accountUsage')) as AccountUsage | undefined);
  const createdAt = Date.parse(String(liveField(message, 'createdAt'))) / 1000;
  const before = readings ? readings.before : (observed?.before ?? null);
  const after = readings ? readings.after : (observed?.after ?? null);
  const start = before?.checkedAt ?? (Number.isFinite(createdAt) ? createdAt : null);
  if (start == null) return null;
  const durationMs = liveField(message, 'durationMs');
  const usage = detached(liveField(message, 'usage')) as TokenUsage | undefined;
  const provider = String((settings && liveField(settings, 'provider')) ?? '');
  const connectionId =
    ((settings && liveField(settings, 'connectionId')) as string | undefined) ??
    ((chatSettings && liveField(chatSettings, 'connectionId')) as string | undefined) ??
    null;
  const model =
    usage?.model ??
    (liveField(message, 'modelName') as string | undefined) ??
    ((settings && liveField(settings, 'model')) as string | undefined) ??
    '';
  return {
    run: (liveField(message, 'runId') as string | undefined) ?? String(liveField(message, 'id')),
    conversationId,
    connectionId,
    provider,
    model: model.toLowerCase(),
    start,
    end:
      status === 'running'
        ? null
        : (after?.checkedAt ??
          (typeof durationMs === 'number' ? start + durationMs / 1000 : start)),
    weight: replyWeight(
      provider,
      usage,
      detached(earlier) as TokenUsage | undefined,
      Boolean(settings && liveField(settings, 'fastMode')),
    ),
    before,
    after,
  };
}
