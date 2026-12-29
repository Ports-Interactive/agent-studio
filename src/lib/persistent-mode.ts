import { z } from 'zod';
import type { ToolActivity } from './activity.ts';
import type { ChatSettings, Conversation, Message } from './domain.ts';

/**
 * Codex's Persistent mode (requested 2026-12-16, docs/promises/sessions.md): a reply that goes on
 * for hours or days by itself. Its agent tells the user what it finds while it works, asks without
 * waiting for the answer, and rests between its checks until something is due or a message wakes
 * it. Codex names the mode as a reasoning effort, and the reader chooses it as one, past the model's
 * levels. A chat keeps it apart from its level (`ChatSettings.persistent`), since earlier releases
 * refuse a chat whose level they do not know.
 */
/** What the mode is called among the levels. */
export const persistentName = 'Persistent';

/** The operation of the record that stands for a rest (src-tauri/core/src/protocol/activity.rs). */
export const restOperation = 'rest';
/** Whether a call is a rest of the reply's own agent, or of one of its sub-agents. */
export const isRest = (tool: Pick<ToolActivity, 'operation'>) => tool.operation === restOperation;

/**
 * The progress comments a reply sent the user as messages while it went on, by their ids, and when
 * each was sent. Their text stays with the reply's work, where they were written, so a release that
 * drops this list shows them as the comments they are.
 */
export const interimSchema = z.array(z.object({ id: z.string(), at: z.string().optional() }));
export type InterimMessage = z.infer<typeof interimSchema>[number];
/** The messages two copies of a reply hold, in one order whichever copy comes first. */
export function mergeInterim(left: InterimMessage[] = [], right: InterimMessage[] = []) {
  const sent = new Map<string, InterimMessage>();
  for (const message of [...left, ...right])
    if (!sent.get(message.id)?.at) sent.set(message.id, message);
  const order = (a: InterimMessage, b: InterimMessage) =>
    (a.at ?? '').localeCompare(b.at ?? '') || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0);
  return [...sent.values()].sort(order);
}
/** What a reply told the user while it went on, in the order it was written. */
export function interimTexts(message: Pick<Message, 'blocks' | 'interim'>): string[] {
  const sent = new Set(message.interim?.map((item) => item.id));
  if (!sent.size) return [];
  return message.blocks.flatMap((block) =>
    block.type === 'activity' && block.progress && sent.has(block.progress.id) && block.text.trim()
      ? [block.text]
      : [],
  );
}

/**
 * The latest rest of a running reply's agent: while it lasts, when it ends by itself (`until`, in
 * milliseconds since 1970 on the clock of the computer that runs the reply) and what the agent said
 * it will do then. A chat held without its replies' work knows by it that its agent rests. The
 * revision tells the later of two copies, since nothing else of a reply moves while it rests.
 */
export const restingSchema = z.object({
  revision: z.number().int().nonnegative().max(Number.MAX_SAFE_INTEGER),
  until: z.number().int().nonnegative().max(Number.MAX_SAFE_INTEGER).optional(),
  upNext: z.string().optional(),
});
export type Resting = z.infer<typeof restingSchema>;
/** What a call says of the rests of the reply's own agent: one that began, or that ended. */
export function restOf(tool: ToolActivity): Resting | undefined {
  if (!isRest(tool) || tool.parentId) return undefined;
  // Rests follow each other, so when each began in its reply orders their beginnings and ends.
  const revision = 2 * (tool.startMs ?? 0);
  return tool.status === 'running' && tool.until != null
    ? { revision, until: tool.until, ...(tool.detail ? { upNext: tool.detail } : {}) }
    : { revision: revision + 1 };
}
export const latestResting = (left?: Resting, right?: Resting): Resting | undefined =>
  (left?.revision ?? -1) >= (right?.revision ?? -1) ? left : right;
/** The rest a reply takes now. */
export function restsNow(
  message: Pick<Message, 'status' | 'resting'>,
): (Resting & { until: number }) | undefined {
  const { resting } = message;
  return message.status === 'running' && resting?.until != null
    ? { ...resting, until: resting.until }
    : undefined;
}

const time = (date: Date) => date.toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' });
/**
 * A time as a reader needs it beside `from`: its hour on the same day, with its weekday within the
 * week either way, and with its date further off.
 */
export function timeBeside(at: number, from: number): string {
  const date = new Date(at);
  if (date.toDateString() === new Date(from).toDateString()) return time(date);
  const day =
    Math.abs(at - from) < 6 * 86_400_000
      ? date.toLocaleDateString([], { weekday: 'long' })
      : date.toLocaleDateString([], { month: 'short', day: 'numeric' });
  return `${day} ${time(date)}`;
}
/** What a resting reply says it does; a rest past its end is about to be over. */
export const restingLabel = (resting: { until: number }, now: number) =>
  resting.until > now ? `Resting until ${timeBeside(resting.until, now)}` : 'Resting';

/** Whether a chat's next reply, or a reply, runs in Persistent mode. */
export const persists = (settings: Pick<ChatSettings, 'persistent'> | undefined) =>
  settings?.persistent === true;

type Chat = Pick<Conversation, 'id' | 'settings' | 'messages' | 'rewind'>;
/**
 * Copies of one conversation, each with the Persistent mode any of them names, for its next reply
 * and for the replies it has. Turned off it reads false, never absent, and a reply keeps the
 * settings it ran with, so a copy without it came through a relay or an app that does not know of
 * the mode: it neither counts as edited, which would make a conflict copy of the chat, nor takes
 * the mode from the others.
 */
export function samePersistence<C extends Chat>(copies: (C | undefined)[]): (C | undefined)[] {
  const known = new Map<string, boolean>();
  const named = (id: string, settings?: ChatSettings) => {
    if (settings?.persistent !== undefined && !known.has(id)) known.set(id, settings.persistent);
  };
  for (const copy of copies) {
    if (!copy) continue;
    named(copy.id, copy.settings);
    for (const message of copy.messages) named(message.id, message.settings);
    for (const message of copy.rewind?.removed ?? []) named(message.id, message.settings);
  }
  if (!known.size) return copies;
  const filled = <T extends { id: string; settings?: ChatSettings }>(item: T): T => {
    const persistent = item.settings?.persistent === undefined ? known.get(item.id) : undefined;
    return persistent === undefined || !item.settings
      ? item
      : { ...item, settings: { ...item.settings, persistent } };
  };
  const all = (messages: Message[]) => {
    const next = messages.map(filled);
    return next.every((message, index) => message === messages[index]) ? messages : next;
  };
  return copies.map((copy) => {
    if (!copy) return copy;
    const messages = all(copy.messages);
    const removed = copy.rewind && all(copy.rewind.removed);
    return filled({
      ...copy,
      messages,
      ...(removed ? { rewind: { ...copy.rewind!, removed } } : {}),
    });
  });
}
