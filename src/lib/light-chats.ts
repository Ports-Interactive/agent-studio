import { messageSchema, type ContentBlock, type Conversation, type Message } from './domain.ts';
import { mergeActivityBlocks } from './activity.ts';
import { latestMemoryUse } from './memory-use.ts';

/**
 * Light chats for the Viewer (docs/decisions/the-phone-is-only-a-viewer.md). Almost all of a
 * workspace is the record of each reply's work: its tool calls, reasoning and file diffs (57 of 59
 * MB on 2026-10-09), and what it recorded of the memories it knew, with the lines of those a
 * command wrote (`memory`). A light message leaves those out and keeps everything else, including
 * its text (the markdown blocks), so a phone can list, search and sync every chat while holding
 * only the one it shows in full. A recorded reply never loses that work once it has it, which is
 * what lets the relay put it back into a light upload (`restoreChat`) instead of storing the upload
 * as it came.
 *
 * `pages` also leaves out the source of the pages a reply showed (`artifacts`), which the Viewer
 * reads with the chat it shows, as it reads the rest of the work: on 2026-12-09 two such pages,
 * their pictures inline, were 20 of the 49 MB the Viewer held, which made iOS close it as it
 * started. The desktop window holds its chats light without it, since its app restores only the
 * calls and diffs from its files (src-tauri/core/src/light.rs).
 */
const heavy = (block: ContentBlock) => block.type !== 'markdown';
const text = (blocks: ContentBlock[]) =>
  blocks.flatMap((block) => (block.type === 'markdown' ? [block.text] : []));
const sameText = (a: ContentBlock[], b: ContentBlock[]) => {
  const left = text(a),
    right = text(b);
  return left.length === right.length && left.every((value, index) => value === right[index]);
};

/** Whether two copies of a message hold the same text. */
export const sameMarkdown = (a: Message, b: Message) => sameText(a.blocks, b.blocks);

/**
 * A cheap fingerprint of a message's recorded work: recorded calls and reasoning change only with
 * a higher revision, so a copy with the same one shows the same work.
 */
export function workSignature(message: Message): string {
  let revisions = 0;
  for (const block of message.blocks)
    revisions +=
      block.type === 'markdown'
        ? block.text.length
        : block.type === 'reasoning'
          ? block.revision + 1
          : (block.tool?.revision ?? 0) + (block.progress?.revision ?? 0) + 1;
  let pages = 0;
  for (const artifact of message.artifacts ?? []) pages += artifact.revision + 1;
  const beside = (message.fileChanges?.revision ?? 0) + (message.memory?.revision ?? 0);
  return `${message.blocks.length}:${revisions}:${beside}:${pages}`;
}

/**
 * Whether a message holds none of a reply's recorded work, nor its pages' source with `pages`.
 * Only `true` counts, so these never take an array's index for it when handed to `every` or `map`.
 */
export const isLightMessage = (message: Message, pages = false) =>
  !message.fileChanges &&
  !message.memory &&
  !(pages === true && message.artifacts) &&
  !message.blocks.some(heavy);

export function lightMessage(message: Message, pages = false): Message {
  if (isLightMessage(message, pages)) return message;
  const blocks = message.blocks.filter((block) => !heavy(block));
  if (pages === true) {
    const { fileChanges, memory, artifacts, ...rest } = message;
    return { ...rest, blocks };
  }
  const { fileChanges, memory, ...rest } = message;
  return { ...rest, blocks };
}

/**
 * The conversation with its messages light, those removed by a rewind included. `keep` names the
 * messages to leave whole, such as a fork's, which nothing else holds yet. Returns the conversation
 * itself when nothing in it was heavy.
 */
export function lightChat(
  conversation: Conversation,
  keep?: (message: Message) => boolean,
  pages = false,
): Conversation {
  const light = (message: Message) => (keep?.(message) ? message : lightMessage(message, pages));
  const messages = conversation.messages.map(light);
  const removed = conversation.rewind?.removed.map(light);
  const changed =
    messages.some((message, index) => message !== conversation.messages[index]) ||
    !!removed?.some((message, index) => message !== conversation.rewind!.removed[index]);
  if (!changed) return conversation;
  return {
    ...conversation,
    messages,
    ...(conversation.rewind ? { rewind: { ...conversation.rewind, removed: removed! } } : {}),
  };
}

/**
 * The message with the recorded work another copy of it holds, where it has none of its own: the
 * same blocks when its text is that copy's, and otherwise its own text with that copy's calls and
 * reasoning added, as two copies of a reply merge (`mergeActivityBlocks`). File changes, what it
 * knew and the source of its pages come back whenever the message has none, and so do the groups of tables,
 * documents, videos and audio it showed (`extraSentFiles`, `laterSentFiles`) and the messages it
 * sent the user while it went on (`interim`), which an earlier release leaves out of its uploads.
 * Returns the message itself when there is nothing to add. The relay's copy may name its work
 * (src/lib/pieces.ts), which comes back as it is named, and through `whole` where it is merged.
 */
