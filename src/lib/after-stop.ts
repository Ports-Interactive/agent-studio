import { liveAction } from './activity-groups.ts';
import { cutOffReply, stopCause } from './cut-off.ts';
import type { Message } from './domain.ts';

/**
 * What the end of a chat a stop cut off shows (asked for on 2026-12-28, the user's pick 1E); which chats
 * wait for their user to go on is in started-chats.ts. The native window has the same rules
 * (native/src/model/cut_off.rs and native/src/stops/cut_off.rs): change both together.
 */

/** How far apart two stops of a chat may be to count together (the core's sends/after_stop.rs). */
const again = 60 * 60_000;

/**
 * How often in a row a stop cut off the chat these messages end, each soon after the one before it, and
 * within how many minutes: nothing where it was once.
 */
export function stopsInARow(
  messages: readonly Message[],
): { count: number; minutes: number } | undefined {
  const stopped = (message: Message | undefined) => {
    const cut = message && cutOffReply({ messages: [message] })?.cutOff;
    const at = cut && !cut.saved ? Date.parse(cut.at) : NaN;
    return Number.isFinite(at) ? at : undefined;
  };
  const last = stopped(messages.at(-1));
  if (last === undefined) return undefined;
  let first = last;
  let count = 1;
  // The message it went on with, and before that the reply the stop before cut off.
  for (let at = messages.length - 2; at >= 1; at -= 2) {
    const before = messages[at].afterStop ? stopped(messages[at - 1]) : undefined;
    if (before === undefined || first - before > again) break;
    first = before;
    count++;
  }
  return count > 1
    ? { count, minutes: Math.max(1, Math.round((last - first) / 60_000)) }
    : undefined;
}

/** What a reply was at as a stop cut it off, in a few words, where its work is here to tell. */
export function wasDoing(reply: Pick<Message, 'blocks'>): string {
  for (const block of reply.blocks.toReversed()) {
    if (block.type === 'markdown') return 'writing';
    if (block.type === 'reasoning') return 'thinking';
    if (block.type !== 'activity' || !block.tool) continue;
    // Between two calls its model thinks.
    if (block.tool.status !== 'running' && block.tool.status !== 'cancelled') return 'thinking';
    const { verb, target } = liveAction(block.tool, 'running');
    const words = [verb, target].filter(Boolean).join(' ');
    return words.charAt(0).toLowerCase() + words.slice(1);
  }
  return '';
}

/** What stands at the end of a reply a stop cut off. */
export type CutOffShown = {
  title: string;
  /** Its chat ends in it: when it stopped, and what its agent was at. */
  card?: { at: string; doing: string };
};

/**
 * What the reply `messages[index]` shows of the stop that cut it off: a card where its chat ends in it, and
 * a line where its user went on with words of their own. Where the app had it go on, the message after it
 * says so.
 */
export function cutOffShown(messages: readonly Message[], index: number): CutOffShown | undefined {
  const reply = messages[index];
  const cut = reply?.status === 'running' ? undefined : reply?.cutOff;
  if (!cut) return undefined;
  const title = cut.saved
    ? 'Ended for the restart'
    : cut.asked
      ? 'Cut off for the restart'
      : `Cut off as ${stopCause(cut)}`;
  if (index < messages.length - 1) return messages[index + 1].afterStop ? undefined : { title };
  const doing = cut.saved ? 'saved where it stood' : wasDoing(reply);
  const row = stopsInARow(messages);
  if (!row) return { title, card: { at: cut.at, doing } };
  const count = row.count === 2 ? 'twice' : `${row.count} times`;
  const minutes = row.minutes === 1 ? 'a minute' : `${row.minutes} minutes`;
  return { title: `Cut off ${count} in ${minutes}`, card: { at: cut.at, doing } };
}
