/**
 * What the relay keeps of a workspace on disk, each conversation in a file of its own.
 *
 * `workspace.json` held every conversation, so saving any change wrote all of them, and the relay
 * answered nobody meanwhile: 914 MB by 2026-12-07, when the owner's was away for eight to ten
 * seconds with each upload, more than half of the time (docs/decisions/a-file-for-each-chat.md). It
 * now names the conversations and holds everything else, the folder `chats` holds them, and a save
 * writes those that changed.
 *
 * A save writes each of them beside its file, whose place it then takes, and the list after them
 * in the same way. Cut short in between, it leaves conversations that are newer than the list, as
 * the revision in each file tells: what a device sent and was not told of stands, as it does when
 * only the answer is lost. A new conversation, which the list does not name yet, goes, and the
 * device sends it again.
 *
 * The VPS updater tries each release on a copy of these files, which it makes while the relay saves
 * (scripts/vps/update.ts). Files keep their names, so that such a copy holds every conversation,
 * whichever save each is from. Its list can still be from before or after its other files,
 * so one that was removed keeps its file for a while, and one that was just added may have none.
 * Any other that the list names and that has no file is lost: the relay does not start, since
 * every device would delete it.
 *
 * What a conversation names of its work and its pages lies in files of its own (relay/pieces.ts), which
 * such a copy may lack where they came meanwhile. The relay starts all the same, and a conversation with a
 * piece that is gone waits for a computer that has it.
 */
