import { followReply, startedSince, type ReplyStanding } from './chat-finishes';
import type { Conversation, Message, Workspace } from './domain';
import {
  attentionKeys,
  chatNotification,
  messageKeys,
  provisionalAttention,
  type PushNotice,
} from './notifications';
import { toldReply, worksForAgent } from './started-chats';

/**
 * How long a question tool may run before its question is recorded. Claude reports
 * AskUserQuestion as it begins, seconds before the question, so its alert waits this long to
 * carry the question, and goes out with the generic line only if none arrives.
 */
export const questionGrace = 5_000;

// Snapshots contain only run identities and lifecycle flags, never message text; each
// notice carries its chat's title and a line about the reply.
// The first snapshot is a baseline so opening saved history cannot ring the bell.
// `wake` asks for another snapshot after a delay, when an alert waits for its question.
// A completed reply whose chat Monitors keep at work (`monitored`, src/lib/monitored-chats.ts) has
// not finished it yet: its alert goes out in the first snapshot without them, unless the user moved
// the chat to History meanwhile, which ends its Monitors. While that is not known yet, the chat waits
// for the next snapshot.
// What a chat does for another chat's agent is that one's news: only what it asks the user meanwhile
// alerts them. The reply before it is told all the same, which that agent may have followed at once.
export function createDesktopNotificationTracker(now = Date.now, wake?: (delay: number) => void) {
  let ready = false;
  const started = now();
  const runs = new Map<
    string,
    { standing: ReplyStanding; attention: Set<string>; told: Set<string>; asked?: number }
  >();
  return (
    workspace: Pick<Workspace, 'conversations'>,
    monitored: (chatId: string) => boolean | undefined = () => false,
  ): PushNotice[] => {
    const notices: PushNotice[] = [];
    let soonest = Number.POSITIVE_INFINITY;
    const follow = (conversation: Conversation, message: Message, held: boolean) => {
      if (!message.runId) return;
      const others = worksForAgent(conversation, message.runId);
      const old = runs.get(message.runId);
      const fresh = ready && startedSince(message, started, now());
      const { standing, finishes } = followReply(old?.standing, conversation, message, {
        monitored: held,
        fresh,
      });
      const running = standing.state === 'runs';
      const attention = new Set(old?.attention);
      const told = new Set(old?.told);
      let asked = old?.asked;
      if (ready && (old || fresh)) {
        if (finishes) {
          const kind = message.status as 'complete' | 'cancelled' | 'error';
          if (!others)
            notices.push({
              kind,
              conversationId: conversation.id,
              tag: `${message.runId}:terminal`,
              ...chatNotification(kind, conversation, message),
            });
        } else if (running) {
          const provisional = provisionalAttention(message);
          for (const key of attentionKeys(message)) {
            if (attention.has(key)) continue;
            if (key === 'attention' && provisional) {
              asked ??= now();
              const left = asked + questionGrace - now();
              if (left > 0) {
                soonest = Math.min(soonest, left);
                continue;
              }
            }
            attention.add(key);
            notices.push({
              kind: 'attention',
              conversationId: conversation.id,
              tag: `${message.runId}:${key}`,
              ...chatNotification('attention', conversation, message, key),
            });
          }
          // What the agent told the user while the reply goes on: the latest alerts for those
          // that came with it.
          const news = messageKeys(message, now()).filter((key) => !told.has(key));
          for (const key of news) told.add(key);
          const latest = news.at(-1);
          if (latest && !others)
            notices.push({
              kind: 'complete',
              conversationId: conversation.id,
              tag: `${message.runId}:${latest}`,
              ...chatNotification('complete', conversation, message, latest),
            });
        }
      } else if (running) {
        // A reply that ended asks nothing more, so a first look reads only the calls of those
        // still running: reading every chat's last reply through the page's state made all of
        // their calls reactive, 130 MB with 556 chats on 2026-11-10.
        for (const key of attentionKeys(message)) attention.add(key);
        for (const key of messageKeys(message, now())) told.add(key);
      }
      // Most recently seen last, so the runs of chats still present are the last to go.
      runs.delete(message.runId);
      runs.set(message.runId, { standing, attention, told, asked });
    };
    for (const conversation of workspace.conversations) {
      const held = monitored(conversation.id);
      if (held === undefined) continue;
      // A compaction Agent Studio ran while the chat was idle is no news (src/lib/idle-compact.ts).
      const last = conversation.messages.findLast((m) => m.role === 'assistant' && !m.idleCompact);
      for (const message of new Set([toldReply(conversation.messages), last]))
        if (message) follow(conversation, message, held);
    }
    ready = true;
    // Bound session memory to more than the chats themselves hold; evicted historical runs
    // also fail the freshness check.
    while (runs.size > Math.max(2048, workspace.conversations.length * 2))
      runs.delete(runs.keys().next().value!);
    if (wake && Number.isFinite(soonest)) wake(soonest);
    return notices;
  };
}
