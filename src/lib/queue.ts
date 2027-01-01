import { cutOffReply } from './cut-off.ts';
import type { ChatSettings, Conversation, Message, QueuedMessage, SkillReference } from './domain';
import type { Mention } from './mentions';
import { draftImage, type DraftImage, type StoredImage } from './images.ts';

export type { QueuedMessage } from './domain';

/**
 * Messages written while a reply is still running (requested 2026-12-06, after one queued from a
 * phone showed nowhere else and waited for the phone to wake). The workspace keeps them in its
 * optional synced `queuedMessages`, one list for every chat, so every device shows a chat's queue
 * and the computer that runs the chat sends its next message once the reply ends, whichever
 * device wrote it. When that reply stops or fails, the messages waiting for it are held: they no
 * longer go by themselves, and the device that queued each one takes it back into its composer
 * once the chat is open there.
 *
 * A message carries its chat's settings as its writer saw them, and when those were chosen: the chat
 * itself travels apart from the queue and can come later, and the message then ran with the account
 * or model from before. It goes with whichever were chosen later, its own or its chat's.
 *
 * As it is sent it becomes a message of its chat under the same id (`userMessage`), by which every device
 * can tell that it went, whatever it heard of that.
 */

/** A message on its way back to a composer, its images' bytes in memory, as a rewind returns it. */
export type ComposerMessage = {
  id: string;
  text: string;
  images: DraftImage[];
  skills?: SkillReference[];
  mentions?: Mention[];
  mentionConnectionId?: string;
};

/** The order every device stores and sends queued messages in: when they were queued, then id. */
const before = (a: QueuedMessage, b: QueuedMessage) =>
  a.at < b.at ? -1 : a.at > b.at ? 1 : a.id < b.id ? -1 : a.id > b.id ? 1 : 0;
const stored = (messages: QueuedMessage[]) => messages.sort(before);

/** Each chat's queued messages, oldest first, so a chat looks its own up at once. */
export function queuesByChat(messages: readonly QueuedMessage[] = []) {
  const queues: Record<string, QueuedMessage[]> = {};
  for (const message of [...messages].sort(before))
    (queues[message.conversationId] ??= []).push(message);
  return queues;
}

/**
 * Adds a message to its chat's queue. Its time follows the chat's last queued message, so two
 * written within one millisecond keep the order they were written in.
 */
export function enqueueMessage(
  queue: readonly QueuedMessage[] | undefined,
  message: {
    conversationId: string;
    text: string;
    images: StoredImage[];
    skills?: SkillReference[];
    mentions?: Mention[];
    mentionConnectionId?: string;
    /** Its chat's, as its writer sees them. */
    settings?: ChatSettings;
    chosenAt?: string;
    from: string;
  },
  now = new Date(),
): { queue: QueuedMessage[]; error?: string } {
  const list = [...(queue ?? [])];
  const text = message.text.trim();
  if (!text && !message.images.length) return { queue: list, error: 'Enter a message first.' };
  const last = list
    .filter((m) => m.conversationId === message.conversationId)
    .reduce((latest, m) => Math.max(latest, Date.parse(m.at)), -Infinity);
  const at = new Date(Math.max(now.getTime(), last + 1)).toISOString();
  const mentions = message.mentions?.length ? message.mentions.map((m) => ({ ...m })) : undefined;
  // References alone: the bytes stay in the image stores.
  const images = message.images.map(({ id, name, mediaType, hash, bytes }) => ({
    id,
    name,
    mediaType,
    hash,
    bytes,
  }));
  list.push({
    id: crypto.randomUUID(),
    conversationId: message.conversationId,
    text,
    ...(images.length ? { images } : {}),
    ...(message.skills?.length ? { skills: message.skills.map((skill) => ({ ...skill })) } : {}),
    ...(mentions ? { mentions } : {}),
    ...(mentions && message.mentionConnectionId
      ? { mentionConnectionId: message.mentionConnectionId }
      : {}),
    ...(message.settings ? { settings: { ...message.settings } } : {}),
    ...(message.chosenAt ? { chosenAt: message.chosenAt } : {}),
    from: message.from,
    at,
  });
  return { queue: stored(list) };
}

/** The list without these messages, as they are sent or taken back. */
export const withoutQueued = (
  queue: readonly QueuedMessage[] | undefined,
  ids: Iterable<string>,
): QueuedMessage[] => {
  const gone = new Set(ids);
  return stored((queue ?? []).filter((m) => !gone.has(m.id)));
};

/** The list without a chat's messages, as when the chat is deleted. */
export const withoutChat = (
  queue: readonly QueuedMessage[] | undefined,
  conversationId: string,
): QueuedMessage[] => stored((queue ?? []).filter((m) => m.conversationId !== conversationId));

