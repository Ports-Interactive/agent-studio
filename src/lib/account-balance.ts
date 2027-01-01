import {
  providerIds,
  type ChatSettings,
  type Conversation,
  type Preferences,
  type ProviderId,
} from './domain';
import { computerViews, type Fleet } from './fleet';
import { daysUntil, guidePace, quotaPace, type QuotaPace } from './pace';
import {
  limitSlot,
  limitSlots,
  resetTime,
  visibleLimits,
  type LimitSlot,
  type LimitWindow,
  type UsageSnapshot,
} from './usage';

// Balancing new chats between accounts (Settings → New chats, off unless turned on): a new chat
// starts on the account of its agent, on its computer, that has the most room for it, so several
// accounts are used evenly instead of one until its limit. Accounts compare by their weekly
// limit, weighed by their 5-hour one (requested 2026-12-08: "reprioritize to use the one with
// less weekly limit ... but it should still consider to weight it's 5h limit"; until then the
// 5-hour limit came first and the weekly one only told level accounts apart): the share left of
// the weekly limit, counted for the days until it resets (requested 2026-11-28, after an account
// at 75% of its week with a day to go took no new chats from one at 40% with five days left),
// times the share of the 5-hour limit the new chat would have there, which is what is left of it
// divided between the replies running there and the new chat, since replies running together go
// on using up the same 5-hour limit. So the account furthest behind in its week takes the chat
// while its 5-hour limit has room for it, takes fewer the more of that limit is used or shared,
// and an account without a 5-hour limit takes as many as its week is behind by. An account on
// the last day of its week comes before all others while it has room (requested 2026-12-08: "if
// a chat is on it's last day it should be the max priority (if there is space for more chats
// there (and less than 95% of weekly) and if there is space on the 5h limit)"), since what it
// has left is lost at the reset.

/**
 * Accounts whose room differs by no more than this many percentage points of share left count
 * as level, as the 5-hour limit's pace counts 5 points either side of what is expected as on pace.
 * Level accounts take turns, so chats started together spread over them before their readings
 * show any of it.
 */
export const levelPoints = 5;

/**
 * An account on the last day of its week comes first while it has used less than this much of
 * it, the user's own figure: past it, what is left is not worth a chat that may not finish there.
 */
export const lastDayUsed = 95;

/**
 * What an account on the last day of its week must have left of its 5-hour limit for the new
 * chat, in points, to come first: its room on that limit. An unused 5-hour limit so takes three
 * chats side by side before the fourth goes by the accounts' room again, and one at 70% takes one.
 */
export const lastDayShare = 30;

export type BalanceCandidate = {
  connectionId: string;
  /** The account's latest usage reading, when it has one. */
  snapshot?: UsageSnapshot;
  /** Replies running on the account now, which go on using what is left of its limits. */
  running: number;
  /** When a reply last started on the account, in milliseconds, or 0 when none did. */
  lastUsed: number;
};

type Standing = BalanceCandidate & {
  order: number;
  /**
   * 0 is on the last day of its week with room, 1 has room, 2 reports no usage to compare, 3 has
   * used a limit up.
   */
  group: 0 | 1 | 2 | 3;
  /**
   * The room accounts compare by: what is left of the weekly limit, counted for the days until it
   * resets, times the share of the 5-hour limit the new chat would have. An account without one
   * of the two has all of it.
   */
  room: number;
  /** How far below the most room an account is still level: `levelPoints`, counted as its room. */
  tolerance: number;
  /**
   * What is left of the 5-hour limit for the new chat, in points, which decides between level
   * accounts; unlimited without one.
   */
  fiveHour: number;
  /** When a limit that is used up begins again. */
  resumes: number;
};

