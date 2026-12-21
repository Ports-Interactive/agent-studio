/**
 * The messages this window asks this computer's app to send (src-tauri/core/src/sends.rs, ticket 5 of
 * docs/RUST-MIGRATION.md): the app adds a message and the reply that answers it to the chat as it is
 * saved, starts the reply and answers at once, and the window follows the reply by its run. The app
 * sends queued messages, goes on after usage limits and compacts idle chats by itself.
 *
 * The window shows both at once, by the ids it gives them, and leaves them out of its changes of the
 * chat until the app answers (`createWithheld`), so they reach the saved chat once, from the app, and
 * a reply the app began first leaves nothing of them behind.
 */
import { z } from 'zod';
import type { GoalAction, ReviewRequest } from './codex-goals';
import { messageSchema, type Conversation, type Message } from './domain';
import type { WorkflowSummary } from './workflow-model';

/** What the window asks the app to send. */
export type SendAsk = {
  conversationId: string;
  /** The user's message; none answers the chat's last message, as a retry does. */
  message?: Message;
  /** The ids the window shows the reply by. */
  replyId: string;
  runId: string;
  /** When the reply begins. */
  at: string;
  modelName: string;
  compact?: boolean;
  goal?: GoalAction;
  review?: ReviewRequest;
  /** The dynamic workflow the chat orchestrates, and whether it assists with a static one. */
  mission?: { runId: string; role: 'orchestrator' };
  workflowAssistant?: boolean;
  /** A rewind came before this message, which the chat no longer shows. */
  rewound?: boolean;
  /**
   * The settings the reply runs with, as they were when the message was sent: a choice made after
   * it, or one whose save has yet to reach the app, is the next reply's.
   */
  settings?: Conversation['settings'];
};

export const sendAnswerSchema = z.discriminatedUnion('kind', [
  /** The chat holds the message and its reply, which runs. */
  z.object({ kind: z.literal('sent'), reply: messageSchema }),
  /** Another reply of the chat runs, which the app may have begun itself: nothing was sent. */
  z.object({ kind: z.literal('busy') }),
]);
export type SendAnswer = z.infer<typeof sendAnswerSchema>;

/** What the window hears as the app begins a reply by itself: its chat and its run. */
export const begunReplySchema = z.object({
  conversationId: z.string().uuid(),
  runId: z.string().uuid(),
});
export type BegunReply = z.infer<typeof begunReplySchema>;
/** Why a queued message waits although the reply before it only waits for background work. */
export const queuedWaitsSchema = z.object({
  conversationId: z.string().uuid(),
  reason: z.string(),
});

/** The chats this window's workflows work in, which the app never goes on with by itself. */
export type WorkflowChats = {
  chats: string[];
  /** The dynamic workflow each orchestrator's chat drives, by chat. */
  missions: Record<string, string>;
  /** The chats that assist with a static workflow. */
  assistants: string[];
};
/**
 * Those chats, from every chat workflows started, the workflows' summaries and the runs this window
 * drives: a chat orchestrates a dynamic workflow while its session there goes on.
 */
export function workflowRoles(
  chats: Iterable<string>,
  summaries: Iterable<Pick<WorkflowSummary, 'kind' | 'chat' | 'parent'>>,
  driven: Iterable<{ id: string; sessions: { conversationId: string; endedAt?: string }[] }>,
): WorkflowChats {
  const missions: Record<string, string> = {};
  for (const run of driven)
    for (const session of run.sessions)
      if (!session.endedAt) missions[session.conversationId] = run.id;
  const assistants = [...summaries].flatMap((summary) =>
    summary.kind === 'definition' && summary.chat && !summary.parent ? [summary.chat] : [],
  );
  return { chats: [...chats].sort(), missions, assistants: assistants.sort() };
}

/** The messages of each chat that wait for the app to add them, which no change carries. */
export function createWithheld() {
  const held = new Map<string, ReadonlySet<string>>();
  return {
    hold(chatId: string, messageIds: Iterable<string>) {
      held.set(chatId, new Set(messageIds));
    },
    release(chatId: string) {
      held.delete(chatId);
    },
    /** A copy of a chat for a change of it: without them, or the same copy when it has none. */
    without(conversation: Conversation): Conversation {
      const ids = held.get(conversation.id);
      if (!ids || !conversation.messages.some((message) => ids.has(message.id)))
        return conversation;
      return {
        ...conversation,
        messages: conversation.messages.filter((message) => !ids.has(message.id)),
      };
    },
  };
}
