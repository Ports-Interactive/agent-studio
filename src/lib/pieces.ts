/**
 * Chats whose work and pages are named instead of carried (docs/decisions/work-goes-over-once.md).
 *
 * Almost all of a chat is what its replies recorded as they worked and the pages they showed, and hardly
 * any of it changes once it is there. So the relay keeps each piece of it once, under the SHA-256 of its
 * JSON (relay/pieces.ts), and a chat names it. A change then costs what it is, not what its chat is.
 *
 * A name stands where its piece does: among the blocks of a message for a run of its work, among the edits
 * of its file changes for a run of those, and as the source of a page. What is not named is there itself,
 * as all of it is for an app or a relay from before pieces, so a chat can have both. Only the sync and the
 * relay know names: a chat that is shown or saved is whole, and no schema of one takes a name.
 */
import { z } from 'zod';
import type { ArtifactRecord } from './artifact-records.ts';
import { blockSchema, type ContentBlock, type Conversation, type Message } from './domain.ts';
import { fileChangesSchema, type FileChanges } from './file-changes.ts';
import { sharedChatSchema } from './sync.ts';

export const pieceHash = z.string().regex(/^[0-9a-f]{64}$/);
export const pieceSchema = z.strictObject({
  piece: pieceHash,
  // How many blocks or edits it stands for, and the bytes of its JSON.
  count: z.number().int().positive(),
  bytes: z.number().int().positive(),
});
export type Piece = z.infer<typeof pieceSchema>;
type Edit = FileChanges['edits'][number];
type Page = Omit<ArtifactRecord, 'source'> & { source: string | Piece };

/** A message that may name pieces. */
export type NamingMessage = Omit<Message, 'blocks' | 'fileChanges' | 'artifacts'> & {
  blocks: (ContentBlock | Piece)[];
  fileChanges?: Omit<FileChanges, 'edits'> & { edits: (Edit | Piece)[] };
  artifacts?: Page[];
};
/** A chat that may name pieces. A whole one is one that names none. */
export type NamingChat = Omit<Conversation, 'messages' | 'rewind'> & {
  messages: NamingMessage[];
  rewind?: Omit<NonNullable<Conversation['rewind']>, 'removed'> & { removed: NamingMessage[] };
};

export const isPiece = (value: unknown): value is Piece =>
  typeof value === 'object' && value !== null && typeof (value as Piece).piece === 'string';

/** Every message of a chat, those a rewind took out of it included. */
export const messagesOf = <M>(chat: { messages: M[]; rewind?: { removed: M[] } }): M[] =>
  chat.rewind ? [...chat.messages, ...chat.rewind.removed] : chat.messages;

/** What a piece holds, by where it is named. */
export const contents = {
  blocks: z.array(blockSchema),
  edits: fileChangesSchema.shape.edits,
  source: z.string(),
};
/** The names a message has, and where each stands. */
export function* placesIn(message: NamingMessage): Generator<[Piece, keyof typeof contents]> {
  for (const block of message.blocks) if (isPiece(block)) yield [block, 'blocks'];
  for (const edit of message.fileChanges?.edits ?? []) if (isPiece(edit)) yield [edit, 'edits'];
  for (const { source } of message.artifacts ?? []) if (isPiece(source)) yield [source, 'source'];
}
export function* namesIn(message: NamingMessage): Generator<Piece> {
  for (const [name] of placesIn(message)) yield name;
}
/** The names a chat has. One that two of its messages need comes twice. */
export function* namesOf(chat: NamingChat): Generator<Piece> {
  for (const message of messagesOf(chat)) yield* namesIn(message);
}

/** The chat with `change` made to each of its messages, and the chat itself where none changed. */
export function eachMessage(
  chat: NamingChat,
  change: (message: NamingMessage) => NamingMessage,
): NamingChat {
  const messages = chat.messages.map(change);
  const removed = chat.rewind?.removed.map(change);
  const same = (now: NamingMessage[] = [], was: NamingMessage[] = []) =>
    now.every((message, at) => message === was[at]);
  if (same(messages, chat.messages) && same(removed, chat.rewind?.removed)) return chat;
  return {
    ...chat,
    messages,
    ...(chat.rewind ? { rewind: { ...chat.rewind, removed: removed! } } : {}),
  };
}