/** The list with these messages held: they wait for someone to take them back. */
export const holdQueued = (
  queue: readonly QueuedMessage[] | undefined,
  ids: Iterable<string>,
): QueuedMessage[] => {
  const held = new Set(ids);
  return stored(
    (queue ?? []).map((m) => (held.has(m.id) && !m.held ? { ...m, held: true as const } : m)),
  );
};

/**
 * A queue as an app sent it whose messages have the settings they are `known` to carry: one that does
 * not know of those leaves them out, and they never change.
 */
export function withSettings(queue?: QueuedMessage[], known: readonly QueuedMessage[] = []) {
  const carried = new Map(known.map((m) => [m.id, m]));
  return queue?.map((message) => {
    const own = message.settings ? undefined : carried.get(message.id);
    return own?.settings
      ? { ...message, settings: own.settings, ...(own.chosenAt ? { chosenAt: own.chosenAt } : {}) }
      : message;
  });
}

/** When a choice of a chat's settings is made now: after all it is `known` to follow. */
export const choiceTime = (known: readonly (string | undefined)[], now = new Date()) =>
  new Date(
    Math.max(now.getTime(), ...known.map((at) => (at ? Date.parse(at) + 1 : 0))),
  ).toISOString();

/** The settings a queued message goes with: those its writer saw, or its chat's if chosen later. */
export const goesWith = (
  message: Pick<QueuedMessage, 'settings' | 'chosenAt'>,
  conversation: Pick<Conversation, 'settings' | 'chosenAt'>,
) =>
  message.settings && (message.chosenAt ?? '') >= (conversation.chosenAt ?? '')
    ? (message.settings as ChatSettings)
    : conversation.settings;

/** Whether a queued message's mentions may go with the chat's account. */
export const mentionsFit = (message: QueuedMessage, connectionId?: string) =>
  !message.mentions?.length || message.mentionConnectionId === connectionId;

/**
 * What a chat's queue does now, from its oldest message still waiting: `send` it, as the reply it
 * waited for completed; `hold` every waiting message, as that reply stopped or failed; or `wait`,
 * while a reply runs (`running`), one a stop cut off has yet to go on, or nothing waits. A message whose mentions were chosen for
 * another account is held by itself, and the next one goes.
 */
export function queueStep(
  conversation: Conversation,
  waiting: readonly QueuedMessage[],
  running: boolean,
): { kind: 'send'; message: QueuedMessage } | { kind: 'hold'; ids: string[] } | { kind: 'wait' } {
  const open = waiting.filter((m) => !m.held);
  if (!open.length || running) return { kind: 'wait' };
  if (cutOffReply(conversation)) return { kind: 'wait' };
  const last = conversation.messages.at(-1);
  if (last?.role !== 'assistant' || last.status !== 'complete')
    return { kind: 'hold', ids: open.map((m) => m.id) };
  const misfit = open.filter((m) => !mentionsFit(m, goesWith(m, conversation).connectionId));
  if (misfit.length) return { kind: 'hold', ids: misfit.map((m) => m.id) };
  return { kind: 'send', message: open[0] };
}

/**
 * Whether a chat holds this message, also among what a rewind took out of it that can still be undone: a
 * queued one that it holds was sent.
 */
export const holdsMessage = (conversation: Conversation, id: string) =>
  conversation.messages.some((message) => message.id === id) ||
  !!conversation.rewind?.removed.some((message) => message.id === id);

const sameMessage = (a: QueuedMessage | undefined, b: QueuedMessage | undefined) =>
  a === b ||
  (!!a &&
    !!b &&
    a.id === b.id &&
    a.conversationId === b.conversationId &&
    a.at === b.at &&
    a.about?.id === b.about?.id &&
    !!a.held === !!b.held);
/** Whether two lists hold the same queued messages, whatever their order. */
export function sameQueued(a: readonly QueuedMessage[] = [], b: readonly QueuedMessage[] = []) {
  if (a.length !== b.length) return false;
  const other = new Map(b.map((m) => [m.id, m]));
  return a.every((message) => sameMessage(message, other.get(message.id)));
}

/**
 * Keeps each side's changes since the shared base: messages either side queued, and those either
 * side sent or took back, which stay gone whatever the other did to them meanwhile. A message
 * either side held stays held, and one either side knows to be about a sub-agent stays about
 * that, which a page from before drops. A side without the list predates queued messages (an older relay
 * or app drops them), so its absence removes nothing. A message that one side brings and that was
 * `sent` before comes from a device that heard nothing of it, and goes.
 */
