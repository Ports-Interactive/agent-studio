/**
 * The relay's store of pieces: what replies recorded as they worked and the pages they showed, each kept
 * once per workspace under the SHA-256 of its JSON, as images are (relay/images.ts). The chats name them
 * (src/lib/pieces.ts), so a change in a chat is small to send, to check and to save, and the relay holds
 * the chats in its memory without any of it: 2.6 GB of 2.7 on 2027-01-01, for 2,984 chats.
 *
 * An app that knows of pieces cuts its chats itself and sends each piece once. What another one sends is
 * cut here, and it reads whole chats. So are the files of a relay from before pieces, once it runs.
 */
import { createHash } from 'node:crypto';
import { mkdirSync, readdirSync, readFileSync, statSync } from 'node:fs';
import { join } from 'node:path';
import type { ContentBlock } from '../src/lib/domain.ts';
import { sameData } from '../src/lib/json-equal.ts';
import {
  eachMessage,
  isPiece,
  messagesOf,
  namesIn,
  namesOf,
  pieceHash,
  wholeChat,
  type NamingChat,
  type NamingMessage,
  type Piece,
} from '../src/lib/pieces.ts';
import { drop, missing, put, settle } from './saved-state.ts';

/**
 * A run of blocks or edits is closed once its JSON has this many bytes, so that a reply which goes on
 * sends its last piece alone. The open end of a running one stays in its message, which changes anyway.
 */
const closes = 64 * 1024;
/** What is shorter stays in its chat: a name is some 100 bytes long itself. */
const least = 512;
/** How long a piece stays at least that no chat names any more: a device may have read the name and ask for it. */
const grace = 60 * 60_000;

/**
 * JSON that is the same text for the same data, whoever writes it: the fields of each object by their
 * names, in the order of their UTF-16 units. The core writes it too (`canonical` in
 * src-tauri/core/src/relay_sync/pieces.rs), and both have to agree for as long as there are pieces.
 */
export function canonical(value: unknown): string {
  if (typeof value !== 'object' || value === null) return JSON.stringify(value) ?? 'null';
  if (Array.isArray(value)) return `[${value.map(canonical).join(',')}]`;
  const fields = value as Record<string, unknown>;
  const names = Object.keys(fields).filter((name) => fields[name] !== undefined);
  return `{${names
    .sort()
    .map((name) => `${JSON.stringify(name)}:${canonical(fields[name])}`)
    .join(',')}}`;
}
const hashOf = (text: string | Buffer) => createHash('sha256').update(text).digest('hex');
const sizeOf = (text: string) => Buffer.byteLength(text);

/** Takes in the JSON of a piece as its chat gets to name it. */
type Keep = (hash: string, text: string) => void;
const works = (block: ContentBlock | Piece) => isPiece(block) || block.type !== 'markdown';
/** Whether a piece holds just this, which is kept then: whoever names it may have lost it. */
function stands(name: Piece, value: unknown, keep: Keep): boolean {
  const text = canonical(value);
  if (name.bytes !== sizeOf(text) || name.piece !== hashOf(text)) return false;
  keep(name.piece, text);
  return true;
}

/** Whether these blocks or edits are what `copy` has, named there or not. */
function sameRun<T>(
  items: readonly (T | Piece)[],
  copy: readonly (T | Piece)[],
  keep: Keep,
): boolean {
  let at = 0;
  for (const one of copy) {
    const item = items[at];
    if (isPiece(one) && !isPiece(item)) {
      const run = items.slice(at, at + one.count);
      if (run.length < one.count || run.some(isPiece) || !stands(one, run, keep)) return false;
      at += one.count;
    } else if (at < items.length && sameData(item, one)) at++;
    else return false;
  }
  return at === items.length;
}
/** Whether a message holds what its `copy` does, named there or not. */
function sameMessage(message: NamingMessage, copy: NamingMessage, keep: Keep): boolean {
  const { blocks, fileChanges, artifacts, ...rest } = message;
  const { blocks: itsBlocks, fileChanges: itsChanges, artifacts: itsPages, ...itsRest } = copy;
  if (!sameData(rest, itsRest) || !fileChanges !== !itsChanges || !artifacts !== !itsPages)
    return false;
  if (fileChanges && itsChanges) {
    const { edits, ...head } = fileChanges;
    const { edits: itsEdits, ...itsHead } = itsChanges;
    if (!sameData(head, itsHead) || !sameRun(edits, itsEdits, keep)) return false;
  }
  if (artifacts && itsPages) {
    if (artifacts.length !== itsPages.length) return false;
    for (const [at, { source, ...page }] of artifacts.entries()) {
      const { source: itsSource, ...itsPage } = itsPages[at];
      if (!sameData(page, itsPage)) return false;
      const same =
        isPiece(itsSource) && !isPiece(source)
          ? stands(itsSource, source, keep)
          : sameData(source, itsSource);
      if (!same) return false;
    }
  }
  return sameRun(blocks, itsBlocks, keep);
}