/**
 * What a limit has for each day until it resets (requested 2026-11-28: "it should consider the
 * reset time and the remaining usage"): the share left, times the days of its window, divided by
 * the days until its reset, today's included. A weekly limit then counts its share left in its
 * first day and seven times it in its last, so what would be lost at a reset soon outweighs what
 * a reset days away leaves time for: 25% left a day before its reset is 175, 60% left with five
 * days to go 84. A limit shorter than a day resets within it and counts its share left, and so
 * does one whose window has not begun: no reset reported, or one passed since its reading.
 */
function limitRoom(window: LimitWindow, now: number) {
  const reset = resetTime(window.resetsAt);
  const ended = reset != null && reset <= now;
  // A window that ended since its reading began again empty.
  const used = window.usedPercent == null ? null : ended ? 0 : window.usedPercent;
  const days = Math.max(1, Math.ceil((window.windowMinutes ?? 0) / 1440));
  const left = reset == null || ended ? null : Math.min(days, daysUntil(reset, now));
  const weight = left == null ? 1 : days / left;
  return {
    minutes: window.windowMinutes,
    used,
    reset,
    weight,
    /** A limit of several days is on the last of them. */
    lastDay: days > 1 && left === 1,
    room: used == null ? null : Math.max(0, 100 - used) * weight,
  };
}

function standing(
  candidate: BalanceCandidate,
  order: number,
  chat: { provider: ProviderId; model: string },
  now: number,
): Standing {
  // The limits the chat's own usage bars show for this account and model.
  const limits = visibleLimits(candidate.snapshot, {
    provider: chat.provider,
    model: chat.model,
    reasoning: '',
    instructions: '',
  }).map((window) => limitRoom(window, now));
  const fiveHour = limits.find((limit) => limit.minutes === 300 && limit.room != null);
  // The weekly limit the chat has least room on: a Claude Fable chat also has Fable's own.
  const weekly = limits
    .filter((limit) => limit.minutes === 10080 && limit.room != null)
    .reduce<(typeof limits)[number] | undefined>(
      (least, limit) => (!least || limit.room! < least.room! ? limit : least),
      undefined,
    );
  const spent = limits.filter((limit) => limit.used != null && limit.used >= 100);
  // Claude also says so itself when it refuses a reply over an account-wide limit.
  const refused = candidate.snapshot?.live?.limitStatus;
  const refusedUntil =
    refused?.status === 'rejected' &&
    (refused.limitType === 'five_hour' || refused.limitType === 'seven_day') &&
    refused.resetsAt != null &&
    refused.resetsAt * 1000 > now
      ? refused.resetsAt * 1000
      : null;
  // What is left of the 5-hour limit is shared by the replies already running there and the new
  // chat: with two running on an account that used 30% of it, the new chat has a third of the 70%
  // left there. Replies running together use up a week no faster than one after another, so only
  // this limit counts them, and an account without it takes chats side by side.
  const fiveHourLeft = fiveHour ? fiveHour.room! / (candidate.running + 1) : null;
  const share = fiveHourLeft == null ? 1 : fiveHourLeft / 100;
  // What is left of a week on its last day is lost at the reset, so that account comes first
  // while enough of it is left to be worth a chat and its 5-hour limit has room for one more.
  const lastDay =
    !!weekly?.lastDay &&
    weekly.used! < lastDayUsed &&
    (fiveHourLeft == null || fiveHourLeft >= lastDayShare);
  return {
    ...candidate,
    order,
    group:
      spent.length || refusedUntil != null ? 3 : !fiveHour && !weekly ? 2 : lastDay ? 0 : 1,
    room: !fiveHour && !weekly ? -Infinity : (weekly?.room ?? 100) * share,
    // Five points of the weekly limit as the room counts them, or of the 5-hour limit for an
    // account that reports no weekly one.
    tolerance: levelPoints * (weekly ? weekly.weight * share : 1 / (candidate.running + 1)),
    fiveHour: fiveHourLeft ?? Infinity,
    resumes: Math.max(refusedUntil ?? 0, ...spent.map((limit) => limit.reset ?? Infinity)),
  };
}

