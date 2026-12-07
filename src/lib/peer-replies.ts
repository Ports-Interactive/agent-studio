import { z } from 'zod';
import type { Conversation, Message } from './domain.ts';

/**
 * A message another chat's agent sends a chat whose reply ended reaches the chat's parked CLI,
 * which answers it in a turn of its own, and that turn becomes a reply of the chat
 * (src-tauri/src/peer_replies.rs; requested 2026-12-07: "neither saw on the receiving chat that
 * they received a message, only that they sent one back"). The chat keeps the message as one
 * another chat sent (`fromChat`), and its window follows the reply as it follows one a reload left
 * running.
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

/** A turn the computer took over, as it reports it (`PeerTurn` in src-tauri/src/peer_replies.rs). */
export const peerTurnSchema = z.object({
  chatId: z.string().optional(),
  name: z.string(),
  text: z.string(),
  at: z.number().int().nonnegative(),
});
export type PeerTurn = z.infer<typeof peerTurnSchema>;
/** What windows hear as a reply takes over such a turn. */
export const peerReplySchema = z.object({
  runId: z.string().uuid(),
  conversationId: z.string().uuid(),
  peer: peerTurnSchema,
});
export type PeerReply = z.infer<typeof peerReplySchema>;

/**
 * What such a message begins with in a run request's history, which the computer's binding
 * recognizes as one the chat's session received by itself (`PEER_MESSAGE` in
 * src-tauri/src/providers/sessions.rs).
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

const uuid = z.string().uuid();

/**
 * The message a chat keeps for such a turn, and the reply that answers it, running. The reply
 * runs on the process the chat's last reply parked, with that reply's settings, so it records
 * them as its own.
 */
export function peerReplyMessages(
  conversation: Pick<Conversation, 'messages' | 'settings'>,
  { runId, peer }: Pick<PeerReply, 'runId' | 'peer'>,
): { message: Message; reply: Message } {
  const createdAt = new Date(peer.at).toISOString();
  const last = conversation.messages.findLast((m) => m.role === 'assistant' && m.settings);
  const message: Message = {
    id: crypto.randomUUID(),
    role: 'user',
    fromChat: {
      ...(peer.chatId && uuid.safeParse(peer.chatId).success ? { chatId: peer.chatId } : {}),
      name: peer.name,
    },
    blocks: [{ type: 'markdown', text: peer.text }],
    status: 'complete',
    createdAt,
  };
  const reply: Message = {
    id: crypto.randomUUID(),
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
