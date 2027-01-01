import type { ChatSettings, Conversation } from './domain';
import {
  isStale,
  resetLabel,
  resetTime,
  soon,
  type LimitWindow,
  type UsageSnapshot,
  type contextFor,
} from './usage';

export type PaceTone = 'good' | 'steady' | 'watch' | 'danger' | 'muted';

const day = 86_400_000;

/**
 * What is expected of a limit at the time of a reading, were it used evenly. A limit longer than a
 * day is shared out by day (requested 2026-11-28: "it should be calculated per day, rather than the
 * exact amount, since I'm not going to be using it 24h"): its window splits into days that each end
 * at the reset's time of day, each with an equal share of the limit, so a night without use costs
 * nothing. What is expected then stands anywhere from what the earlier days' shares add up to
 * (`from`) to those shares with today's (`to`). Of a shorter limit, such as the 5-hour one, it is
 * the share of its time that is gone at the reading, `from` and `to` alike.
 */
export type PaceGuide = {
  /** Whether the limit is shared out by day, being longer than one. */
  daily: boolean;
  from: number;
  to: number;
  /** When today's share ends, in milliseconds, for a limit shared out by day. */
  until: number | null;
};

export type PaceState = 'under' | 'on-pace' | 'over' | 'used-up' | 'unknown';

export type QuotaPace = {
  state: PaceState;
  tone: PaceTone;
  /**
   * The share expected to be used: by the end of today's share for a limit shared out by day, by
   * the reading for a shorter one.
   */
  expectedPercent: number | null;
  guide: PaceGuide | null;
  /**
   * What is left for each day until the reset, today's included, or for each hour of a limit
   * shorter than a day.
   */
  allowance: number | null;
  allowanceUnit: 'hour' | 'day';
};

const tones: Record<PaceState, PaceTone> = {
  under: 'good',
  'on-pace': 'steady',
  over: 'watch',
  'used-up': 'danger',
  unknown: 'muted',
};

/** A share of a limit as it is read: a whole number, and 100 only once all of it is used. */
export const wholeShare = (share: number) =>
  share < 100 ? Math.min(99, Math.round(share)) : Math.round(share);

/**
 * How a share used compares with what is expected (`guide`). A limit shared out by day is over past
 * the shares of the days so far, today's included, and under short of the earlier days' shares, by
 * the whole numbers one reads: 29% used where 29% is expected is neither. A shorter one is over more
 * than 5 percentage points above what is expected and under more than 5 below it. A limit with
 * nothing left is used up.
 */
export function guidePace(
  used: number,
  guide: Pick<PaceGuide, 'daily' | 'from' | 'to'>,
): Pick<QuotaPace, 'tone'> & { state: Exclude<PaceState, 'unknown'> } {
  const past = guide.daily ? Math.round(used) > Math.round(guide.to) : used - guide.to > 5 + 1e-6;
  const short = guide.daily
    ? Math.round(used) < Math.round(guide.from)
    : guide.from - used > 5 + 1e-6;
  const state = used >= 100 ? 'used-up' : past ? 'over' : short ? 'under' : 'on-pace';
  return { state, tone: tones[state] };
}

/**
 * How far what is used is off what is expected by now, in the words that stand beside a bar: `6%
 * over`, `23% under`, `on pace` or `used up`, and nothing where no pace is known.
 */
export function paceWords(
  used: number | null,
  pace: Pick<QuotaPace, 'state' | 'expectedPercent'>,
): string {
  if (used == null || pace.state === 'unknown') return '';
  if (pace.state === 'used-up') return 'used up';
  if (pace.expectedPercent == null) return '';
  if (pace.state === 'on-pace') return 'on pace';
  const off = Math.abs(wholeShare(used) - Math.round(pace.expectedPercent));
  return `${Math.max(1, off)}% ${pace.state}`;
}

/** The same where it stands by itself: `6% over pace`. */
export function paceSentence(...of: Parameters<typeof paceWords>) {
  const words = paceWords(...of);
  return /over$|under$/.test(words) ? `${words} pace` : words;
}

/**
 * A limit's pace at its reading. A reading that could not be refreshed has none, nor one more than
 * three minutes old, unless a newer reading of its account is under way or can be had
 * (`renewing`), until which it stands as it was read.
 */
