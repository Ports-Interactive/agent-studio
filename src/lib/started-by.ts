import { z } from 'zod';

/**
 * What a chat and its messages keep of the chats agents start (src/lib/started-chats.ts), apart
 * from what reads them, since the domain's own schemas hold these.
 */

/** The chat whose agent started a chat, and the run of the reply that did. Never changed. */
export const startedBySchema = z.object({
  chatId: z.string().uuid(),
  runId: z.string().uuid().optional(),
  // It stands among the user's chats as one of its own: listed, counted and announced as any, and
  // its starter reads it only when it asks.
  apart: z.literal(true).optional(),
});
export type StartedBy = z.infer<typeof startedBySchema>;

/** How a started chat's reply ended, as the chat that started it is told. */
const resultKind = z.enum(['complete', 'error', 'cancelled', 'limited']).catch('complete');
export type ResultKind = z.infer<typeof resultKind>;
/**
 * The chats whose agents wrote a message: the one that started this chat, which gives it a task or
 * sends it on, any other of the user's, or chats this one started, whose replies ended (`result`). Its
 * text is what the agent reads, whole, and goes to it as the user's own words do.
 */
export const sendersSchema = z
  .array(z.object({ chatId: z.string().uuid(), name: z.string(), result: resultKind.optional() }))
  .min(1);
export type Sender = z.infer<typeof sendersSchema>[number];
