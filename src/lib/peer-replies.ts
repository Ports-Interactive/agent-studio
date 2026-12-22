import { z } from 'zod';
import type { Conversation, Message } from './domain.ts';

/**
 * A message another chat's agent sends a chat whose reply ended reaches the chat's parked CLI,
 * which answers it in a turn of its own, and that turn becomes a reply of the chat
 * (src-tauri/core/src/peer_replies.rs; requested 2026-12-07: "neither saw on the receiving chat that
 * they received a message, only that they sent one back"). The chat keeps the message as one
 * another chat sent (`fromChat`), and its window follows the reply as it follows one a reload left
 * running. So does a turn the parked CLI begins for its background work, a Monitor's event or end
 * or a background command's end (requested 2026-12-16: "Show them as replies"): the chat keeps a
 * line naming what began it (`fromWork`) above the reply.
 */

/**
 * Who sent such a message: their chat, when it is one of this computer's, and the name their
 * session goes by, as Claude Code lists it.
 */
export const fromChatSchema = z.object({
  chatId: z.string().uuid().optional(),
  name: z.string(),
});
export type FromChat = z.infer<typeof fromChatSchema>;

/**
 * The ids the app gave the message a chat keeps for such a turn and the reply that answers it, as
 * it adds both to the chat itself (src-tauri/core/src/reply_record.rs): the window adds the same
 * two. Apps that do not add them name none.
 */
const turnIds = {
  messageId: z.string().uuid().optional(),
  replyId: z.string().uuid().optional(),
};

/** A turn the computer took over, as it reports it (`PeerTurn` in src-tauri/core/src/peer_replies.rs). */
export const peerTurnSchema = z.object({
  chatId: z.string().optional(),
  name: z.string(),
  text: z.string(),
  at: z.number().int().nonnegative(),
  ...turnIds,
});
export type PeerTurn = z.infer<typeof peerTurnSchema>;

/** What reported, of a chat's background work: a Monitor, a background command, or neither alone. */
const workKind = z.enum(['monitor', 'command', 'work']).catch('work');
/**
 * What began a turn the parked CLI took for its background work, as the computer reports it
 * (`ReportTurn` in src-tauri/core/src/peer_replies.rs): its text names each thing a line, in Claude
 * Code's words where its output has them.
 */
export const reportTurnSchema = z.object({
  kind: workKind,
  text: z.string(),
  at: z.number().int().nonnegative(),
  ...turnIds,
});
export type ReportTurn = z.infer<typeof reportTurnSchema>;
/** The line a chat keeps for such a turn: what reported, its message's text saying the rest. */
export const fromWorkSchema = z.object({ kind: workKind });
export type FromWork = z.infer<typeof fromWorkSchema>;

/** What windows hear as a reply takes over such a turn: a peer's message or a report. */
export const peerReplySchema = z
  .object({
    runId: z.string().uuid(),
    conversationId: z.string().uuid(),
    peer: peerTurnSchema.optional(),
    report: reportTurnSchema.optional(),
  })
  .refine((reply) => !reply.peer !== !reply.report, 'Names one message');
export type PeerReply = z.infer<typeof peerReplySchema>;

/**
 * What such a message begins with in a run request's history, which the computer's binding
 * recognizes as one the chat's session received by itself (`PEER_MESSAGE` in
 * src-tauri/core/src/providers/sessions.rs).
 */
export const peerMessage = '\n\nMessage from another chat (earlier context):\n';

/**
 * Such a message as a run request's history holds it. It names the sender as the message records
 * it, never by their chat's title, which can change, so the text stays the one the session's
 * binding recorded.
 */
export function peerHistory(from: FromChat, text: string) {
  return peerMessage + JSON.stringify({ ...(from.name ? { from: from.name } : {}), text });
}

/**
 * What a report of background work begins with in a run request's history, which the computer's
 * binding recognizes as one the chat's session received by itself (`REPORT_MESSAGE` in
 * src-tauri/core/src/providers/sessions.rs).
 */
export const reportMessage = '\n\nBackground work reported (earlier context):\n';

/** Such a report as a run request's history holds it. */
export const reportHistory = (text: string) => reportMessage + JSON.stringify({ text });

const uuid = z.string().uuid();

/**
 * The message a chat keeps for such a turn, and the reply that answers it, running. The reply
 * runs on the process the chat's last reply parked, with that reply's settings, so it records
 * them as its own.
 */
export function peerReplyMessages(
  conversation: Pick<Conversation, 'messages' | 'settings'>,
  { runId, peer, report }: Pick<PeerReply, 'runId' | 'peer' | 'report'>,
): { message: Message; reply: Message } {
  const createdAt = new Date(peer?.at ?? report?.at ?? Date.now()).toISOString();
  const last = conversation.messages.findLast((m) => m.role === 'assistant' && m.settings);
  const ids = peer ?? report;
  const message: Message = {
    id: ids?.messageId ?? crypto.randomUUID(),
    role: 'user',
    ...(peer
      ? {
          fromChat: {
            ...(peer.chatId && uuid.safeParse(peer.chatId).success ? { chatId: peer.chatId } : {}),
            name: peer.name,
          },
        }
      : { fromWork: { kind: report?.kind ?? 'work' } }),
    blocks: [{ type: 'markdown', text: peer?.text ?? report?.text ?? '' }],
    status: 'complete',
    createdAt,
  };
  const reply: Message = {
    id: ids?.replyId ?? crypto.randomUUID(),
    role: 'assistant',
    // A copy, whether the chat is the page's state or plain data.
    settings: JSON.parse(JSON.stringify(last?.settings ?? conversation.settings)),
    modelName: last?.modelName ?? '',
    ...(last?.executionLabel ? { executionLabel: last.executionLabel } : {}),
    runId,
    blocks: [],
    status: 'running',
    createdAt,
  };
  return { message, reply };
}
