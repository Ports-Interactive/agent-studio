/**
 * The changes this window asks this computer's app to make to its chats.
 *
 * The app keeps the chats and is the only one that saves them (src-tauri/core/src/chats.rs,
 * docs/decisions/one-core.md): the window reads them, shows them and asks for each change. Of a
 * conversation the app took a change of from this window before, the window sends what changed
 * since that copy (`changeSince`): its fields beside its messages when they changed (`head`), the
 * order of its messages when messages came, went or moved (`messages`), and the messages that
 * changed or came (`put`). The app applies that to the chat as it saved it, so a message the window
 * did not name stays as the app holds it, whoever changed it there. A conversation without such a
 * copy goes whole. Messages the window holds light are named in `kept`, and the app gives them the
 * work its files keep (src/lib/kept-work.ts).
 *
 * Copies share every message that did not change with the copy before them
 * (src/lib/chat-snapshots.ts), so most messages are told apart from the earlier copy's at once, and
 * a running reply in a long chat sends its own message rather than the chat. A reply the app records
 * in its chat itself as it runs (src-tauri/core/src/reply_record.rs, docs/decisions/one-core.md) is
 * not sent at all once the app holds it: the window shows what the reply reports, and the app saves
 * it.
 */
import { chatParts, joinBytes, jsonWith, messageList, type JsonPart } from './chat-bytes';
import type { Conversation, Message } from './domain';
import { jsonEqual } from './json-equal';
import { partBudget, writtenOnce } from './saved-parts';

/** A change of one conversation, as the window asks for it. */
export type ChatChange = {
  id: string;
  /** All of it, as the window holds it. */
  whole?: Conversation;
  /** Its fields beside its messages, which take the place of those saved; `messages` is empty. */
  head?: Conversation;
  /** The ids of its messages in order, when messages came, went or moved. */
  messages?: string[];
  /** The messages that changed or came. */
  put?: Message[];
  /** The messages it sends light, whose work the app's files keep. */
  kept?: string[];
};

/** A conversation's fields beside its messages. */
const headOf = (conversation: Conversation): Conversation => ({ ...conversation, messages: [] });

/**
 * What changed in a copy of a conversation since `base`, the copy the app last took a change of:
 * `undefined` when nothing did. `kept` names the copy's messages whose work the files keep, and
 * `recorded` the replies the app records as they run, which go as the app holds them once `base`
 * holds them too.
 */
export function changeSince(
  copy: Conversation,
  base: Conversation,
  kept: Iterable<string>,
  recorded?: ReadonlySet<string>,
): ChatChange | undefined {
  const before = new Map<string, Message>();
  for (const message of base.messages) before.set(message.id, message);
  const put = copy.messages.filter((message) => {
    const earlier = before.get(message.id);
    if (earlier && recorded?.has(message.id)) return false;
    return earlier !== message && !(earlier && jsonEqual(earlier, message));
  });
  const moved =
    copy.messages.length !== base.messages.length ||
    copy.messages.some((message, index) => message.id !== base.messages[index].id);
  const head = headOf(copy);
  const headChanged = !jsonEqual(head, headOf(base));
  if (!put.length && !moved && !headChanged) return undefined;
  // The messages it carries: those it puts, and those a rewind removed where it sends the head.
  const carried = new Set(put.map((message) => message.id));
  if (headChanged) for (const message of copy.rewind?.removed ?? []) carried.add(message.id);
  const light = [...kept].filter((id) => carried.has(id));
  return {
    id: copy.id,
    ...(headChanged ? { head } : {}),
    ...(moved ? { messages: copy.messages.map((message) => message.id) } : {}),
    ...(put.length ? { put } : {}),
    ...(light.length ? { kept: light } : {}),
  };
}

const encoder = new TextEncoder();

/**
 * A change's JSON, as parts to join into a body. `keep` writes its messages from the bytes their
 * parts keep (src/lib/chat-bytes.ts), which suits copies that share their unchanged parts from one
 * change to the next; otherwise they are written now, as suits a change of every conversation.
 */
function changeParts(change: ChatChange, keep: boolean): JsonPart[] {
  const fields: [string, JsonPart[]][] = [];
  if (change.whole)
    fields.push(['whole', keep ? chatParts(change.whole) : writtenOnce(change.whole)]);
  if (change.put)
    fields.push(['put', keep ? messageList(change.put) : [JSON.stringify(change.put)]]);
  return jsonWith(change, fields);
}

/** Some changes to send in one call: the changes, the parts of their JSON list, and its bytes. */
export type ChangeChunk = { changes: ChatChange[]; list: JsonPart[]; bytes: number };

/**
 * The changes in lists of about `budget` bytes of JSON, in order, each written as it is asked for.
 * Nothing is a limit: a change larger than the budget goes in a list of its own.
 */
export function* changeChunks(
  changes: Iterable<ChatChange>,
  { keep = false, budget = partBudget }: { keep?: boolean; budget?: number } = {},
): Generator<ChangeChunk> {
  let chunk: ChangeChunk = { changes: [], list: ['['], bytes: 0 };
  for (const change of changes) {
    const parts = changeParts(change, keep).map((part) =>
      typeof part === 'string' ? encoder.encode(part) : part,
    );
    let bytes = 0;
    for (const part of parts) bytes += part.length;
    if (chunk.changes.length && chunk.bytes + bytes > budget) {
      chunk.list.push(']');
      yield chunk;
      chunk = { changes: [], list: ['['], bytes: 0 };
    }
    if (chunk.changes.length) chunk.list.push(',');
    chunk.changes.push(change);
    for (const part of parts) chunk.list.push(part);
    chunk.bytes += bytes;
  }
  if (chunk.changes.length) {
    chunk.list.push(']');
    yield chunk;
  }
}

/**
 * The arguments of a call that sends changes ahead under the name `save`: the bytes of their JSON,
 * or plain values once Tauri carries calls as JSON, where bytes take four times their size.
 */
export const aheadChanges = (save: string, chunk: ChangeChunk, plain: boolean) =>
  plain
    ? { save, changes: chunk.changes }
    : joinBytes(jsonWith({ save }, [['changes', chunk.list]]));

/**
 * The arguments of the call that asks for the changes: the workspace beside its conversations,
 * the ids of them all in order, and the changes this call carries, after those sent ahead under
 * the name `staged`.
 */
export function askArguments(
  index: Record<string, unknown>,
  order: string[],
  chunk: ChangeChunk | undefined,
  {
    staged,
    plain,
    adopted,
    adoptedMeta,
  }: {
    staged?: string;
    plain: boolean;
    // The copies this window took from the app's sync since its last change, by the file each
    // was read from, and the settings, by the number of their reading
    // (src-tauri/core/src/relay_sync/window.rs).
    adopted?: { id: string; file: string | null }[];
    adoptedMeta?: number;
  },
) {
  const named = {
    ...(staged ? { staged } : {}),
    ...(adopted?.length ? { adopted } : {}),
    ...(adoptedMeta !== undefined ? { adoptedMeta } : {}),
  };
  return plain
    ? { index, order, changes: chunk?.changes ?? [], ...named }
    : joinBytes(jsonWith({ index, order, ...named }, [['changes', chunk?.list ?? ['[]']]]));
}