/** The first of `standings` by each of `keys` in turn, lower first. */
function first(standings: Standing[], ...keys: ((standing: Standing) => number)[]) {
  return [...standings].sort((a, b) => {
    for (const key of keys) {
      const difference = key(a) - key(b);
      // Two unknowns (both infinite) are equal, not incomparable.
      if (difference && !Number.isNaN(difference)) return difference;
    }
    return a.order - b.order;
  })[0];
}

/**
 * The account a new chat starts on, of those its agent has on its computer (`candidates`, in the
 * order the Agent picker lists them). Accounts on the last day of their week come first while they
 * have used less than `lastDayUsed` of it and have `lastDayShare` of their 5-hour limit for the
 * chat, then the other accounts with room, then those without a reading, then those with a limit
 * used up. Among the first, or else the other accounts with room, those within `levelPoints`
 * of weekly share left of the most room for the new chat are level, and the chat goes to the one
 * with the fewest replies running, then the most of its 5-hour limit left for it, then the one
 * used longest ago.
 *
 * Given the account the chat already has (`current`), it keeps that one while no other account
 * is better by more than the tolerance, so a chosen account does not move with every reading.
 */
export function balancedAccount(
  candidates: readonly BalanceCandidate[],
  chat: { provider: ProviderId; model: string },
  now: number,
  current?: string,
): string | undefined {
  if (!candidates.length) return undefined;
  const standings = candidates.map((candidate, order) => standing(candidate, order, chat, now));
  const group = Math.min(...standings.map((s) => s.group));
  const best = standings.filter((s) => s.group === group);
  const most = Math.max(...best.map((s) => s.room));
  const level = group <= 1 ? best.filter((s) => s.room >= most - s.tolerance) : best;
  if (current !== undefined && level.some((s) => s.connectionId === current)) return current;
  return (
    group === 3
      ? first(level, (s) => s.resumes)
      : first(
          level,
          (s) => s.running,
          (s) => -s.fiveHour,
          (s) => s.lastUsed,
        )
  ).connectionId;
}

/**
 * Where new chats are balanced between accounts, which Settings lets the user narrow on each
 * computer: every computer with more than one account of an agent, agent by agent as the Agent
 * picker lists them, then computer by computer as Connections lists them (each WSL distribution
 * apart), each with its accounts' connections there in the workspace's order.
 */
export function balanceGroups(fleet: Fleet) {
  const agent = new Map(fleet.accounts.map((account) => [account.id, account.provider]));
  const places = computerViews(fleet).flatMap((view) => view.environments.map((e) => e.id));
  return providerIds.flatMap((provider) =>
    places.flatMap((environmentId) => {
      const connections = fleet.connections.filter(
        (c) => c.environmentId === environmentId && agent.get(c.accountId) === provider,
      );
      return connections.length > 1 ? [{ provider, environmentId, connections }] : [];
    }),
  );
}

/** One balanced account's usage, for what the accounts balanced on a computer used together. */
export type PoolReading = {
  /** Its connection, which names the account on that computer. */
  connectionId?: string;
  /** Its latest reading, when it has one, which may be one this device kept from an earlier start. */
  snapshot?: UsageSnapshot;
  /** A reading of it is under way, or its first one is due. */
  loading: boolean;
  /** It cannot be read now, so its last reading is only what it was. */
  failed: boolean;
  /**
   * A newer reading of it is under way or due, also once its check here or its computer answers,
   * which what the accounts used together waits for before it changes.
   */
  pending?: boolean;
  /** The kinds of limit its bars showed after its last reading on this device, when they did. */
  expected?: readonly LimitSlot[];
};

/**
 * One kind of limit as the accounts balanced on a computer used it together: the average share
 * used of the accounts whose current reading reports it, beside the average of what is expected of
 * them, each at the time of its own reading. Every account counts the same, since a reading
 * reports a share of the account's limit, not an amount.
 */
