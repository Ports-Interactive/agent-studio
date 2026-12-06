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
 *
 * A dollar of one model need not use as much of a limit as a dollar of another: asked that day to
 * check, the user's weekly climbs showed a dollar of Fable taking about twice the points of a
 * dollar of Opus, on six of their seven accounts with both, while their 5-hour climbs showed no
 * consistent difference. So each limit weighs a model line's cost by what its own climbs show
 * (`lineWeights`), where weights fitted to earlier climbs predicted later ones better than cost
 * alone.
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
  /** The model that answered, for a limit of one model such as Fable weekly, and its weight. */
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
  /**
   * The weight of each model line's cost, by provider and limit (`claude seven_day`), for the
   * limits whose climbs showed one (`lineWeights`).
   */
  weights: Map<string, ReadonlyMap<string, number>>;
};

export const noLimitUse: LimitUseEstimate = {
  byRun: new Map(),
  byChat: new Map(),
  weights: new Map(),
};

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

/** A reply of an account, and its model's line (`lineOf`). */
type Entry = { record: ReplyRecord; start: number; end: number; line: string };
type Sample = { t: number; pct: number; reset: number | null; label: string; model: string | null };
/** Points and cost of climbs whose replies all had a cost. */
type Rate = { points: number; cost: number };

/** A climb of a limit, and the replies running while it built up. */
type Climb = {
  points: number;
  reset: number | null;
  /** The window it built up in, counted within the account's limit. */
  window: number;
  /** When the share moved, in seconds. */
  end: number;
  shared: Entry[];
  /** What each shared reply cost in it, or how long each ran there when a cost is unknown. */
  weights: number[];
  priced: boolean;
};

/** One limit of an account: its climbs, and the replies running since its share last moved. */
type LimitClimbs = {
  account: string;
  accountName: string;
  provider: string;
  id: string;
  label: string;
  climbs: Climb[];
  /** Its latest window, where the share last moved. */
  window: number;
  /** The replies with a cost that ran since then, and what each cost meanwhile. */
  pending: { reset: number; shared: Entry[]; weights: number[] } | null;
};

/**
 * Finds the climbs of one limit of an account and the replies running while each built up.
 * `entries` are the account's replies by start, `samples` the limit's readings by time.
 */