/**
 * The names of a run's pieces in place of what they hold. `copies` are the same list as others have it:
 * as far as one of them goes, its pieces are taken over, and one in which something changed is cut in the
 * same place, so those after it still stand. `open` leaves the end of a running reply as it is.
 */
function cutRun<T>(
  items: readonly (T | Piece)[],
  copies: readonly (readonly (T | Piece)[] | undefined)[],
  worked: (item: T | Piece) => boolean,
  open: boolean,
  keep: Keep,
): (T | Piece)[] {
  const out: (T | Piece)[] = [];
  const name = (text: string, count: number) => {
    const piece = hashOf(text);
    keep(piece, text);
    out.push({ piece, count, bytes: sizeOf(text) });
  };
  let at = 0;
  for (const one of copies.find((copy) => copy?.some(isPiece)) ?? []) {
    const item = items[at];
    if (isPiece(one) && !isPiece(item)) {
      const run = items.slice(at, at + one.count);
      if (run.length < one.count || run.some((i) => isPiece(i) || !worked(i))) break;
      name(canonical(run), run.length);
      at += run.length;
    } else if (at < items.length && !(worked(one) && !isPiece(one)) && sameData(item, one)) {
      out.push(item);
      at++;
    } else break;
  }
  let run: T[] = [];
  let texts: string[] = [];
  let size = 0;
  const close = (end: boolean) => {
    if (size >= least && !(end && open)) name(`[${texts.join(',')}]`, run.length);
    else out.push(...run);
    run = [];
    texts = [];
    size = 0;
  };
  for (const item of items.slice(at)) {
    if (isPiece(item) || !worked(item)) {
      close(false);
      out.push(item);
      continue;
    }
    const text = canonical(item);
    run.push(item);
    texts.push(text);
    size += sizeOf(text);
    if (size >= closes) close(false);
  }
  close(true);
  return out;
}

/** The message with its work and pages named, as one of its `copies` has it where that holds the same. */
function cutMessage(message: NamingMessage, copies: NamingMessage[], keep: Keep): NamingMessage {
  const same = copies.find((copy) => copy === message || sameMessage(message, copy, keep));
  if (same) return same;
  const open = message.status === 'running';
  const { fileChanges, artifacts } = message;
  const named = (lists: readonly unknown[], was: readonly unknown[]) =>
    lists.length !== was.length || lists.some((item, at) => item !== was[at]);
  const blocks = cutRun(
    message.blocks,
    copies.map((copy) => copy.blocks),
    works,
    open,
    keep,
  );
  const edits =
    fileChanges &&
    cutRun(
      fileChanges.edits,
      copies.map((copy) => copy.fileChanges?.edits),
      () => true,
      open,
      keep,
    );
  const pages = artifacts?.map((page) => {
    if (isPiece(page.source)) return page;
    const text = canonical(page.source);
    if (sizeOf(text) < least) return page;
    const piece = hashOf(text);
    keep(piece, text);
    return { ...page, source: { piece, count: 1, bytes: sizeOf(text) } };
  });
  if (
    !named(blocks, message.blocks) &&
    !(edits && named(edits, fileChanges!.edits)) &&
    !(pages && named(pages, artifacts!))
  )
    return message;
  return {
    ...message,
    blocks,
    ...(edits ? { fileChanges: { ...fileChanges!, edits } } : {}),
    ...(pages ? { artifacts: pages } : {}),
  };
}

/**
 * The chat with the work and the pages of its messages named. A message that holds what one of `copies`
 * has of it is named as there, whoever cut that one and by whichever rule: so the same data always has
 * the same names, and two devices never send them back and forth. `keep` gets each piece that the chat holds.
 */
export function cutChat(
  chat: NamingChat,
  copies: readonly (NamingChat | undefined)[],
  keep: Keep,
): NamingChat {
  const held = copies.flatMap((copy) =>
    copy ? [new Map(messagesOf(copy).map((message) => [message.id, message]))] : [],
  );
  return eachMessage(chat, (message) =>
    cutMessage(
      message,
      held.flatMap((messages) => messages.get(message.id) ?? []),
      keep,
    ),
  );
}

/** Told when a device sends a piece that is not what its name says. */
export class WrongPiece extends Error {}