export type PoolLimit = {
  /** Its kind, or its name where it is of another length than others of its kind. */
  id: string;
  label: string;
  /** The accounts the averages count: those whose current reading reports this limit. */
  counted: number;
  /** The accounts that may have this limit too but have no current reading of it. */
  unread: number;
  /** The average share used, or null while no account has a reading yet. */
  usedPercent: number | null;
  /** Against the average of what is expected of each account by now. */
  pace: Pick<QuotaPace, 'state' | 'tone' | 'expectedPercent'>;
};

const poolLabels: Record<LimitSlot, string> = {
  'five-hour': '5-hour',
  weekly: 'Weekly',
  'fable-weekly': 'Fable weekly',
};

/**
 * What the accounts balanced on a computer used together, limit by limit, as each account's bars
 * show its own (requested 2026-11-10): whether, all accounts taken together, more was used than
 * is expected of them by now. Only current readings count, as only of them it is known what is
 * expected: the last reading of an account that can be read, however old, until a newer one
 * replaces it, so readings this device kept from an earlier start count from the start
 * (requested 2026-12-03). An account that cannot be read, whose limit reset since its reading, or
 * whose reading lists only some of its limits, is `unread` in every limit it may have. Until the
 * first readings arrive, the limits the accounts may have wait unmeasured: those their bars
 * showed after their last readings on this device, when every account waiting has shown its own
 * here.
 */
export function poolUsage(
  provider: ProviderId,
  readings: readonly PoolReading[],
  now: number,
): PoolLimit[] {
  const settings: ChatSettings = { provider, model: '', reasoning: '', instructions: '' };
  type Tally = {
    slot: LimitSlot;
    label: string;
    used: number[];
    from: number[];
    to: number[];
    daily: boolean;
    unread: number;
  };
  // Only limits of one length are compared: the 30 days of an account stand by themselves.
  const tallies = new Map<string, Tally>();
  // The limits each account whose reading may leave some out reported.
  const incomplete: Set<string>[] = [];
  for (const { snapshot, failed } of readings) {
    const reported = new Set<string>();
    for (const window of visibleLimits(snapshot, settings)) {
      const slot = limitSlot(window);
      const usual = window.windowMinutes === (slot === 'five-hour' ? 300 : 10080);
      const id = usual ? slot : window.label;
      reported.add(id);
      let tally = tallies.get(id);
      if (!tally) {
        const label = usual ? poolLabels[slot] : window.label;
        tally = { slot, label, used: [], from: [], to: [], daily: false, unread: 0 };
        tallies.set(id, tally);
      }
      const pace = quotaPace(window, snapshot, now, failed, !failed);
      if (pace.state === 'unknown' || window.usedPercent == null || !pace.guide) tally.unread++;
      else {
        tally.used.push(window.usedPercent);
        tally.from.push(pace.guide.from);
        tally.to.push(pace.guide.to);
        // A kind of limit has one length, so its accounts share their days or none do.
        tally.daily = pace.guide.daily;
      }
    }
    if (!snapshot || snapshot.partial) incomplete.push(reported);
  }
  const average = (values: number[]) =>
    values.reduce((sum, value) => sum + value, 0) / values.length;
  const place = ([id, { slot }]: [string, Tally]) =>
    limitSlots.indexOf(slot) * 2 + (id === slot ? 0 : 1);
  const all = [...tallies].sort((one, other) => place(one) - place(other));
  const limits = all.flatMap(([id, tally]): PoolLimit[] => {
    if (!tally.used.length) return [];
    const usedPercent = average(tally.used);
    const guide = { daily: tally.daily, from: average(tally.from), to: average(tally.to) };
    return [
      {
        id,
        label: tally.label,
        counted: tally.used.length,
        unread: tally.unread + incomplete.filter((reported) => !reported.has(id)).length,
        usedPercent,
        pace: { ...guidePace(usedPercent, guide), expectedPercent: guide.to },
      },
    ];
  });
  const waiting = readings.filter((reading) => reading.loading && !reading.failed);
  if (limits.length || !waiting.length) return limits;
  const expected = waiting.every((reading) => reading.expected)
    ? limitSlots.filter((slot) => waiting.some((reading) => reading.expected?.includes(slot)))
    : undefined;
  return visibleLimits(undefined, settings, true, expected).map((window): PoolLimit => ({
    id: limitSlot(window),
    label: poolLabels[limitSlot(window)],
    counted: 0,
    unread: readings.length,
    usedPercent: null,
    pace: { state: 'unknown', tone: 'muted', expectedPercent: null },
  }));
}

