/**
 * Unsent drafts that every device of a workspace shows (requested 2026-12-10: "Can you show the
 * drafts on the PWA/visualizer as well?"): what a composer holds for a chat, or for a new chat
 * not sent yet, by its key (`chat:<id>`, `scratch:<id>`) with the time it was written
 * (src/lib/drafts.ts). A draft is taken only from a device that had seen the one it replaces, so
 * none writes over text it never showed: the others put the two together and send that
 * (src/lib/draft-exchange.ts). A draft that was sent, emptied or discarded stays as a `cleared`
 * entry for a month, so that a device that held it and missed that does not bring it back. Drafts
 * are never part of the workspace, its exports or its sync: they are kept in `drafts.json` beside
 * them, which only this store reads.
 *
 * A draft names its images (requested 2026-12-20, after they stayed on the device that attached
 * them), whose bytes a device puts in the image store first (relay/images.ts), which keeps them
 * while a draft names them. One of images alone is `cleared` with its images, as it is to apps that
 * know of none. An entry without `images` comes from such an app, and says nothing of them.
 *
 * Its revision moves with each change, and the revision answer names it with the store's id, so a
 * device asks only for what changed since it last looked, and one that finds another id (the file
 * was lost or set aside) compares everything again.
 */
import {
  closeSync,
  fsyncSync,
  mkdirSync,
  openSync,
  readFileSync,
  renameSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { join } from 'node:path';
import { randomUUID } from 'node:crypto';
import { z } from 'zod';
import { jsonEqual } from '../src/lib/json-equal.ts';

/** How long a cleared draft is remembered, by this relay's clock. */
export const clearedKept = 30 * 24 * 60 * 60 * 1000;

const count = z.number().int().nonnegative().max(Number.MAX_SAFE_INTEGER);
const draftKey = /^(?:chat|scratch):[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i;
const draft = {
  key: z.string().regex(draftKey),
  updatedAt: count,
  cleared: z.literal(true).optional(),
  images: z.array(z.object({ hash: z.string().regex(/^[0-9a-f]{64}$/) }).loose()).optional(),
};
/**
 * A draft as devices read it: its key and the time it was written, with what a device saves of
 * it, kept as it came, or `cleared` alone once nothing of it is left.
 */
const draftEntrySchema = z.object(draft).loose();
/** One as a device sends it, with the time of the version it replaces, unless it knows of none. */
export const sentDraftSchema = z.object({ ...draft, base: count.optional() }).loose();
export type DraftEntry = z.infer<typeof draftEntrySchema>;
export type SentDraft = z.infer<typeof sentDraftSchema>;

type Held = { entry: DraftEntry; rev: number; seen: number };
const fileSchema = z.object({
  version: z.literal(1),
  id: z.string().uuid(),
  revision: count,
  drafts: z.array(z.object({ entry: z.unknown(), rev: count, seen: count })),
});

export type DraftStore = ReturnType<typeof relayDrafts>;

/** `unnamed` hears of images a draft named and no longer does. */
export function relayDrafts(
  directory: string,
  now: () => number,
  unnamed: (hashes: string[]) => void = () => {},
) {
  const file = join(directory, 'drafts.json');
  let id: string = randomUUID();
  let revision = 0;
  let held = new Map<string, Held>();
  let text: string | undefined;
  try {
    text = readFileSync(file, 'utf8');
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code !== 'ENOENT') throw error;
  }
  if (text !== undefined) {
    let read: z.infer<typeof fileSchema> | undefined;
    try {
      read = fileSchema.parse(JSON.parse(text));
    } catch {
      // A file this store cannot read stays beside it, and the devices send their drafts again
      // to a store of another id.
      renameSync(file, join(directory, `drafts-unreadable-${now()}.json`));
    }
    if (read) {
      id = read.id;
      revision = read.revision;
      for (const item of read.drafts) {
        const entry = draftEntrySchema.safeParse(item.entry);
        if (!entry.success) continue;
        held.set(entry.data.key, { entry: entry.data, rev: item.rev, seen: item.seen });
        revision = Math.max(revision, item.rev);
      }
    }
  }
  const write = (next: Map<string, Held>, nextRevision: number) => {
    mkdirSync(directory, { recursive: true, mode: 0o700 });
    const temporary = `${file}.${randomUUID()}.tmp`;
    try {
      writeFileSync(
        temporary,
        JSON.stringify({ version: 1, id, revision: nextRevision, drafts: [...next.values()] }),
        { mode: 0o600 },
      );
      const fd = openSync(temporary, 'r+');
      try {
        fsyncSync(fd);
      } finally {
        closeSync(fd);
      }
      renameSync(temporary, file);
    } finally {
      rmSync(temporary, { force: true });
    }
    held = next;
    revision = nextRevision;
  };
  /** The store's id and revision, with the drafts that changed after `since`, and `also`. */
  const answer = (since: number, also?: Set<string>) => ({
    id,
    revision,
    drafts: [...held.values()]
      .filter((h) => h.rev > since || also?.has(h.entry.key))
      .map((h) => h.entry),
  });
  let tidiedAt = 0;
  return {
    /** What the revision answer says of this store. */
    state: () => ({ id, revision }),
    /** Every draft held, with the images it names. */
    entries: () => [...held.values()].map((h) => h.entry),
    read: (since: number) => answer(since),
    /**
     * Takes each draft whose device had seen the one held under its key, and answers as `read`
     * does, with what it then holds of every draft sent: the device's own, or another's in place
     * of one it did not take.
     */
    write(drafts: SentDraft[], since: number) {
      const changed = new Map<string, DraftEntry>();
      for (const { base, ...sent } of drafts) {
        const { key, updatedAt } = sent;
        const current = changed.get(key) ?? held.get(key)?.entry;
        // An app that knows of no images in drafts names none, and leaves those the draft named as
        // they are, its text cleared too: only an `images` list, `[]` included, says which stay.
        const images = sent.images ?? current?.images;
        const entry: DraftEntry =
          sent.cleared && !images?.length
            ? { key, updatedAt, cleared: true, ...(images ? { images } : {}) }
            : { ...sent, ...(images ? { images } : {}) };
        if (current && jsonEqual(current, entry)) continue;
        const seen = !current || current.updatedAt <= (base ?? -1);
        if (seen && entry.updatedAt > (current?.updatedAt ?? -1)) changed.set(entry.key, entry);
      }
      if (changed.size) {
        const next = new Map(held);
        const gone: string[] = [];
        for (const [key, entry] of changed) {
          const kept = new Set(entry.images?.map((image) => image.hash));
          for (const { hash } of held.get(key)?.entry.images ?? [])
            if (!kept.has(hash)) gone.push(hash);
          next.set(key, { entry, rev: revision + 1, seen: now() });
        }
        write(next, revision + 1);
        unnamed(gone);
      }
      return answer(since, new Set(drafts.map((draft) => draft.key)));
    },
    /** Forgets drafts cleared more than a month ago, an hour apart at most. */
    tidy() {
      if (now() - tidiedAt < 60 * 60 * 1000) return;
      tidiedAt = now();
      const next = new Map(held);
      for (const [key, h] of held)
        if (h.entry.cleared && !h.entry.images?.length && now() - h.seen > clearedKept)
          next.delete(key);
      if (next.size !== held.size) write(next, revision);
    },
  };
}