export function restoreMessage(
  message: Message,
  source: Message | undefined,
  whole = (held: Message) => held,
): Message {
  if (!source || source.id !== message.id || source === message) return message;
  const blocks =
    message.blocks.some(heavy) || !source.blocks.some(heavy)
      ? message.blocks
      : sameText(message.blocks, source.blocks)
        ? source.blocks
        : mergeActivityBlocks(message.blocks, whole(source).blocks);
  const fileChanges = message.fileChanges ?? source.fileChanges;
  const memory = latestMemoryUse(message.memory, source.memory);
  const artifacts = message.artifacts ?? source.artifacts;
  // A release before tables, documents and videos drops the field holding the groups that show
  // them, and a release before audio the one holding those, which no later release leaves out
  // once a reply has it.
  const extraSentFiles = message.extraSentFiles ?? source.extraSentFiles;
  const laterSentFiles = message.laterSentFiles ?? source.laterSentFiles;
  const interim = message.interim ?? source.interim;
  const rerouted = message.rerouted ?? source.rerouted;
  const goal = message.goal ?? source.goal;
  if (
    blocks === message.blocks &&
    fileChanges === message.fileChanges &&
    memory === message.memory &&
    artifacts === message.artifacts &&
    extraSentFiles === message.extraSentFiles &&
    laterSentFiles === message.laterSentFiles &&
    interim === message.interim &&
    rerouted === message.rerouted &&
    goal === message.goal
  )
    return message;
  return inSavedOrder({
    ...message,
    blocks,
    ...(fileChanges ? { fileChanges } : {}),
    ...(memory ? { memory } : {}),
    ...(artifacts ? { artifacts } : {}),
    ...(extraSentFiles ? { extraSentFiles } : {}),
    ...(laterSentFiles ? { laterSentFiles } : {}),
    ...(interim ? { interim } : {}),
    ...(rerouted ? { rerouted } : {}),
    ...(goal ? { goal } : {}),
  });
}

const messageFields = Object.keys(messageSchema.shape);
/**
 * The message with its fields in the order a saved message holds them, the schema's: one whose
 * fields came back, as a light upload's do, then reads as the message it was, and moves nothing
 * where it is compared as text. Fields put back at the end made the relay take each such upload
 * of a reply that showed a page for a change.
 */
function inSavedOrder(message: Message): Message {
  const fields = message as Record<string, unknown>;
  const ordered: Record<string, unknown> = {};
  for (const key of messageFields) if (fields[key] !== undefined) ordered[key] = fields[key];
  for (const key of Object.keys(fields))
    if (!(key in ordered) && fields[key] !== undefined) ordered[key] = fields[key];
  return ordered as Message;
}

/**
 * The conversation with each message's recorded work restored from `find`, which names another copy
 * of a message by its id, the messages a rewind removed included. Returns the conversation itself
 * when nothing was restored.
 */
export function restoreChat(
  conversation: Conversation,
  find: (id: string) => Message | undefined,
  whole?: (held: Message) => Message,
): Conversation {
  const restore = (message: Message) => restoreMessage(message, find(message.id), whole);
  const messages = conversation.messages.map(restore);
  const removed = conversation.rewind?.removed.map(restore);
  const changed =
    messages.some((message, index) => message !== conversation.messages[index]) ||
    !!removed?.some((message, index) => message !== conversation.rewind!.removed[index]);
  if (!changed) return conversation;
  return {
    ...conversation,
    messages,
    ...(conversation.rewind ? { rewind: { ...conversation.rewind, removed: removed! } } : {}),
  };
}

/**
 * The ids of the messages holding recorded work, those a rewind removed included, and with `pages`
 * those holding the source of their pages.
 */
export function workIds(conversation: Conversation, pages = false): Set<string> {
  const ids = new Set<string>();
  for (const message of [...conversation.messages, ...(conversation.rewind?.removed ?? [])])
    if (!isLightMessage(message, pages)) ids.add(message.id);
  return ids;
}
/** Whether any message of the conversation holds recorded work, or with `pages` a page's source. */
export const holdsWork = (conversation: Conversation, pages = false) =>
  workIds(conversation, pages).size > 0;

/** The ids of every message of these conversations, those a rewind removed included. */
export function messageIds(conversations: Iterable<Conversation>): Set<string> {
  const ids = new Set<string>();
  for (const conversation of conversations) {
    for (const message of conversation.messages) ids.add(message.id);
    for (const message of conversation.rewind?.removed ?? []) ids.add(message.id);
  }
  return ids;
}

/** Every message of these conversations by id, those a rewind removed included. */
export function messagesById(conversations: Iterable<Conversation>): Map<string, Message> {
  const found = new Map<string, Message>();
  for (const conversation of conversations)
    for (const message of [...conversation.messages, ...(conversation.rewind?.removed ?? [])])
      if (!found.has(message.id)) found.set(message.id, message);
  return found;
}
