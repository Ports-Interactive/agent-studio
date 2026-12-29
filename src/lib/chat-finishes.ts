import { endedWithoutRun, interruptedReplyError, type Conversation, type Message } from './domain';
import { putAway } from './monitored-chats';

/**
 * Where the latest reply of a chat stands for a window that tells its reader when chats finish, with
 * alerts (desktop-notifications.ts) and the sidebar's dots (finished-chats.ts): it `runs`, it
 * completed but its chat is `held` by a Monitor (monitored-chats.ts), it `finished` the chat in this
 * session, or it had ended before this window met it, which is `known` and no news.
 */
export type ReplyStanding = {
  state: 'runs' | 'held' | 'finished' | 'known';
  archived?: boolean;
  updatedAt?: string;
};

// A reply this window first meets finished is news when it started during this session,
// however long it ran; the allowance covers a clock behind the other computer's.
const skew = 60_000;
/** Whether a reply first met now began in the session that started then. */
export function startedSince(reply: Pick<Message, 'createdAt'>, started: number, now: number) {
  const created = Date.parse(reply.createdAt);
  return created >= started - skew && created <= now;
}

/**
 * The reply's standing after another look at its chat, given the last one, and whether it finishes
 * the chat now. `monitored` says whether Monitors keep the chat at work, and `fresh` whether a reply
 * not met before is news.
 */
export function followReply(
  last: ReplyStanding | undefined,
  chat: Partial<Pick<Conversation, 'archived' | 'updatedAt'>>,
  reply: Pick<Message, 'status' | 'runId' | 'error' | 'cutOff'>,
  { monitored, fresh }: { monitored: boolean; fresh: boolean },
): { standing: ReplyStanding; finishes: boolean } {
  const stands = (state: ReplyStanding['state'], finishes = false) => ({
    standing: { state, archived: chat.archived, updatedAt: chat.updatedAt },
    finishes,
  });
  // A reply restored as interrupted may still be running on another computer, whose copy replaces
  // it on the next sync, so it has not finished until a reply says so. One that ended without its
  // run, in a conflict copy or found abandoned, is no news either, nor one a stop cut off or its agent
  // ended since the computer restarts (cut-off.ts).
  const ended =
    reply.status !== 'running' &&
    !reply.cutOff &&
    reply.error !== interruptedReplyError &&
    !endedWithoutRun(reply);
  if (last?.state === 'finished') return stands('finished');
  if (!ended) return stands(last?.state === 'known' ? 'known' : 'runs');
  // Only a completed reply hands its chat over to a Monitor.
  if (reply.status === 'complete') {
    // Its reader ended the Monitor with the chat: that is no end to tell.
    if (last?.state === 'held' && putAway(last, chat)) return stands('finished');
    // One that ended before this window met it goes on as well.
    if (monitored) return stands('held');
  }
  return last?.state === 'known' || (!last && !fresh) ? stands('known') : stands('finished', true);
}