/** Told when the relay lost a piece that a chat names, so the chat can't be made whole. */
export class MissingPiece extends Error {
  constructor({ title }: { title: string }) {
    super(
      `The relay has lost a part of “${title}”. It comes back once a computer that has all of the chat changes something in it.`,
    );
  }
}

/**
 * The message with what it names in it. `read` gives a piece by its hash. What it has not is left out, a page
 * with all that is said of it. The message itself where nothing in it is named.
 */
export function wholeMessage(message: NamingMessage, read: (hash: string) => unknown): Message {
  if (namesIn(message).next().done) return message as Message;
  const spliced = <T>(items: (T | Piece)[]): T[] =>
    items.flatMap((item) =>
      isPiece(item) ? ((read(item.piece) as T[] | undefined) ?? []) : [item],
    );
  const { fileChanges, artifacts } = message;
  const pages = artifacts?.flatMap((page) => {
    if (!isPiece(page.source)) return [page];
    const source = read(page.source.piece);
    return source === undefined ? [] : [{ ...page, source }];
  });
  return {
    ...message,
    blocks: spliced(message.blocks),
    ...(fileChanges ? { fileChanges: { ...fileChanges, edits: spliced(fileChanges.edits) } } : {}),
    ...(pages ? { artifacts: pages } : {}),
  } as Message;
}

/** The chat whole. Throws `MissingPiece` where `read` does not have a piece of it. */
export function wholeChat(chat: NamingChat, read: (hash: string) => unknown): Conversation {
  const found = (hash: string) => {
    const piece = read(hash);
    if (piece === undefined) throw new MissingPiece(chat);
    return piece;
  };
  return eachMessage(chat, (message) => wholeMessage(message, found)) as Conversation;
}

/**
 * Reads a chat that may name pieces. But for its names it is a chat as any other, so it is checked
 * without them and gets them back: the schema of a chat stands once, and takes no name anywhere else.
 */
export function readNaming(value: unknown): NamingChat {
  const back: (() => void)[] = [];
  /** Takes the names out of a list, and puts them back into `of` as it was read. */
  const without = (items: unknown[], of: () => unknown[]) => {
    const names = items.flatMap((item, at) =>
      isPiece(item) ? [[at, pieceSchema.parse(item)]] : [],
    );
    if (!names.length) return items;
    back.push(() => {
      const read = of();
      // From the first on, each at its place in the list as it came.
      for (const [at, name] of names as [number, Piece][]) read.splice(at, 0, name);
    });
    return items.filter((item) => !isPiece(item));
  };
  let read: NamingChat;
  /** What is no list of messages stays what it is, which the schema refuses. */
  const messages = (from: unknown, of: () => NamingMessage[]): unknown => {
    if (!Array.isArray(from)) return from;
    return from.map((message, index) => {
      if (typeof message !== 'object' || message === null) return message;
      const held = message as Record<string, unknown>;
      const changes = held.fileChanges as Record<string, unknown> | undefined;
      return {
        ...held,
        ...(Array.isArray(held.blocks)
          ? { blocks: without(held.blocks, () => of()[index].blocks) }
          : {}),
        ...(Array.isArray(changes?.edits)
          ? {
              fileChanges: {
                ...changes,
                edits: without(changes.edits, () => of()[index].fileChanges!.edits),
              },
            }
          : {}),
        ...(Array.isArray(held.artifacts)
          ? {
              artifacts: held.artifacts.map((page: { source?: unknown }, at) => {
                if (!isPiece(page?.source)) return page;
                const name = pieceSchema.parse(page.source);
                back.push(() => void (of()[index].artifacts![at].source = name));
                return { ...page, source: name.piece };
              }),
            }
          : {}),
      };
    });
  };
  const sent = value as { messages?: unknown; rewind?: { removed?: unknown } } | null;
  const rewind = sent?.rewind;
  read = sharedChatSchema.parse({
    ...sent,
    messages: messages(sent?.messages, () => read.messages),
    ...(rewind
      ? { rewind: { ...rewind, removed: messages(rewind.removed, () => read.rewind!.removed) } }
      : {}),
  });
  for (const put of back) put();
  return read;
}