/**
 * What the accounts used together shows, which changes once for a round of readings rather than
 * with each reading that comes in (requested 2026-12-03): while any of its accounts has a newer
 * reading under way or due (`pending`), it keeps what it showed, and once they all answered it
 * shows what they used. It shows that at once when it showed nothing yet, and when the accounts
 * it adds up change, as when Settings leaves one out. One per place it is shown.
 */
export function poolHold() {
  let shown: { accounts: string; limits: PoolLimit[] } | undefined;
  return (provider: ProviderId, readings: readonly PoolReading[], now: number) => {
    const accounts = `${provider} ${readings.map((reading) => reading.connectionId).join(' ')}`;
    if (shown?.accounts !== accounts || !readings.some((reading) => reading.pending))
      shown = { accounts, limits: poolUsage(provider, readings, now) };
    return shown.limits;
  };
}

/**
 * The connections balancing leaves out, each an account on one computer: those Settings left
 * out (`balanceExcludedConnections`), or, as earlier releases saved them until the next change
 * there, every connection of an account left out (`balanceExcluded`).
 */
export function excludedConnections(
  preferences: Pick<Preferences, 'balanceExcluded' | 'balanceExcludedConnections'>,
  fleet: Pick<Fleet, 'connections'>,
) {
  if (preferences.balanceExcludedConnections)
    return new Set(preferences.balanceExcludedConnections);
  const accounts = new Set(preferences.balanceExcluded);
  return new Set(fleet.connections.filter((c) => accounts.has(c.accountId)).map((c) => c.id));
}

/**
 * The accounts a workflow's step or agent may take where it runs, of `here` (that computer's
 * accounts of its agent), that `usable` says can answer now. Balancing never gives one Settings
 * leaves out while it keeps another there (requested 2026-11-30, when a review workflow had to
 * keep to the two accounts Settings keeps in WSL): the step waits for a kept one, for its sign-in
 * or its reset, rather than take another. Where Settings keeps none, every account there takes
 * part. `left` is empty while balancing is off.
 */
export function workflowCandidates<T extends { id: string }>(
  here: readonly T[],
  left: ReadonlySet<string>,
  usable: (connection: T) => boolean = () => true,
) {
  const kept = here.filter((connection) => !left.has(connection.id));
  return (kept.length ? kept : here).filter(usable);
}

/**
 * What the saved chats say about each account, by account: the replies running on it now and
 * when a reply last started on it. Each chat counts for the account that answered it last.
 */
export function accountActivity(
  conversations: readonly Pick<Conversation, 'messages'>[],
  accountOf: (connectionId: string) => string | undefined,
) {
  const activity = new Map<string, { running: number; lastUsed: number }>();
  for (const { messages } of conversations) {
    for (let index = messages.length - 1; index >= 0; index--) {
      const message = messages[index];
      const account =
        message.role === 'assistant' && message.settings?.connectionId
          ? accountOf(message.settings.connectionId)
          : undefined;
      if (!account) continue;
      const entry = activity.get(account) ?? { running: 0, lastUsed: 0 };
      if (message.status === 'running') entry.running++;
      const started = Date.parse(message.createdAt);
      if (started > entry.lastUsed) entry.lastUsed = started;
      activity.set(account, entry);
      break;
    }
  }
  return activity;
}
