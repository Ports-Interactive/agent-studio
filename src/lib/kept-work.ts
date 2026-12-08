/**
 * The work of replies that this computer's files keep while the window holds its chats light.
 *
 * Almost all of a workspace is the record of each reply's work, in chats nobody has open: 851 of
 * 878 MB on 2026-12-07, which the desktop window held several times over, as its state, as the
 * copies it saves and syncs from and as its sync baseline (docs/PERFORMANCE.md). The app keeps
 * every conversation whole in a file of its own (src-tauri/src/chat_files.rs), so the window
 * reads them light (src-tauri/src/light.rs) and holds whole only the ones it shows and those at
 * work. A message is *kept* while the window holds it without the work its file has: a save names
 * the kept messages of each conversation it sends, and the app puts their work back; a sync reads
 * them whole from the files; and a chat shown again gets its work from there (`attach`), and
 * leaves it there once it is saved and nobody looks (`release`).
 *
 * The live conversations are the page's deep `$state`. They are read here without making them
 * reactive (src/lib/detached.ts), and written through their proxies only where a message changes.
 */
import { mergeActivityBlocks } from './activity';
import { detached, liveField } from './detached';
import { messageSchema, type ContentBlock, type Conversation, type Message } from './domain';
import { isLightMessage, messagesById, sameMarkdown } from './light-chats';

const messageFields = Object.keys(messageSchema.shape);

/**
 * A message with the work another copy of it holds: that copy's blocks when it has none of its own
 * and the same text, and otherwise both merged as two copies of a reply merge. Its fields are in
 * the schema's order, as a validated copy has them, which comparisons of copies rely on.
 */
export function withWork(message: Message, source: Message): Message {
  const same = sameMarkdown(message, source);
  const blocks = isLightMessage(message)
    ? same
      ? source.blocks
      : mergeActivityBlocks(message.blocks, source.blocks)
    : same
      ? mergeActivityBlocks(source.blocks, message.blocks)
      : mergeActivityBlocks(message.blocks, source.blocks);
  const merged: Record<string, unknown> = {
    ...message,
    blocks,
    fileChanges: message.fileChanges ?? source.fileChanges,
  };
  const ordered: Record<string, unknown> = {};
  for (const name of messageFields) if (merged[name] !== undefined) ordered[name] = merged[name];
  for (const name of Object.keys(merged))
    if (!(name in ordered) && merged[name] !== undefined) ordered[name] = merged[name];
  return ordered as Message;
}

/**
 * A copy of a conversation with the work `saved` holds for the messages `kept` names, those a
 * rewind removed included. A message `saved` lacks stays as it is.
 */
export function withSavedWork(
  copy: Conversation,
  kept: Iterable<string>,
  saved: Conversation | undefined,
): Conversation {
  const named = new Set(kept);
  if (!saved || !named.size) return copy;
  const found = messagesById([saved]);
  const restore = (message: Message) => {
    const source = named.has(message.id) ? found.get(message.id) : undefined;
    return source ? withWork(message, source) : message;
  };
  return {
    ...copy,
    messages: copy.messages.map(restore),
    ...(copy.rewind
      ? { rewind: { ...copy.rewind, removed: copy.rewind.removed.map(restore) } }
      : {}),
  };
}

/** The items of a live list, read without making them reactive. */
function items(owner: unknown, key: string): object[] {
  const list = owner && typeof owner === 'object' ? liveField(owner, key) : undefined;
  if (!Array.isArray(list)) return [];
  const length = liveField(list, 'length') as number;
  const found: object[] = [];
  for (let index = 0; index < length; index++) found.push(liveField(list, index) as object);
  return found;
}
const light = (block: object) => liveField(block, 'type') === 'markdown';
/** Whether a live message holds work of its reply. */
const holdsWork = (message: object) =>
  !!liveField(message, 'fileChanges') || items(message, 'blocks').some((block) => !light(block));

export type KeptWork = ReturnType<typeof createKeptWork>;

export function createKeptWork() {
  // The messages the window holds without the work their conversation's file has.
  const kept = new Set<string>();

  /** Each live message of a conversation with the list that holds it, a rewind's included. */
  function* messages(conversation: Conversation) {
    const lists: [() => Message[] | undefined, object[]][] = [
      [() => conversation.messages, items(conversation, 'messages')],
      [() => conversation.rewind?.removed, items(liveField(conversation, 'rewind'), 'removed')],
    ];
    for (const [list, raw] of lists)
      for (let index = 0; index < raw.length; index++)
        yield {
          raw: raw[index],
          id: liveField(raw[index], 'id') as string,
          // Through the page's state, for a message that changes.
          live: () => list()![index],
        };
  }

  return {
    /** Whether the files keep this message's work. */
    has: (messageId: string) => kept.has(messageId),
    /** The app left these messages' work in the files as the window read them. */
    add(messageIds: Iterable<string>) {
      for (const id of messageIds) kept.add(id);
    },
    /** Another workspace took this one's place. */
    clear() {
      kept.clear();
    },
    /** Whether the files keep work of this conversation that the window does not hold. */
    keeps(conversation: Conversation): boolean {
      for (const message of messages(conversation)) if (kept.has(message.id)) return true;
      return false;
    },
    /**
     * The conversation arrived, as a sync merged it or as the window itself held it: a message
     * that came with its work is held whole from here on, and one that came without stays as
     * it was, its work in the file if it was kept.
     */
    received(conversation: Conversation) {
      for (const message of messages(conversation))
        if (kept.has(message.id) && holdsWork(message.raw)) kept.delete(message.id);
    },
    /**
     * Gives the conversation the work `saved`, its file's copy, holds for its kept messages.
     * Returns whether any message changed.
     */
    attach(conversation: Conversation, saved: Conversation): boolean {
      const found = messagesById([saved]);
      let changed = false;
      for (const message of messages(conversation)) {
        if (!kept.delete(message.id)) continue;
        const source = found.get(message.id);
        if (!source) continue;
        const own = detached(message.raw) as Message;
        const whole = withWork(own, source);
        const live = message.live();
        live.blocks = whole.blocks;
        if (whole.fileChanges && !own.fileChanges) live.fileChanges = whole.fileChanges;
        changed = true;
      }
      return changed;
    },
    /**
     * Leaves the work of the conversation's replies to its file, which must hold the conversation
     * as it is here. A reply still running keeps its own. Returns whether any message changed.
     */
    release(conversation: Conversation): boolean {
      let changed = false;
      for (const message of messages(conversation)) {
        if (!holdsWork(message.raw) || liveField(message.raw, 'status') === 'running') continue;
        const text = items(message.raw, 'blocks').filter(light).map(detached) as ContentBlock[];
        const live = message.live();
        live.blocks = text;
        delete live.fileChanges;
        kept.add(message.id);
        changed = true;
      }
      return changed;
    },
    /** Whether a reply of the conversation still runs. */
    running(conversation: Conversation): boolean {
      for (const message of messages(conversation))
        if (liveField(message.raw, 'status') === 'running') return true;
      return false;
    },
  };
}
