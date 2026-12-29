/**
 * How much of each usage limit a chat, and each of its replies, used: an estimate (requested
 * 2026-12-06: "is it possible to see exactly how much of a 5h or weekly limit did a chat used? Or
 * at least a estimation?", then the chat's part as a pattern on the composer's 5-hour and weekly
 * bars).
 *
 * No provider says how much of a limit a request used: Claude Code and Codex report only the
 * account's share used, in whole points. Every reply saves a reading of its account before and
 * after it runs (`accountUsage`, docs/decisions/what-a-chat-used-of-a-limit.md), so the readings of
 * all the replies of an account trace that share as it climbs. Each climb goes to the replies that
 * ran while it built up, from the reading where the share last moved to the one where it moved
 * again, in proportion to what each cost meanwhile, spread evenly over the time it worked: Claude's
 * API-equivalent cost, the credits a Codex reply used as Codex estimates them or at its model's
 * rates, and how long each worked when one cost is unknown. A chat running alone on its account so
 * gets the climb the account reports, within a point that evens out over the chat, and chats
 * running side by side share each climb by cost. No rate is assumed, since limits differ: a weekly
 * point cost $20 to $26 of Opus in every week since mid-October on five of the user's accounts and
 * $11 to $13 on two. What built up since the share last moved, under a point, is estimated at the
 * rate of the account's recent climbs.
 *
 * That day nearly all of the user's limit use came through the app (2.7% of the 5-hour points and
 * 3.5% of the weekly ones built up while none of the account's replies ran), and 70% of replies
 * ran beside another reply of the same account.
 *
 * A dollar of one model need not use as much of a limit as a dollar of another: asked that day to
 * check, the user's climbs showed a dollar of Fable taking 2 to 2.6 times the points of a dollar of
 * Opus, of the weekly limit on each of their seven accounts with both and of the 5-hour limit on
 * each of the three. So each limit weighs a model line's cost by what its own climbs show
 * (`lineWeights`), where weights fitted to earlier climbs predicted later ones better than cost
 * alone.
 *
 * A reply uses its model only while it works: not while it waits for the user, the computer, a
 * build slot or its turn, or for its own commands and background work (`replyWaits`, from its
 * recorded time), which took half of the user's. Checked that day against the times Claude Code's
 * own transcripts give the requests of 827 replies, spreading a cost over the time without them put
 * less of it in a wrong hour (10.3%) than spreading it over the whole run (13.8%), and it predicted
 * the climbs better.
 *
 * The cost report (src/lib/cost-report.ts) adds up the same replies and climbs.
 *
 * All of this is worked out again whenever a reply or a reading changes, on a thread of its own
 * (src/lib/limit-thread.ts), so this module imports nothing it would have to load with it.
 */
import type { Fleet } from './fleet';

/** Readings within this of each other name the same reset: Claude's moves by under a second. */
const SAME_RESET_MS = 5 * 60_000;
/** A rate of points per cost needs this many points behind it. */
const RATE_POINTS = 2;
/**
 * A share that falls by more than this before its window ends was given back by the provider, as
 * the user's weekly limits were 11 times, by 22 to 96 points. Their readings never fell by less.
 */
const GIVEN_BACK = 5;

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
  /** Its account's name as the reply saved it, which tells the account once its connection is gone. */
  accountLabel: string | null;
  provider: string;
  /** The model that answered, for a limit of one model such as Fable weekly, and its weight. */
  model: string;
  /** Seconds. */
  start: number;
  /** Seconds; none while it runs, when it ends now. */
  end: number | null;
  /** The stretches in which it only waited (src/lib/limit-replies.ts), in seconds, in order. */
  waits: Waits;
  /** Its time was recorded, so those are all of them. */
  timed: boolean;
  /** What it cost by itself: a Claude reply in USD, a Codex reply in credits. */
  weight: number | null;
  before: Reading | null;
  after: Reading | null;
};

export type Waits = readonly (readonly [from: number, to: number])[];

/** How many seconds a reply worked between two moments: those it ran there without waiting. */
export function workedSeconds(
  reply: { start: number; end: number; waits: Waits },
  from: number,
  to: number,
): number {
  const a = Math.max(reply.start, from);
  const b = Math.min(reply.end, to);
  if (b <= a) return 0;
  let seconds = b - a;
  for (const [start, end] of reply.waits)
    seconds -= Math.max(0, Math.min(end, b) - Math.max(start, a));
  return Math.max(0, seconds);
}

