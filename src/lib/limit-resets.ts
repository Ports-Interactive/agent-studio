import type { Conversation, Message, ProviderId } from './domain.ts';
import { replyUsageLimit, type AutoContinue } from './usage-limits.ts';

/**
 * The usage limit that stopped a chat: when it resets, as its plan (src/lib/auto-continue.ts) or the
 * provider's own line says, and until when it holds the chat back. The relay reads this too, for the
 * pending count its pushes carry, so it imports only what runs there.
 */

/** How long after a reset the chat goes on, so the provider counts the new window by then. */
export const settle = 60_000;
/** A reset the line names a moment before the reply stopped had not been counted yet. */
const grace = 5 * 60_000;
/**
 * A chat that has not gone on this long after its plan's time waits for something other than its
 * limit: its account to be signed in, or its computer to be on.
 */
const late = 5 * 60_000;

/** What these read of a chat. */
export type LimitedChat = Pick<Conversation, 'messages'> & {
  archived?: boolean;
  settings?: { provider: ProviderId };
};

/** The reply a chat waits to go on after: its last message, stopped by a usage limit. */
export function limitedReply(conversation: Pick<Conversation, 'messages'>): Message | undefined {
  const last = conversation.messages.at(-1);
  return last?.role === 'assistant' && last.status === 'error' && replyUsageLimit(last)
    ? last
    : undefined;
}

/** When the limit a plan waits for resets, as it reckons it: a minute before its time. */
export function plannedReset(plan: AutoContinue): number | undefined {
  const at = Date.parse(plan.at ?? '');
  return Number.isFinite(at) ? at - settle : undefined;
}

/** When a reply stopped. */
const stoppedAt = (reply: Message) => Date.parse(reply.createdAt) + (reply.durationMs ?? 0);

/**
 * When the limit that stopped a reply resets, as its plan reckons it or the provider's line names
 * it; nothing where neither does. `provider` is its chat's, for a reply that did not record its own.
 */
function resetOf(reply: Message, provider?: ProviderId): number | undefined {
  const planned = reply.autoContinue && plannedReset(reply.autoContinue);
  if (planned !== undefined) return planned;
  const agent = reply.settings?.provider ?? provider;
  const text = replyUsageLimit(reply)?.text;
  const stopped = stoppedAt(reply);
  return agent && text && Number.isFinite(stopped)
    ? (namedReset(text, agent, stopped) ?? undefined)
    : undefined;
}

/** A chat's wait for the usage limit that stopped its reply: from then until it is over. */
export interface LimitWait {
  from: number;
  until: number;
}

/**
 * The wait of a reply a usage limit stopped, which the limit's icon shows running out: until its
 * chat goes on by itself or, where it will not, until the limit resets. Nothing where neither its
 * plan nor the provider's line says when.
 */
export function limitWait(reply: Message, provider?: ProviderId): LimitWait | undefined {
  const from = stoppedAt(reply);
  const reset = resetOf(reply, provider);
  if (reset === undefined || !Number.isFinite(from)) return undefined;
  const plan = reply.autoContinue;
  return { from, until: plan && !plan.off && !plan.held ? reset + settle : reset };
}

/** How much of a wait is left, in whole percent: some of it until it is over. */
export function limitLeft({ from, until }: LimitWait, now: number): number {
  if (now >= until) return 0;
  return Math.min(100, Math.max(1, Math.ceil((100 * (until - now)) / (until - from))));
}

/**
 * Until when a usage limit holds a chat back, or nothing where none does (requested 2026-12-16:
 * "show a icon when the chat had hit it's usage limit and don't count it as "pending""). Until then
 * the chat waits for its limit, not for you: its row in the sidebar shows the limit's icon, and no
 * pending count counts it. One that goes on by itself is held back until it does, or until it is
 * `late`, and one that will not waits for you from the reset: one you put away, which then waits atop
 * the Active tab, one whose continuing you cancelled, a fork, and one stopped in a /compact. Where
 * nothing names a reset, an Active chat is held back until you go on with it (`Infinity`), as is one
 * whose time is still being worked out.
 */
export function limitedUntil(chat: LimitedChat): number | undefined {
  const reply = limitedReply(chat);
  // A compaction Agent Studio ran while the chat was idle leaves it as the reply before it did.
  if (!reply || reply.idleCompact) return undefined;
  const plan = reply.autoContinue;
  if (plan && !plan.off) {
    const planned = plannedReset(plan);
    return planned === undefined ? Infinity : plan.held ? planned : planned + settle + late;
  }
  if (chat.archived) return undefined;
  return resetOf(reply, chat.settings?.provider) ?? Infinity;
}
/** Whether a usage limit holds a chat back now (`limitedUntil`). */
export const atLimit = (chat: LimitedChat, now = Date.now()) => (limitedUntil(chat) ?? 0) > now;

