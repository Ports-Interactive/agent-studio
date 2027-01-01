import type { Conversation, Message } from './domain';
import { awaitingAnswer } from './notifications';
import type { RowWays } from './row-ways';
import { toldReply } from './started-chats';

/** What a chat in use, or a run beside it, does and holds for its user, as its row tells it. */
export type RowState = {
  /** It works by itself. */
  works?: boolean;
  /** It goes on by itself once what it waits for is there. */
  waits?: boolean;
  /** It waits for its user's answer. */
  asks?: boolean;
  /** A stop cut it off, from where it goes on once its user says so (cut-off.ts). */
  cut?: boolean;
  /** Its reply ended and its user has not seen that yet. */
  ended?: boolean;
  /** That reply failed. */
  failed?: boolean;
  /** Its row is among those in use, where one that does nothing was read. */
  listed?: boolean;
};

/** How a row stands among the others. */
export type RowStand = 'works' | 'waits' | 'done' | 'asks' | 'cut' | 'bad' | 'read';

/**
 * How a row stands, by which it looks (row-ways.ts; the native window's rows have the same,
 * native/src/sidebar/rows/face.rs). What works or waits by itself steps back, and what is its user's
 * turn stands out: marked until they saw it (requested 2026-12-27), and more quietly after that
 * (requested 2026-12-28: "highlight the chat that is finished but was already read"). History has
 * none of it: its rows look as they always did.
 */
export function rowStands(row: RowState): RowStand | undefined {
  if (row.asks) return 'asks';
  if (row.cut) return 'cut';
  if (row.waits) return 'waits';
  if (row.works) return 'works';
  if (row.ended) return row.failed ? 'bad' : 'done';
  return row.listed ? 'read' : undefined;
}

/** Whether a row is marked: what ended or asks, and what was read where that keeps its marks. */
export const rowMarked = (stand: RowStand | undefined, since: number | undefined, ways: RowWays) =>
  stand === 'done' ||
  stand === 'asks' ||
  stand === 'cut' ||
  stand === 'bad' ||
  // One nobody can say anything of, not even when it was used, is as any other.
  (stand === 'read' && since !== undefined && ways.read.includes('same'));

const names: Record<RowStand, string> = {
  works: 'is-work',
  waits: 'is-wait',
  done: 'is-done',
  asks: 'is-asks',
  // It goes on once its user sees to it, as one that asks does.
  cut: 'is-asks',
  bad: 'is-bad',
  read: 'is-read',
};
/** The classes a row's look goes by (styles.css). */
export const rowClass = (stand: RowStand | undefined, marked: boolean) =>
  stand && ['stands', names[stand], marked && 'is-new', marked && stand === 'read' && 'is-dim'];

/** How long ago something was, in the fewest words. */
export function agoText(passed: number): string {
  const seconds = Math.max(0, passed) / 1000;
  if (seconds < 60) return 'now';
  if (seconds < 3600) return `${Math.floor(seconds / 60)}m ago`;
  if (seconds < 86_400) return `${Math.floor(seconds / 3600)}h ago`;
  return `${Math.floor(seconds / 86_400)}d ago`;
}

/** What a row's description adds for assistive technology, as its tag says it to the eye. */
export function standText(stand: RowStand | undefined, ago: string | undefined) {
  if (!stand || !ago || stand === 'works' || stand === 'waits') return undefined;
  const what = { asks: 'Asked', cut: 'Cut off', bad: 'Failed', done: 'Finished', read: 'Finished' };
  return `${what[stand]} ${ago}`;
}

type Replies = Pick<Conversation, 'id' | 'updatedAt'> & {
  messages: readonly Pick<
    Message,
    | 'role'
    | 'status'
    | 'createdAt'
    | 'durationMs'
    | 'idleCompact'
    | 'questions'
    | 'elicitations'
    | 'cutOff'
    | 'sentBy'
    | 'afterStop'
    | 'senders'
    | 'answerTo'
  >[];
};

/** The time `at` says, if any can be read from it. */
const timeOf = (at: string | undefined) => {
  const time = Date.parse(at ?? '');
  return Number.isFinite(time) ? time : undefined;
};

/**
 * Since when a reply waits for its user: since the first of what they have yet to answer was asked,
 * which the computer that runs it notes. Nothing where one of these came from a release before that.
 */
function asksSince(asked: readonly ({ status: string; askedAt?: string } | undefined)[]) {
  const pending = asked.filter((each) => each?.status === 'pending');
  const times = pending.map((each) => timeOf(each?.askedAt) ?? NaN);
  const first = Math.min(...times);
  return Number.isFinite(first) ? first : undefined;
}

/**
 * Since when a chat stands as it does with its last reply that its user hears of: since it asks them
 * something, since a stop cut it off, or since it ended. Nothing where nobody noted that.
 */
export function standsSince(chat: Replies): number | undefined {
  const last = chat.messages.findLast((m) => m.role === 'assistant');
  if (last?.status === 'running' && awaitingAnswer(last))
    return asksSince([...(last.questions ?? []), ...(last.elicitations ?? [])]);
  const reply = chat.messages.findLast((m) => m.role === 'assistant' && !m.idleCompact);
  // What it answered other chats' agents since leaves it as its user had it.
  const told = toldReply(chat.messages) ?? reply;
  const began = timeOf(told?.createdAt);
  if (!reply || !told || began === undefined) return undefined;
  if (reply.cutOff && reply.status !== 'running') {
    // It asks still what it had asked by then, but for a plan, which it shows again.
    const asked = reply.questions?.filter((q) => q.status === 'pending' && !q.planApproval);
    return asked?.length ? asksSince(asked) : timeOf(reply.cutOff.at);
  }
  if (told.durationMs !== undefined) return began + told.durationMs;
  if (told !== reply) return undefined;
  // One that was cut off has nobody who noted when: its chat was changed last then.
  const changed = timeOf(chat.updatedAt) ?? began;
  return Math.max(changed, began);
}