/** A reply's part of one climb of a limit, as the cost report places it in time. */
export type LimitPart = {
  record: ReplyRecord;
  /** The limit, as readings name it, and as it shows. */
  window: string;
  label: string;
  /** The stretch the climb built up in, in seconds. */
  from: number;
  to: number;
  /** Points of the limit. */
  percent: number;
  /** What the reply cost in the stretch; none when the cost of a reply in it is unknown. */
  cost: number | null;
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
  /** Of which its share still holds, since the provider can give some back before the reset. */
  left: number;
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

/** The accounts and connections that tell whose a reply is. */
export type LimitAccounts = {
  accounts: readonly Pick<Fleet['accounts'][number], 'id' | 'provider' | 'name'>[];
  connections: readonly Pick<Fleet['connections'][number], 'id' | 'accountId'>[];
};
/** An account's reading that a window holds, newer than any reply's. */
export type LiveReading = { connectionId?: string | null; provider: string; snapshot: Reading };

export type AccountKey = { key: string; name: string };
export type AccountKeys = (
  connectionId: string | null | undefined,
  provider: string,
  /** The account's name as a reply saved it, for a connection that is gone. */
  label?: string | null,
) => AccountKey;

/**
 * Accounts by agent and name: the same account connected on Windows, in WSL and on the VPS shares
 * one set of limits under one name, though each computer may hold its own record of it. A reply
 * whose connection was removed is its account's by the name it saved, so an account connected
 * again goes on where it was.
 */
export function accountKeys(fleet: LimitAccounts): AccountKeys {
  const accounts = new Map(fleet.accounts.map((account) => [account.id, account]));
  const owners = new Map(
    fleet.connections.map((connection) => [connection.id, accounts.get(connection.accountId)]),
  );
  const named = (provider: string, name: string) => ({
    key: `${provider}:${name.trim().toLowerCase()}`,
    name,
  });
  return (connectionId, provider, label) => {
    const account = connectionId ? owners.get(connectionId) : undefined;
    if (account) return named(account.provider, account.name);
    return label?.trim()
      ? named(provider, label)
      : { key: `${provider}:${connectionId ?? 'default'}`, name: '' };
  };
}

/** The model a limit applies to: its own field, or the prefix a saved reading's label carries. */
function windowModel(window: Window) {
  if (window.model) return window.model.toLowerCase();
  const at = window.label.indexOf(' · ');
  return at > 0 ? window.label.slice(0, at).toLowerCase() : null;
}
/**
 * A saved reading names a model's limit `fable · Fable weekly`; it shows as `Fable weekly`. One
 * saved before 2026-12-06 gave a longer window in minutes: `43200-minute` is `30-day`.
 */
function windowLabel(window: Window) {
  const at = window.label.indexOf(' · ');
  if (at < 0) {
    const days = Number(/^([0-9]+)-minute$/.exec(window.label)?.[1]) / 1440;
    return days >= 1 && Number.isInteger(days) ? `${days}-day` : window.label;
  }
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
    same.left += use.left;
  } else uses.push({ ...use });
}

/** A reply of an account, how many seconds it worked, and its model's line (`lineOf`). */
type Entry = {
  record: ReplyRecord;
  start: number;
  end: number;
  waits: Waits;
  worked: number;
  line: string;
};
type Sample = { t: number; pct: number; reset: number | null; label: string; model: string | null };
/** Points and cost of climbs whose replies all had a cost. */
type Rate = { points: number; cost: number };