const months = ['jan', 'feb', 'mar', 'apr', 'may', 'jun', 'jul', 'aug', 'sep', 'oct', 'nov', 'dec'];

/** The date and time `instant` shows on the clocks of `timeZone`, this computer's by default. */
function wallClock(instant: number, timeZone?: string) {
  const parts = new Intl.DateTimeFormat('en-US', {
    timeZone,
    hourCycle: 'h23',
    year: 'numeric',
    month: 'numeric',
    day: 'numeric',
    hour: 'numeric',
    minute: 'numeric',
    second: 'numeric',
  }).formatToParts(instant);
  const part = (type: string) => Number(parts.find((p) => p.type === type)?.value);
  return {
    year: part('year'),
    month: part('month'),
    day: part('day'),
    hour: part('hour') % 24,
    minute: part('minute'),
    second: part('second'),
  };
}

/** The instant the clocks of `timeZone` show this date and time; days past a month's end roll over. */
function fromWallClock(
  year: number,
  month: number,
  day: number,
  hour: number,
  minute: number,
  timeZone?: string,
) {
  const wanted = Date.UTC(year, month - 1, day, hour, minute);
  let instant = wanted;
  // The zone's offset at a first guess, then again where that leads, which settles a guess that
  // fell on the other side of a change of offset.
  for (let i = 0; i < 2; i++) {
    const shown = wallClock(instant, timeZone);
    instant +=
      wanted -
      Date.UTC(shown.year, shown.month - 1, shown.day, shown.hour, shown.minute, shown.second);
  }
  return instant;
}

function knownZone(timeZone: string) {
  try {
    new Intl.DateTimeFormat('en-US', { timeZone });
    return true;
  } catch {
    return false;
  }
}

// Claude Code names a reset in its own words: "resets 1:50pm (America/Sao_Paulo)" within a day,
// "resets Oct 7, 1pm (America/Sao_Paulo)" further on, with the year when it is another one.
const claudeReset =
  /\bresets (?:at )?(?:([a-z]{3}) (\d{1,2})(?:, (\d{4}))?,? (?:at )?)?(\d{1,2})(?::(\d{2}))?\s?([ap]m)\b(?:\s*\(([\w+\-/]+)\))?/i;
// Codex in the local time of the computer that runs it: "try again at 3:05 PM", or another day
// as "try again at Oct 25th, 2026 3:05 PM".
const codexReset =
  /\btry again at (?:([a-z]{3}) (\d{1,2})(?:st|nd|rd|th)?, (\d{4}) )?(\d{1,2}):(\d{2})\s?([ap]m)\b/i;

/**
 * The reset the provider's line about a limit names, as the reply stopped at `stopped`: a time
 * of day is its next one, or one a moment before, which the provider had not counted yet.
 * Codex's times are read on this computer's clock, which runs its CLI.
 */
export function namedReset(text: string, provider: ProviderId, stopped: number): number | null {
  const match =
    provider === 'claude'
      ? claudeReset.exec(text)
      : provider === 'codex'
        ? codexReset.exec(text)
        : null;
  if (!match) return null;
  const [, monthName, dayText, yearText, hourText, minuteText, meridiem, zone] = match;
  const timeZone = provider === 'claude' ? zone : undefined;
  if (timeZone && !knownZone(timeZone)) return null;
  const twelve = Number(hourText);
  const minute = minuteText ? Number(minuteText) : 0;
  if (twelve < 1 || twelve > 12 || minute > 59) return null;
  const hour = (twelve % 12) + (meridiem.toLowerCase() === 'pm' ? 12 : 0);
  const today = wallClock(stopped, timeZone);
  if (!monthName) {
    const reset = fromWallClock(today.year, today.month, today.day, hour, minute, timeZone);
    return reset >= stopped - grace
      ? reset
      : fromWallClock(today.year, today.month, today.day + 1, hour, minute, timeZone);
  }
  const month = months.indexOf(monthName.toLowerCase()) + 1;
  const day = Number(dayText);
  if (!month || day < 1 || day > 31) return null;
  const year = yearText ? Number(yearText) : today.year;
  const reset = fromWallClock(year, month, day, hour, minute, timeZone);
  return yearText || reset >= stopped - grace
    ? reset
    : fromWallClock(year + 1, month, day, hour, minute, timeZone);
}