export function mergeQueued(
  base: readonly QueuedMessage[] | undefined,
  local: QueuedMessage[] | undefined,
  remote: QueuedMessage[] | undefined,
  sent: (message: QueuedMessage) => boolean = () => false,
): QueuedMessage[] | undefined {
  const known = new Set((base ?? []).map((m) => m.id));
  const went = (message: QueuedMessage) => !known.has(message.id) && sent(message);
  if (!remote || !local) {
    const list = local ?? remote;
    return list?.some(went) ? list.filter((message) => !went(message)) : list;
  }
  const ours = new Map(local.map((m) => [m.id, m]));
  const theirs = new Map(remote.map((m) => [m.id, m]));
  const merged: QueuedMessage[] = [];
  for (const id of new Set([...ours.keys(), ...theirs.keys()])) {
    const left = ours.get(id);
    const right = theirs.get(id);
    // Gone from a side that had it: sent there, or taken back.
    if ((!left || !right) && known.has(id)) continue;
    const message = left ?? right!;
    if (went(message)) continue;
    const held = left?.held || right?.held;
    const about = message.about ?? right?.about;
    const same = !held && about === message.about;
    merged.push(
      same ? message : { ...message, ...(held ? { held } : {}), ...(about ? { about } : {}) },
    );
  }
  return stored(merged);
}

/**
 * A queued message on its way back to a composer: its images read back into memory by `read`,
 * those that cannot be read left out and counted, and its mentions with the account they were
 * chosen for.
 */
export async function composerMessage(
  message: QueuedMessage,
  read: (hash: string) => Promise<Blob>,
): Promise<{ message: ComposerMessage; unread: number }> {
  const attempts = await Promise.all(
    (message.images ?? []).map((image) => draftImage(image, read).catch(() => undefined)),
  );
  const images = attempts.filter((image): image is DraftImage => !!image);
  return {
    message: {
      id: message.id,
      text: message.text,
      images,
      ...(message.skills?.length ? { skills: message.skills.map((skill) => ({ ...skill })) } : {}),
      ...(message.mentions?.length
        ? {
            mentions: message.mentions.map((mention) => ({ ...mention })),
            ...(message.mentionConnectionId
              ? { mentionConnectionId: message.mentionConnectionId }
              : {}),
          }
        : {}),
    },
    unread: attempts.length - images.length,
  };
}

/** Return messages to the composer, oldest first and ahead of the current draft. */
export function restoreToDraft(
  messages: readonly Pick<ComposerMessage, 'text' | 'images'>[],
  draft: string,
  images: DraftImage[],
): { draft: string; images: DraftImage[] } {
  const texts = messages.map((message) => message.text.trim()).filter(Boolean);
  const merged = [...texts, draft.trim()].filter(Boolean).join('\n\n');
  return { draft: merged, images: [...messages.flatMap((message) => message.images), ...images] };
}

/**
 * The running Claude reply whose next queued message may go now, with the idle stretch it waits
 * in. Its turn ended while background work it waits for continues, so the CLI is idle: it hands
 * its process to the next reply, which answers at once and goes on waiting for that work. Only
 * the same account and launch settings keep that process, so other settings wait for the reply
 * as before, as does a message the reply refused during this stretch. What this window heard
 * from the reply's own events (`heard`, null once a turn started) comes before the saved field,
 * which a synced copy can hold late, or lack on an older relay.
 */
export function takeOverTarget(
  conversation: Conversation,
  refused: Readonly<Record<string, number>> = {},
  heard: Readonly<Record<string, number | null>> = {},
): { reply: Message; wait: number } | undefined {
  const reply = conversation.messages.at(-1);
  if (
    reply?.role !== 'assistant' ||
    reply.status !== 'running' ||
    !reply.runId ||
    reply.compact ||
    reply.settings?.provider !== 'claude' ||
    !sameProcess(reply.settings, conversation.settings)
  )
    return;
  const known = heard[reply.runId];
  const wait = known === undefined ? reply.backgroundWait : known;
  if (!wait || refused[reply.runId] === wait) return;
  return { reply, wait };
}

/**
 * Whether a Claude reply with `next` settings keeps the process of one with `previous` ones.
 * The model and thinking budget change in the running process; the rest needs a new one.
 */
export function sameProcess(previous: ChatSettings, next: ChatSettings): boolean {
  return (
    previous.provider === next.provider &&
    previous.connectionId === next.connectionId &&
    previous.reasoning === next.reasoning &&
    !!previous.planMode === !!next.planMode &&
    previous.fastMode === next.fastMode &&
    (previous.fallbackModel ?? '') === (next.fallbackModel ?? '') &&
    (previous.outputSchema ?? '') === (next.outputSchema ?? '') &&
    previous.autoCompactTokens === next.autoCompactTokens
  );
}

export function queuedPreview(
  message: Pick<QueuedMessage, 'text' | 'images'>,
  limit = 120,
): string {
  const text = message.text.replace(/\s+/g, ' ').trim();
  const label = text.length > limit ? `${text.slice(0, limit - 1)}…` : text;
  const count = message.images?.length ?? 0;
  const images = count ? ` (${count} image${count === 1 ? '' : 's'})` : '';
  return `${label || 'Image message'}${images}`;
}