export function quotaPace(
  window: LimitWindow,
  snapshot: UsageSnapshot | undefined,
  now: number,
  refreshFailed = false,
  renewing = false,
): QuotaPace {
  const unknown: QuotaPace = {
    state: 'unknown',
    tone: 'muted',
    expectedPercent: null,
    guide: null,
    allowance: null,
    allowanceUnit: window.windowMinutes === 300 ? 'hour' : 'day',
  };
  if (!snapshot || window.usedPercent == null || !Number.isFinite(window.usedPercent))
    return unknown;
  if (refreshFailed || isStale(snapshot, window, now, renewing)) return unknown;
  const reset = resetTime(window.resetsAt);
  // Nothing left until its reset is used up, also where nobody can tell what is expected.
  const untimed: QuotaPace =
    window.usedPercent >= 100 && (!reset || now < reset)
      ? { ...unknown, state: 'used-up', tone: tones['used-up'] }
      : unknown;
  const duration = (window.windowMinutes ?? 0) * 60_000;
  const measuredAt = (window.checkedAt ?? snapshot.checkedAt) * 1000;
  if (
    !reset ||
    !Number.isFinite(now) ||
    !Number.isFinite(duration) ||
    duration <= 0 ||
    !Number.isFinite(measuredAt) ||
    measuredAt > now + 60_000 ||
    measuredAt < reset - duration ||
    measuredAt >= reset ||
    now >= reset ||
    window.usedPercent < 0
  )
    return untimed;

  // Match the time budget to the timestamp of the quota reading, not the ticking
  // clock: an unchanged or failed reading must not slowly look more favorable.
  const start = reset - duration;
  const share = (time: number) => ((time - start) / duration) * 100;
  const used = window.usedPercent;
  const left = Math.max(0, 100 - used);
  if (duration > day) {
    // The days until the reset, today's included, each ending at the reset's time of day.
    const days = daysUntil(reset, measuredAt);
    const until = reset - (days - 1) * day;
    const guide = {
      daily: true,
      from: share(Math.max(start, until - day)),
      to: share(until),
      until,
    };
    return {
      ...guidePace(used, guide),
      expectedPercent: guide.to,
      guide,
      allowance: left / days,
      allowanceUnit: 'day',
    };
  }
  const elapsed = share(measuredAt);
  const guide = { daily: false, from: elapsed, to: elapsed, until: null };
  return {
    ...guidePace(used, guide),
    expectedPercent: elapsed,
    guide,
    allowance: left / ((reset - measuredAt) / 3_600_000),
    allowanceUnit: 'hour',
  };
}

/**
 * The days from `time` until `reset`, the one under way included, each ending at the reset's
 * time of day.
 */
export const daysUntil = (reset: number, time: number) =>
  Math.max(1, Math.ceil((reset - time) / day));

/** By when so much is expected: the end of today's share of a week, now for a limit of hours. */
export function expectedBy(pace: Pick<QuotaPace, 'guide'>, now: number) {
  return pace.guide?.until ? `by ${soon(pace.guide.until, now)}` : 'by now';
}

/**
 * All a limit says as one points at it, and to assistive technology: what is used, what is expected
 * and by when, how far off that is, and when it resets. A reading that is only what it was says so.
 */
export function limitTitle(
  window: Pick<LimitWindow, 'usedPercent' | 'resetsAt'>,
  pace: QuotaPace,
  now: number,
  old = false,
) {
  if (window.usedPercent == null) return 'Checking usage';
  // Some languages end a month's short name with a dot of its own.
  const reset = resetLabel(window.resetsAt, now).replace(/\.?$/, '.');
  const used = `${wholeShare(window.usedPercent)}% used`;
  if (old) return `Last reported ${used}. ${reset}`;
  const expected =
    pace.expectedPercent == null
      ? ''
      : `${Math.round(pace.expectedPercent)}% expected ${expectedBy(pace, now)}`;
  const says = [used, expected, paceSentence(window.usedPercent, pace)].filter(Boolean);
  return `${says.join(', ')}. ${reset}`;
}

type Context = ReturnType<typeof contextFor>;
export type ContextPace = {
  state: 'room' | 'growing' | 'watch' | 'near' | 'full' | 'unknown';
  label: string;
  tone: PaceTone;
  advice: string;
  /** Tokens until the CLI compacts by itself, when it said where, else until the window ends. */
  remainingTokens: number | null;
  growthPerReply: number | null;
  growthSamples: number;
  /** Similar exchanges until the CLI compacts, when it said where, else until 80% of the window. */
  repliesToWarning: number | null;
};
const matching = (a: ChatSettings | undefined, b: ChatSettings) =>
  a?.provider === b.provider &&
  a.model === b.model &&
  a.reasoning === b.reasoning &&
  a.instructions === b.instructions;