/** A climb of a limit, and the replies running while it built up. */
type Climb = {
  points: number;
  /** How much of them the share still holds, from 0 to 1. */
  left: number;
  reset: number | null;
  /** The window it built up in, counted within the account's limit, anew once some was given back. */
  window: number;
  /** When the share moved before, and when it moved, in seconds. */
  start: number;
  end: number;
  shared: Entry[];
  /** What each shared reply cost in it, or how long each worked there when a cost is unknown. */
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
  pending: { reset: number; start: number; end: number; shared: Entry[]; weights: number[] } | null;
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
    const there = open.filter((entry) => entry.start < e && entry.end > s);
    // A reply that only waited through the stretch used nothing in it, unless none worked then.
    const working = there.filter((entry) => workedSeconds(entry, s, e) > 0);
    const active = working.length ? working : there;
    const matching = model ? active.filter((entry) => entry.record.model.includes(model)) : [];
    return { active, matching };
  };
  // What each reply cost within the stretch, its cost spread evenly over the time it worked, or
  // how long it worked in it.
  const weigh = (shared: Entry[], s: number, e: number, priced: boolean) =>
    shared.map((entry) => {
      const worked = workedSeconds(entry, s, e);
      return priced ? (entry.record.weight! * worked) / Math.max(1, entry.worked) : worked;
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
    climbs.push({ points, left: 1, reset, window, start: s, end: e, shared, weights, priced });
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
      } else if (x.pct < instance.level - GIVEN_BACK) {
        // The window goes on from there. What the share still holds is taken to be as much of each
        // climb before.
        const left = x.pct / instance.level;
        for (let n = climbs.length - 1; n >= 0 && sameReset(climbs[n].reset, instance.reset); n--)
          climbs[n].left *= left;
        instance = begin(instance.reset, x.pct, x.t);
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
    pending: {
      reset: instance.reset,
      start: s,
      end: e,
      shared,
      weights: weigh(shared, s, e, true),
    },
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
  use: (
    record: ReplyRecord,
    climb: { reset: number | null; start: number; end: number; left?: number },
    percent: number,
    alone: boolean,
    cost: number | null,
  ) => void,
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
      use(
        entry.record,
        climb,
        (climb.points * weights[n]) / total,
        by,
        climb.priced ? climb.weights[n] : null,
      ),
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
  pending.shared.forEach((entry, n) =>
    use(entry.record, pending, weights[n] * scale, by, pending.weights[n]),
  );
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
 * holds, newer than any reply's, so a running reply's part shows as it runs. `parts` collects each
 * reply's part of each climb with the stretch it built up in, which the cost report needs.
 */
export function estimateLimitUse(
  records: readonly ReplyRecord[],
  keys: AccountKeys,
  live: readonly LiveReading[] = [],
  now = Date.now() / 1000,
  parts?: LimitPart[],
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
    const { key, name } = keys(record.connectionId, record.provider, record.accountLabel);
    let account = accounts.get(key);
    if (!account)
      accounts.set(key, (account = { name, provider: record.provider, entries: [], readings: [] }));
    let line = lineOfModel.get(record.model);
    if (line === undefined) lineOfModel.set(record.model, (line = lineOf(record.model)));
    const { start, waits } = record;
    const end = Math.max(start, record.end ?? now);
    const worked = workedSeconds({ start, end, waits }, start, end);
    account.entries.push({ record, start, end, waits, worked, line });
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
      (record, climb, percent, alone, cost) => {
        add(byRun, record.run, {
          account: limit.account,
          accountName: limit.accountName,
          window: limit.id,
          label: limit.label,
          reset: climb.reset,
          percent,
          alone: alone ? percent : 0,
          left: percent * (climb.left ?? 1),
        });
        parts?.push({
          record,
          window: limit.id,
          label: limit.label,
          from: climb.start,
          to: climb.end,
          percent,
          cost,
        });
      },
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
  Math.abs(a.alone - b.alone) < 1e-9 &&
  Math.abs(a.left - b.left) < 1e-9;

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

/** What an estimate is worked out from, with only the chats whose replies changed since the last. */
export type LimitChange = {
  /** Each such chat's replies, or none once it is gone. */
  changed: [chat: string, records: readonly ReplyRecord[] | null][];
  /** Every chat, in order. */
  order: string[];
  accounts: LimitAccounts;
  live: readonly LiveReading[];
  /** Seconds. */
  now: number;
};
/** How an estimate differs from the one before it: a run or chat without uses has none any more. */
export type LimitChanges = {
  runs: [run: string, uses: LimitUse[] | null][];
  chats: [chat: string, uses: LimitUse[] | null][];
  weights: LimitUseEstimate['weights'];
};

/**
 * The estimate as it goes on from one change to the next. Both what goes in and what comes out are
 * only what changed, since each passes between the window and the thread as a copy: a reply's end
 * changes about 280 of 3,800 runs' estimates, copied in a millisecond, where all take nine.
 */
export function createLimitEstimate(): (change: LimitChange) => LimitChanges {
  const chats = new Map<string, readonly ReplyRecord[]>();
  let last = noLimitUse;
  const differences = (was: Map<string, LimitUse[]>, now: Map<string, LimitUse[]>) => {
    const changes: [string, LimitUse[] | null][] = [];
    for (const [key, uses] of now) if (was.get(key) !== uses) changes.push([key, uses]);
    for (const key of was.keys()) if (!now.has(key)) changes.push([key, null]);
    return changes;
  };
  return ({ changed, order, accounts, live, now }) => {
    for (const [chat, records] of changed)
      if (records) chats.set(chat, records);
      else chats.delete(chat);
    const records = order.flatMap((chat) => chats.get(chat) ?? []);
    const was = last;
    last = keepUnchanged(was, estimateLimitUse(records, accountKeys(accounts), live, now));
    return {
      runs: differences(was.byRun, last.byRun),
      chats: differences(was.byChat, last.byChat),
      weights: last.weights,
    };
  };
}

/** An estimate with what changed since. */
export function changedLimitUse(
  estimate: LimitUseEstimate,
  { runs, chats, weights }: LimitChanges,
): LimitUseEstimate {
  const changed = (was: Map<string, LimitUse[]>, changes: LimitChanges['runs']) => {
    const next = new Map(was);
    for (const [key, uses] of changes)
      if (uses) next.set(key, uses);
      else next.delete(key);
    return next;
  };
  return { byRun: changed(estimate.byRun, runs), byChat: changed(estimate.byChat, chats), weights };
}

/** A chat's part of the share a bar shows: the same account, limit and reset. */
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
      percent += use.left;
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
