import { followReply, startedSince, type ReplyStanding } from './chat-finishes';
import type { Conversation, Message } from './domain';
import { toldReply } from './started-chats';

type Reply = Pick<
  Message,
  'role' | 'status' | 'runId' | 'createdAt' | 'error' | 'idleCompact' | 'interim'
> &
  Partial<Pick<Message, 'sentBy' | 'afterStop' | 'senders' | 'answerTo'>>;
type Chat = Pick<Conversation, 'id' | 'archived' | 'updatedAt'> & { messages: readonly Reply[] };
/** The run each chat has not been read since it finished, or told its reader something. */
export type FinishedChats = Record<string, string>;

/**
 * Sidebar marks for chats whose reply finished while the reader was looking elsewhere.
 * Reading belongs to the window that did it, so marks stay in memory here: never saved,
 * exported or synced. The first snapshot is a baseline, so restored history and replies that
 * ended before this session are never marked, and each mark names the run that finished, so
 * another reply, a rewritten history or a deleted chat drops it. The marks given are left
 * untouched, and returned unchanged when nothing moved.
 * A running reply whose agent told the user something meanwhile (`interim`) marks its chat too, until
 * it is read.
 * A completed reply whose chat Monitors keep at work (`monitored`, src/lib/monitored-chats.ts) has
 * not finished it yet: it counts as finished once they no longer do, whether or not it was read
 * meanwhile, unless the user moved the chat to History, which ends its Monitors. While that is not
 * known yet, the chat waits for the next look.
 */
export function createFinishedChatTracker(now = Date.now) {
  let ready = false;
  const started = now();
  // Where each run stood at the last look, and how many messages it had sent by then. Bounded like
  // lifecycle alerts.
  const runs = new Map<string, { standing: ReplyStanding; sent: number }>();
  return (
    chats: readonly Chat[],
    marked: FinishedChats,
    open?: string,
    monitored: (chatId: string) => boolean | undefined = () => false,
  ): FinishedChats => {
    let next = marked;
    const change = () => (next === marked ? (next = { ...marked }) : next);
    const present = new Set<string>();
    for (const chat of chats) {
      present.add(chat.id);
      const held = monitored(chat.id);
      if (held === undefined) continue;
      // A compaction Agent Studio ran while the chat was idle leaves the mark of the reply before.
      // So does what it answered another chat's agent since, which is that one's news.
      const reply = toldReply(chat.messages);
      const runId = reply?.runId;
      // Only a mark for the reply a reader would meet now survives.
      let unread = runId && marked[chat.id] === runId ? runId : undefined;
      if (reply && runId) {
        const last = runs.get(runId);
        const fresh = ready && startedSince(reply, started, now());
        const { standing, finishes } = followReply(last?.standing, chat, reply, {
          monitored: held,
          fresh,
        });
        const sent = reply.interim?.length ?? 0;
        const tells = standing.state === 'runs' && sent > (last?.sent ?? (fresh ? 0 : sent));
        if ((finishes || tells) && chat.id !== open) unread = runId;
        // Most recently seen last, so the runs of chats still present are the last to go.
        runs.delete(runId);
        runs.set(runId, { standing, sent });
      }
      if (unread === marked[chat.id]) continue;
      if (unread) change()[chat.id] = unread;
      else delete change()[chat.id];
    }
    // A chat this device no longer holds takes its mark along.
    for (const id of Object.keys(marked)) if (!present.has(id)) delete change()[id];
    ready = true;
    // Bound session memory to more than the chats themselves hold; evicted historical runs
    // also fail the freshness check.
    while (runs.size > Math.max(2048, chats.length * 2)) runs.delete(runs.keys().next().value!);
    return next;
  };
}