export function contextPace(
  conversation: Conversation | undefined,
  settings: ChatSettings,
  context: Context,
): ContextPace {
  const empty: ContextPace = {
    state: 'unknown',
    label: 'Status unavailable',
    tone: 'muted',
    advice: 'Measured context and a known window are needed to assess room.',
    remainingTokens: null,
    growthPerReply: null,
    growthSamples: 0,
    repliesToWarning: null,
  };
  if (
    context.reported == null ||
    context.capacity == null ||
    context.capacity <= 0 ||
    context.percent == null
  )
    return empty;

  const points: number[] = [];
  let latestModel: string | null | undefined;
  for (let i = (conversation?.messages.length ?? 0) - 1; i >= 0 && points.length < 6; i--) {
    const message = conversation!.messages[i];
    if (message.role !== 'assistant') continue;
    if (message.compact || message.compactions?.some((c) => c.status === 'complete')) break;
    if (!points.length && message.status === 'running' && message.usage?.contextInput == null)
      continue;
    const count = message.usage?.contextInput;
    if (
      !matching(message.settings, settings) ||
      count == null ||
      !Number.isFinite(count) ||
      count < 0
    )
      break;
    const window = message.usage?.compactWindow ?? message.usage?.contextWindow;
    if (window != null && window !== context.capacity) break;
    if (points.length && (message.usage?.model !== latestModel || count > points.at(-1)!)) break;
    // A decrease can mean compaction or a reset. Start a new trend after it.
    latestModel = message.usage?.model;
    points.push(count);
  }
  const samples = Math.max(0, points.length - 1);
  const growth = samples >= 2 ? (points[0] - points.at(-1)!) / samples : null;
  // The room ends where the CLI compacts by itself, when it said where (requested 2026-12-05).
  const room = context.compactAt ?? context.capacity;
  const mark = context.compactAt ?? context.capacity * 0.8;
  const toWarning =
    growth != null && growth > 0
      ? Math.max(0, Math.ceil((mark - context.reported) / growth))
      : null;
  const used = (context.reported / room) * 100;
  const state =
    used >= 100
      ? 'full'
      : used >= 90
        ? 'near'
        : used >= 80
          ? 'watch'
          : toWarning != null && toWarning <= 3
            ? 'growing'
            : 'room';
  // Past that point the CLI compacts before its next request, rather than running out of room.
  const compacts = context.compactAt != null;
  const agent = settings.provider === 'codex' ? 'Codex' : 'Claude';
  return {
    state,
    label: {
      room: 'Room available',
      growing: 'Growing quickly',
      watch: 'Watch context',
      near: 'Nearly full',
      full: compacts ? 'Compacts next' : 'At capacity',
    }[state],
    tone:
      state === 'full' || state === 'near'
        ? 'danger'
        : state === 'watch' || state === 'growing'
          ? 'watch'
          : 'good',
    remainingTokens: Math.max(0, room - context.reported),
    growthPerReply: growth,
    growthSamples: samples,
    repliesToWarning: toWarning,
    advice:
      state === 'full'
        ? compacts
          ? `${agent} compacts this chat at its next request.`
          : 'Start a new chat with a summary before continuing.'
        : compacts && state !== 'room'
          ? `${agent} compacts this chat soon.`
          : state === 'near'
            ? 'Start a new chat soon; carry over a short summary.'
            : state === 'watch' || state === 'growing'
              ? 'Summarize and start a new chat soon.'
              : 'There is room to continue this chat.',
  };
}

export function forecastWarning(
  context: Context,
): { label: string; tone: PaceTone; advice: string } | null {
  const percent = context.estimatedPercent;
  if (percent == null || percent < 80) return null;
  return {
    label:
      percent >= 100
        ? 'Estimate exceeds window'
        : percent >= 90
          ? 'Estimate nearly full'
          : 'Estimate above 80%',
    tone: percent >= 90 ? 'danger' : 'watch',
    advice:
      percent >= 90
        ? 'Shorten the draft or start a new chat before sending.'
        : 'Keep the next message focused; consider a new chat soon.',
  };
}