import {
  closeSync,
  fsyncSync,
  mkdirSync,
  openSync,
  readdirSync,
  readFileSync,
  readSync,
  renameSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { join } from 'node:path';
import { z } from 'zod';
import { readNaming, type NamingChat } from '../src/lib/pieces.ts';
import { sharedMetaSchema, type SharedMeta } from '../src/lib/sync.ts';
import { scanState } from '../scripts/vps/state-file.ts';

/** A workspace whose chats may name their work and pages, which the relay keeps apart (relay/pieces.ts). */
export type NamingWorkspace = SharedMeta & { conversations: NamingChat[] };

/**
 * A workspace as the relay holds it, and as it answers apps that read it whole: with the revision
 * that last changed each conversation, and the one that last changed everything else, so that a
 * device can ask what moved and send only its own changes.
 */
export type RelayState = {
  instanceId: string;
  version: 2;
  revision: number;
  workspace: NamingWorkspace;
  chatRevisions: Record<string, number>;
  metaRevision: number;
  /**
   * The last uploads taken of each device that had a name, the newest last, which their sender asks for
   * where the answer was lost. Two pages of one browser are one device, and the one may go on while the
   * other waits for its connection.
   */
  took?: Record<string, string[]>;
  /** Whether the chats of a relay from before pieces have been cut into them. */
  cut?: true;
};
type Conversation = NamingChat;

/** How long a copy of the files may take to make. */
const copying = 10 * 60_000;

const uuid = z.string().uuid();
const count = z.number().int().nonnegative();
const head = { instanceId: uuid, revision: count, workspace: sharedMetaSchema };
/** A `workspace.json` that names its conversations, with the revision that last changed each. */
const listSchema = z.object({
  ...head,
  version: z.literal(3),
  metaRevision: count,
  chats: z.record(uuid, count),
  /** Those that were just added. */
  added: z.array(uuid).optional(),
  took: z.record(uuid, z.array(uuid)).optional().catch(undefined),
  cut: z.literal(true).optional().catch(undefined),
});
/** One that holds them, as up to 1.5.0, without them. */
const wholeSchema = z.union([
  z.object({ ...head, version: z.literal(1) }),
  z.object({
    ...head,
    version: z.literal(2),
    chatRevisions: z.record(uuid, count),
    metaRevision: count,
  }),
]);
const chatSchema = z.object({ revision: count, conversation: z.unknown().transform(readNaming) });

export const missing = (error: unknown) => (error as NodeJS.ErrnoException).code === 'ENOENT';

/** Removes a file that nothing needs. One that stays goes as the relay next starts. */
export function drop(path: string) {
  try {
    rmSync(path, { force: true });
  } catch {
    /* Another program has it. */
  }
}

/** Writes a file through to the disk and lets it take the place of the one before. */
export function put(path: string, text: string) {
  const temporary = `${path}.tmp`;
  try {
    const fd = openSync(temporary, 'w', 0o600);
    try {
      writeFileSync(fd, text);
      fsyncSync(fd);
    } finally {
      closeSync(fd);
    }
    renameSync(temporary, path);
  } catch (error) {
    drop(temporary);
    throw error;
  }
}

/** Keeps a folder's names through a power cut, where the system takes asking. */
export function settle(folder: string) {
  try {
    const fd = openSync(folder, 'r');
    try {
      fsyncSync(fd);
    } finally {
      closeSync(fd);
    }
  } catch {
    /* Windows has no handle to a folder, and some file systems flush none. */
  }
}

/** The files a workspace is saved in, in its folder. */
export function savedState(directory: string, now: () => number) {
  const list = join(directory, 'workspace.json');
  const folder = join(directory, 'chats');
  const file = (id: string) => join(folder, `${id}.json`);
  // What each conversation's file holds: one that changed is another object.
  const filed = new Map<string, Conversation>();
  // The conversations as last saved, and when those that came or went lately did.
  let named = new Set<string>();
  const added = new Map<string, number>();
  const removed = new Map<string, number>();

  /** The files of conversations, finished or not. */
  function files(): string[] {
    try {
      return readdirSync(folder).filter((name) => /^[0-9a-f-]{36}\.json(\.tmp)?$/i.test(name));
    } catch (error) {
      if (missing(error)) return [];
      throw error;
    }
  }

  function readListed(): RelayState {
    const saved = listSchema.parse(JSON.parse(readFileSync(list, 'utf8')));
    const chatRevisions = saved.chats;
    const conversations: Conversation[] = [];
    let revision = saved.revision;
    for (const id of Object.keys(chatRevisions)) {
      let text: string;
      try {
        text = readFileSync(file(id), 'utf8');
      } catch (error) {
        if (missing(error) && saved.added?.includes(id)) continue;
        throw error;
      }
      const chat = chatSchema.parse(JSON.parse(text));
      if (chat.conversation.id !== id) throw new Error('A conversation is in the wrong file.');
      conversations.push(chat.conversation);
      chatRevisions[id] = Math.max(chatRevisions[id], chat.revision);
      revision = Math.max(revision, chat.revision);
    }
    for (const conversation of conversations) filed.set(conversation.id, conversation);
    // Left by a save that was cut short, or of conversations that were removed.
    for (const name of files())
      if (name.endsWith('.tmp') || !(name.slice(0, 36) in chatRevisions)) drop(join(folder, name));
    return {
      instanceId: saved.instanceId,
      version: 2,
      revision,
      workspace: { ...saved.workspace, conversations },
      chatRevisions,
      metaRevision: saved.metaRevision,
      took: saved.took,
      cut: saved.cut,
    };
  }

  /** Reads a `workspace.json` that holds its conversations, one of them at a time. */
  function readWhole(): RelayState {
    const conversations: Conversation[] = [];
    const take = (value: unknown) => void conversations.push(readNaming(value));
    const value = scanState(list, take) as { workspace?: { conversations?: unknown[] } } | null;
    // A file laid out otherwise keeps them.
    value?.workspace?.conversations?.forEach(take);
    const saved = wholeSchema.parse(value);
    const revisions = saved.version === 2 ? saved.chatRevisions : {};
    return {
      instanceId: saved.instanceId,
      version: 2,
      revision: saved.revision,
      workspace: { ...saved.workspace, conversations },
      // Everything a file from before these revisions holds is as old as the file's, so a device
      // asking what moved downloads it once and settles.
      chatRevisions: Object.fromEntries(
        conversations.map(({ id }) => [id, revisions[id] ?? saved.revision]),
      ),
      metaRevision: saved.version === 2 ? saved.metaRevision : saved.revision,
    };
  }

  return {
    /**
     * Reads what is saved. `undefined` when nothing was, and `whole` when the conversations have no
     * files yet, which a save gives them.
     */
    read(): { state: RelayState; whole: boolean } | undefined {
      const start = Buffer.alloc(64);
      try {
        const fd = openSync(list, 'r');
        try {
          readSync(fd, start, 0, start.length, 0);
        } finally {
          closeSync(fd);
        }
      } catch (error) {
        // Conversations without their list are no new workspace.
        if (missing(error) && !files().length) return undefined;
        throw error;
      }
      // `save` writes the version first.
      const whole = !start.toString().replace(/\s/g, '').startsWith('{"version":3,');
      const state = whole ? readWhole() : readListed();
      named = new Set(Object.keys(state.chatRevisions));
      return { state, whole };
    },

    /** Saves the conversations that are not as their files hold them, and everything else. */
    save(state: RelayState) {
      const { conversations, ...meta } = state.workspace;
      const revision = (id: string) => state.chatRevisions[id] ?? state.revision;
      const changed = conversations.filter((c) => filed.get(c.id) !== c);
      // The folder itself, the first time.
      if (changed.length && mkdirSync(folder, { recursive: true, mode: 0o700 })) settle(directory);
      for (const conversation of changed) {
        const { id } = conversation;
        // Until all of the save is made, its file may hold what the relay does not.
        filed.delete(id);
        put(file(id), JSON.stringify({ revision: revision(id), conversation }));
      }
      if (changed.length) settle(folder);
      // In the order of the conversations.
      const ids = new Set(conversations.map((c) => c.id));
      for (const id of Object.keys(state.chatRevisions)) ids.add(id);
      const recent = new Map([...added].filter(([, at]) => now() - at < copying));
      for (const id of ids) if (!named.has(id)) recent.set(id, now());
      put(
        list,
        JSON.stringify({
          version: 3,
          instanceId: state.instanceId,
          revision: state.revision,
          metaRevision: state.metaRevision,
          chats: Object.fromEntries([...ids].map((id) => [id, revision(id)])),
          ...(recent.size ? { added: [...recent.keys()] } : {}),
          took: state.took,
          cut: state.cut,
          workspace: {
            ...meta,
            // The VPS updater counts the replies that run here, and waits for them.
            conversations: conversations.flatMap(({ id, messages }) => {
              const running = messages.filter((message) => message.status === 'running');
              return running.length
                ? [{ id, messages: running.map(({ status }) => ({ status })) }]
                : [];
            }),
          },
        }),
      );
      settle(directory);
      for (const conversation of changed) filed.set(conversation.id, conversation);
      added.clear();
      for (const [id, at] of recent) added.set(id, at);
      for (const id of ids) removed.delete(id);
      for (const id of named) if (!ids.has(id)) removed.set(id, now());
      named = ids;
    },

    /** Removes the files of conversations that were removed, once no copy can need them. */
    tidy() {
      for (const [id, at] of removed) {
        if (now() - at < copying) continue;
        removed.delete(id);
        filed.delete(id);
        drop(file(id));
      }
    },
  };
}