function findClimbs(
  entries: readonly Entry[],
  samples: readonly Sample[],
  model: string | null,
): Pick<LimitClimbs, 'climbs' | 'window' | 'pending'> {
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

  const climbs: Climb[] = [];
  let window = -1;
  const share = (points: number, s: number, e: number, reset: number | null) => {
    if (e - s < 1) s = e - 1;
    const { active, matching } = running(s, e);
    // A model's limit climbs with that model's replies, or with another's sub-agents.
    const shared = matching.length ? matching : active;
    if (!shared.length) return;
    const priced = shared.every((entry) => entry.record.weight != null);
    const weights = weigh(shared, s, e, priced);
    climbs.push({ points, reset, window, end: e, shared, weights, priced });
  };

  type Instance = { reset: number | null; level: number; since: number; last: number };
  let instance: Instance | undefined;
  const begin = (reset: number | null, level: number, t: number): Instance => {
    window++;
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

  if (!instance || instance.reset == null) return { climbs, window, pending: null };
  const s = instance.since;
  const e = Math.max(instance.last, s + 1);
  const { active, matching } = running(s, e);
  const shared = (model ? matching : active).filter((entry) => entry.record.weight != null);
  return {
    climbs,
    window,
    pending: { reset: instance.reset, shared, weights: weigh(shared, s, e, true) },
  };
}

/**
 * Splits a limit's climbs between the replies running while each built up, by what each cost
 * there at its line's weight for the limit, when the limit has weights (`lineWeights`), and
 * estimates what built up since the share last moved.
 */
function splitClimbs(
  limit: LimitClimbs,
  lines: ReadonlyMap<string, number> | undefined,
  use: (record: ReplyRecord, reset: number | null, percent: number, alone: boolean) => void,
) {
  const weighed = (shared: readonly Entry[], weights: number[]) =>
    lines ? weights.map((weight, n) => weight * (lines.get(shared[n].line) ?? 1)) : weights;
  const alone = (shared: readonly Entry[]) =>
    new Set(shared.map((entry) => entry.record.conversationId)).size === 1;

  const rates: Rate[] = [];
  for (const climb of limit.climbs) {
    let weights = climb.priced ? weighed(climb.shared, climb.weights) : climb.weights;
    let total = weights.reduce((sum, weight) => sum + weight, 0);
    if (total <= 0) {
      weights = climb.shared.map(() => 1);
      total = climb.shared.length;
    } else if (climb.priced) {
      const rate = (rates[climb.window] ??= { points: 0, cost: 0 });
      rate.points += climb.points;
      rate.cost += total;
    }
    const by = alone(climb.shared);
    climb.shared.forEach((entry, n) =>
      use(entry.record, climb.reset, (climb.points * weights[n]) / total, by),
    );
  }

  // What built up since the share last moved is under a point. It is estimated at the rate of
  // this window's climbs, or of the latest window before it that had enough.
  const { pending } = limit;
  let known: Rate | undefined;
  for (let n = limit.window; n >= 0 && !known; n--)
    if ((rates[n]?.points ?? 0) >= RATE_POINTS) known = rates[n];
  if (!pending || !known || known.cost <= 0) return;
  const weights = weighed(pending.shared, pending.weights);
  const rate = known.points / known.cost;
  const estimate = weights.reduce((sum, weight) => sum + weight, 0) * rate;
  if (estimate <= 0) return;
  const scale = rate * Math.min(1, 0.99 / estimate);
  const by = alone(pending.shared);
  pending.shared.forEach((entry, n) => use(entry.record, pending.reset, weights[n] * scale, by));
}

/**
 * A model's line, whose replies are taken to use a limit alike: `claude-fable-5-2` is Fable's,
 * `gpt-6.2-sol` Sol's.
 */
function lineOf(model: string) {
  return (
    /(?:^|[^a-z])(opus|sonnet|fable|haiku|mythos|astra|sol|luna|terra)(?![a-z])/.exec(model)?.[1] ??
    model
  );
}

/**
 * The climbs of one limit, on every account of a provider, as line weights are fitted to them:
 * those whose replies all had a cost, in the order they ended.
 */
type Evidence = {
  lines: string[];
  /** How many windows they built up in, each an account's window of the limit. */
  windows: number;
  /** Each climb's window. */
  window: Int32Array;
  points: Float64Array;
  /** What each line's replies cost in each climb, `lines.length` to a climb. */
  costs: Float64Array;
};

function evidenceOf(limits: readonly LimitClimbs[]): Evidence {
  const lines: string[] = [];
  const lineAt = new Map<string, number>();
  const found: { climb: Climb; window: number }[] = [];
  // Each account's windows follow the windows of the accounts before it.
  let windows = 0;
  for (const limit of limits) {
    for (const climb of limit.climbs) {
      if (!climb.priced) continue;
      let cost = false;
      climb.weights.forEach((weight, n) => {
        if (weight <= 0) return;
        cost = true;
        const { line } = climb.shared[n];
        if (!lineAt.has(line)) lineAt.set(line, lines.push(line) - 1);
      });
      if (cost) found.push({ climb, window: windows + climb.window });
    }
    windows += limit.window + 1;
  }
  found.sort((a, b) => a.climb.end - b.climb.end);
  const width = lines.length;
  const window = new Int32Array(found.length);
  const points = new Float64Array(found.length);
  const costs = new Float64Array(found.length * width);
  found.forEach(({ climb, window: at }, i) => {
    window[i] = at;
    points[i] = climb.points;
    climb.weights.forEach((weight, n) => {
      if (weight > 0) costs[i * width + lineAt.get(climb.shared[n].line)!] += weight;
    });
  });
  return { lines, windows, window, points, costs };
}

const sameEvidence = (a: Evidence, b: Evidence) =>
  a.windows === b.windows &&
  a.lines.length === b.lines.length &&
  a.lines.every((line, n) => line === b.lines[n]) &&
  [
    [a.window, b.window],
    [a.points, b.points],
    [a.costs, b.costs],
  ].every(([x, y]) => x.length === y.length && x.every((value, n) => value === y[n]));

/**
 * The weights each provider's limit had at its last estimate, kept while its climbs stay the same,
 * as they mostly do from one estimate to the next: a new climb or a reply's cost changes them.
 */
const fittedBefore = new Map<
  string,
  { evidence: Evidence; weights: Map<string, number> | undefined }
>();

/**
 * How strongly each line's weight is held at the weight of the line that cost the most: as if
 * this many points had been seen at that weight.
 */
const PRIOR_POINTS = 10;
/** The parts a limit's climbs are cut into, in the order they ended, to test its weights. */
const TEST_PARTS = 5;
/**
 * How much closer, in Poisson deviance, the weights' predictions must come than cost alone, for
 * each weight they fit: AIC's two, so that a few climbs that happen to favour them do not.
 */
const TEST_MARGIN = 2;
const FIT_ROUNDS = 1000;

/**
 * Weights fitted to a limit's first `count` climbs: each climb's points are taken as Poisson,
 * their mean its window's rate times its lines' cost at their weights, the rate free in each
 * window (EM). Only a window where two lines used the limit tells their weights apart. Every
 * weight but the most used line's leans towards 1 by PRIOR_POINTS (a gamma prior).
 */
function fitLines(evidence: Evidence, count: number): Float64Array | undefined {
  const { lines, window, points, costs } = evidence;
  const width = lines.length;
  const used = new Uint8Array(evidence.windows * width);
  for (let i = 0; i < count; i++)
    for (let l = 0; l < width; l++) if (costs[i * width + l] > 0) used[window[i] * width + l] = 1;
  const mixed = new Uint8Array(evidence.windows);
  for (let w = 0; w < evidence.windows; w++) {
    let seen = 0;
    for (let l = 0; l < width; l++) seen += used[w * width + l];
    mixed[w] = seen > 1 ? 1 : 0;
  }
  const spent = new Float64Array(width);
  let any = false;
  for (let i = 0; i < count; i++)
    if (mixed[window[i]]) {
      any = true;
      for (let l = 0; l < width; l++) spent[l] += costs[i * width + l];
    }
  if (!any) return undefined;
  let first = 0;
  for (let l = 1; l < width; l++) if (spent[l] > spent[first]) first = l;

  const weights = new Float64Array(width).fill(1);
  const windowPoints = new Float64Array(evidence.windows);
  const windowCost = new Float64Array(evidence.windows);
  const up = new Float64Array(width);
  const down = new Float64Array(width);
  const cost = (i: number) => {
    let sum = 0;
    for (let l = 0; l < width; l++) sum += weights[l] * costs[i * width + l];
    return sum;
  };
  for (let round = 0; round < FIT_ROUNDS; round++) {
    windowPoints.fill(0);
    windowCost.fill(0);
    for (let i = 0; i < count; i++) {
      if (!mixed[window[i]]) continue;
      windowPoints[window[i]] += points[i];
      windowCost[window[i]] += cost(i);
    }
    up.fill(0);
    down.fill(0);
    for (let i = 0; i < count; i++) {
      if (!mixed[window[i]]) continue;
      const at = cost(i);
      const rate = windowPoints[window[i]] / windowCost[window[i]];
      for (let l = 0; l < width; l++) {
        const c = costs[i * width + l];
        if (c <= 0) continue;
        // The points this line's replies built up in the climb, and what they would have at 1.
        up[l] += (points[i] * weights[l] * c) / at;
        down[l] += rate * c;
      }
    }
    let change = 0;
    for (let l = 0; l < width; l++) {
      if (l === first) continue;
      const next = (up[l] + PRIOR_POINTS) / (down[l] + PRIOR_POINTS);
      change = Math.max(change, Math.abs(next / weights[l] - 1));
      weights[l] = next;
    }
    if (change < 1e-6) break;
  }
  return weights;
}

/**
 * Poisson deviance of climbs `from` to `to` from what their window's earlier climbs predicted:
 * their rate, once they held RATE_POINTS, times the climb's cost at `weights`, or cost alone.
 */
function deviance(evidence: Evidence, from: number, to: number, weights?: Float64Array) {
  const { lines, window, points, costs } = evidence;
  const width = lines.length;
  const seenPoints = new Float64Array(evidence.windows);
  const seenCost = new Float64Array(evidence.windows);
  let sum = 0;
  for (let i = 0; i < to; i++) {
    let cost = 0;
    for (let l = 0; l < width; l++) cost += (weights ? weights[l] : 1) * costs[i * width + l];
    const w = window[i];
    if (i >= from && seenPoints[w] >= RATE_POINTS) {
      const expected = (seenPoints[w] / seenCost[w]) * cost;
      sum += 2 * (points[i] * Math.log(points[i] / expected) - (points[i] - expected));
    }
    seenPoints[w] += points[i];
    seenCost[w] += cost;
  }
  return sum;
}

/**
 * How much of a limit a unit of each line's cost uses, beside the line that cost the most, where
 * the user's own climbs show it: weights fitted to all of a limit's climbs on every account of
 * the provider (`fitLines`), used only when weights fitted to earlier climbs predicted later ones
 * better than cost alone. The climbs, in the order they ended, are cut into TEST_PARTS parts, and
 * each part after the first is predicted climb by climb from its window's earlier climbs, at the
 * weights fitted to the parts before it and by cost alone; the weights must come closer by
 * TEST_MARGIN for each weight.
 */
function lineWeights(evidence: Evidence): Map<string, number> | undefined {
  const count = evidence.points.length;
  const weights = fitLines(evidence, count);
  if (!weights) return undefined;
  let fitted = 0;
  let plain = 0;
  for (let part = 1; part < TEST_PARTS; part++) {
    const from = Math.floor((count * part) / TEST_PARTS);
    const to = Math.floor((count * (part + 1)) / TEST_PARTS);
    if (from >= to) continue;
    fitted += deviance(evidence, from, to, fitLines(evidence, from));
    plain += deviance(evidence, from, to);
  }
  if (!(fitted + TEST_MARGIN * (evidence.lines.length - 1) < plain)) return undefined;
  return new Map(evidence.lines.map((line, l) => [line, weights[l]]));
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
  const accounts = new Map<
    string,
    { name: string; provider: string; entries: Entry[]; readings: Reading[] }
  >();
  const lineOfModel = new Map<string, string>();
  for (const record of runs.values()) {
    const { key, name } = keys(record.connectionId, record.provider);
    let account = accounts.get(key);
    if (!account)
      accounts.set(key, (account = { name, provider: record.provider, entries: [], readings: [] }));
    let line = lineOfModel.get(record.model);
    if (line === undefined) lineOfModel.set(record.model, (line = lineOf(record.model)));
    account.entries.push({
      record,
      start: record.start,
      end: Math.max(record.start, record.end ?? now),
      line,
    });
    if (record.before) account.readings.push(record.before);
    if (record.after) account.readings.push(record.after);
  }
  for (const { connectionId, provider, snapshot } of live)
    accounts.get(keys(connectionId, provider).key)?.readings.push(snapshot);

  const limits: LimitClimbs[] = [];
  for (const [key, account] of accounts) {
    const entries = account.entries.sort((a, b) => a.start - b.start);
    const samplesOf = new Map<string, Sample[]>();
    for (const reading of account.readings)
      for (const window of reading.windows) {
        if (window.usedPercent == null || !Number.isFinite(window.usedPercent)) continue;
        let samples = samplesOf.get(window.id);
        if (!samples) samplesOf.set(window.id, (samples = []));
        samples.push({
          t: window.checkedAt ?? reading.checkedAt,
          pct: window.usedPercent,
          reset: resetMs(window.resetsAt),
          label: windowLabel(window),
          model: windowModel(window),
        });
      }
    for (const [id, samples] of samplesOf) {
      samples.sort((a, b) => a.t - b.t || a.pct - b.pct);
      const { label, model } = samples[samples.length - 1];
      limits.push({
        account: key,
        accountName: account.name,
        provider: account.provider,
        id,
        label,
        ...findClimbs(entries, samples, model),
      });
    }
  }

  // A provider's limit weighs its lines alike on every account.
  const sameLimit = new Map<string, LimitClimbs[]>();
  for (const limit of limits) {
    const key = `${limit.provider} ${limit.id}`;
    const list = sameLimit.get(key);
    if (list) list.push(limit);
    else sameLimit.set(key, [limit]);
  }
  const weights = new Map<string, ReadonlyMap<string, number>>();
  for (const [key, list] of sameLimit) {
    const evidence = evidenceOf(list);
    const before = fittedBefore.get(key);
    const fitted =
      before && sameEvidence(before.evidence, evidence) ? before.weights : lineWeights(evidence);
    fittedBefore.set(key, { evidence, weights: fitted });
    if (fitted) weights.set(key, fitted);
  }
  for (const limit of limits)
    splitClimbs(
      limit,
      weights.get(`${limit.provider} ${limit.id}`),
      (record, reset, percent, alone) =>
        add(byRun, record.run, {
          account: limit.account,
          accountName: limit.accountName,
          window: limit.id,
          label: limit.label,
          reset,
          percent,
          alone: alone ? percent : 0,
        }),
    );
  const byChat = new Map<string, LimitUse[]>();
  for (const [run, uses] of byRun)
    for (const chat of holders.get(run) ?? []) for (const use of uses) add(byChat, chat, use);
  return { byRun, byChat, weights };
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