/** The pieces of a workspace, in its folder. What is there is asked of the disk each time. */
export function pieceStore(directory: string, now = Date.now) {
  const root = join(directory, 'pieces');
  const folder = (hash: string) => join(root, hash.slice(0, 2));
  const path = (hash: string) => join(folder(hash), hash);
  const list = (of: string) => {
    try {
      return readdirSync(of);
    } catch (error) {
      if (missing(error)) return [];
      throw error;
    }
  };
  /** Since when no chat names a piece, as far as `tidy` found. */
  const unnamed = new Map<string, number>();
  /** Those whose files held something else or could not be read, as where the disk failed. */
  const damaged = new Set<string>();
  /** Whether a piece is there, and as long as it has to be. One that was damaged is looked at again. */
  function has(hash: string, bytes?: number): boolean {
    if (damaged.has(hash)) return !!text(hash);
    const file = statSync(path(hash), { throwIfNoEntry: false });
    return !!file && (bytes === undefined || file.size === bytes);
  }
  /** The folders that got a piece since `settled`. */
  const touched = new Set<string>();

  /** Keeps a piece, whose hash its text has to have. */
  function keep(hash: string, text: string) {
    if (!has(hash, sizeOf(text))) {
      if (mkdirSync(folder(hash), { recursive: true, mode: 0o700 })) touched.add(root);
      put(path(hash), text);
      touched.add(folder(hash));
      damaged.delete(hash);
    }
    unnamed.delete(hash);
  }
  /** The JSON of a piece, or nothing where that is gone or damaged: whoever has it then sends it again. */
  function text(hash: string): Buffer | undefined {
    let found: Buffer | undefined;
    try {
      found = readFileSync(path(hash));
    } catch (error) {
      if (missing(error)) return undefined;
    }
    if (found && hashOf(found) === hash) {
      damaged.delete(hash);
      return found;
    }
    damaged.add(hash);
    return undefined;
  }
  const read = (hash: string): unknown => {
    const found = text(hash);
    return found && JSON.parse(found.toString('utf8'));
  };
  return {
    /** Which of these it lacks. The others stay, since a chat is about to name them. */
    missing: (hashes: string[]) =>
      hashes.filter((hash) => {
        unnamed.delete(hash);
        return !has(hash);
      }),
    text,
    keep,
    /** Keeps a piece a device sent, in place of what is there unless that is the same. */
    take(hash: string, value: unknown) {
      const sent = canonical(value);
      if (hashOf(sent) !== hash)
        throw new WrongPiece('A piece of a chat is not what its name says.');
      if (has(hash)) text(hash);
      keep(hash, sent);
    },
    /** Has the disk hold the names of the pieces kept until now, before a chat that needs them is saved. */
    settled() {
      for (const folder of touched) settle(folder);
      touched.clear();
    },
    /** The chat whole. Throws where a piece of it is gone. */
    whole: (chat: NamingChat) => wholeChat(chat, read),
    /** What a message did, as far as it is there, but for the pieces that `except` names too. */
    work({ blocks }: NamingMessage, except?: NamingMessage): ContentBlock[] {
      const known = new Set(except ? [...namesIn(except)].map(({ piece }) => piece) : []);
      return blocks.flatMap((block) => {
        if (!isPiece(block)) return [block];
        return known.has(block.piece) ? [] : ((read(block.piece) as ContentBlock[]) ?? []);
      });
    },
    /** Which pieces these chats name that it does not have. The others stay, as with `missing`. */
    lacking(chats: Iterable<NamingChat>): string[] {
      const lacking = new Set<string>();
      for (const chat of chats)
        for (const { piece, bytes } of namesOf(chat)) {
          unnamed.delete(piece);
          if (!has(piece, bytes)) lacking.add(piece);
        }
      return [...lacking];
    },
    /** Lets go of the pieces that none of these chats names, once that has been so for a while. */
    tidy(chats: Iterable<NamingChat>) {
      const named = new Set<string>();
      for (const chat of chats) for (const { piece } of namesOf(chat)) named.add(piece);
      for (const name of list(root))
        for (const file of list(join(root, name))) {
          const since = unnamed.get(file) ?? now();
          // What is no piece was left by a save that was cut short.
          const goes = now() - since >= grace || !pieceHash.safeParse(file).success;
          if (named.has(file) || goes) unnamed.delete(file);
          else unnamed.set(file, since);
          if (!named.has(file) && goes) drop(join(root, name, file));
        }
    },
  };
}
export type PieceStore = ReturnType<typeof pieceStore>;
