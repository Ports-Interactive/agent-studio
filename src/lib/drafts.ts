import { z } from 'zod';
import { lastBranchSchema, type LastBranch } from './chat-worktrees';
import { chatSettingsSchema, locationSchema, type ChatLocation, type ChatSettings } from './domain';
import { storedImage, storedImageSchema, type DraftImage, type StoredImage } from './images';
import { hasMention, mentionSchema, retainMentions, type Mention } from './mentions';

/**
 * Unsent composer content for one conversation, or for one scratch chat. Drafts are saved on this
 * device and, through the relay's drafts store (relay/drafts.ts), shown by every device of the
 * workspace (requested 2026-12-10: "Can you show the drafts on the PWA/visualizer as well?"), but
 * never added to the workspace or its exports. Attached images are part of it, saved with it
 * (requested 2026-12-20: "I noticed that the draft doesn't keep the attached image when I close and
 * reopen the app, can you fix that?") and, asked the same day, shown by the other devices too.
 */
export type Draft = {
  text: string;
  images: DraftImage[];
  mentions: Mention[];
  staleMentions: string[];
  mentionScope: string;
  updatedAt: number;
};
export type DraftContent = Omit<Draft, 'updatedAt'>;

/**
 * A new conversation before its first message is sent. Every new chat opens its own scratch
 * chat, so a folder can hold several. Its text is the draft under `scratch:<id>`, saved with the
 * computer, folder and chat settings chosen for it: account connection IDs, never credentials.
 */
export type ScratchChat = {
  id: string;
  computerId: string;
  location?: ChatLocation;
  settings?: ChatSettings;
  createdAt: number;
  /**
   * The branch chosen for it, unless it starts on the one its folder is on, and whether it starts
   * in a worktree of its own, unless that is as last chosen in its folder.
   */
  branch?: string;
  worktree?: boolean;
  /**
   * The branch last chosen in its folder when it began there, which it starts from while none is
   * chosen for it: what is chosen for other chats meanwhile is not for this one.
   */
  lastBranch?: LastBranch;
  /**
   * A chat that starts a workflow or a mission with its first message, or becomes the assistant
   * chat of the workflow `id` names (docs/WORKFLOWS.md).
   */
  workflow?: ScratchWorkflow;
};
export type ScratchWorkflow = { mode: 'workflow' | 'mission'; id?: string };
export type SavedScratch = Omit<ScratchChat, 'id'>;

export const draftKey = {
  chat: (conversationId: string) => `chat:${conversationId}`,
  scratch: (scratchId: string) => `scratch:${scratchId}`,
};
export const scratchIdOf = (key: string) =>
  key.startsWith('scratch:') ? key.slice('scratch:'.length) : undefined;

export const hasDraft = (draft?: Pick<Draft, 'text' | 'images'>) =>
  !!draft && (draft.text !== '' || draft.images.length > 0);

export function sameDraft(a: DraftContent, b: DraftContent) {
  return (
    a.text === b.text &&
    // Where mentions were chosen matters only while there are some: a draft read back from where
    // it was saved, here or on another device, has no scope without them.
    (a.mentionScope === b.mentionScope || (!a.mentions.length && !b.mentions.length)) &&
    a.images.length === b.images.length &&
    a.images.every((image, index) => image.id === b.images[index].id) &&
    JSON.stringify(a.mentions) === JSON.stringify(b.mentions) &&
    JSON.stringify(a.staleMentions) === JSON.stringify(b.staleMentions)
  );
}

/** A scratch chat's name in the sidebar: the first line of its text. */
export function scratchTitle(content: Pick<DraftContent, 'text' | 'images'>) {
  const line = content.text
    .split('\n')
    .map((l) => l.trim())
    .find(Boolean);
  return line ? line.slice(0, 120) : content.images.length ? 'Image conversation' : '';
}

const savedScratchSchema = z.object({
  computerId: z.string(),
  location: locationSchema.optional(),
  settings: chatSettingsSchema.optional(),
  createdAt: z.number().int().nonnegative().max(Number.MAX_SAFE_INTEGER),
  branch: z.string().min(1).optional(),
  worktree: z.boolean().optional(),
  lastBranch: lastBranchSchema.optional().catch(undefined),
  workflow: z
    .object({ mode: z.enum(['workflow', 'mission']), id: z.string().uuid().optional() })
    .optional(),
});
const stamp = z.number().int().nonnegative().max(Number.MAX_SAFE_INTEGER);
const savedDraftSchema = z
  .object({
    key: z
      .string()
      // `folder:` and `computer:` are the new-chat drafts of earlier releases.
      .regex(/^(?:chat|scratch|folder|computer):/),
    // Empty in a draft of images alone.
    text: z.string(),
    // The images attached to it, by reference: their bytes are kept once on this device, apart
    // from the drafts (`keepDraftImages` in src/lib/transport.ts).
    images: z.array(storedImageSchema).min(1).optional(),
    mentions: z.array(mentionSchema).min(1).optional(),
    staleMentions: z.array(z.string().min(1)).min(1).optional(),
    mentionScope: z.string().min(1).optional(),
    scratch: savedScratchSchema.optional(),
    updatedAt: stamp,
    // When the version of it was written that the relay was last known to hold, from which what
    // was written here since tells itself apart (src/lib/draft-exchange.ts), and the images it
    // named, by id.
    shared: stamp.optional(),
    sharedImages: z.array(z.string().uuid()).min(1).optional().catch(undefined),
  })
  .refine((draft) => draft.text !== '' || !!draft.images);
export type SavedDraft = z.infer<typeof savedDraftSchema>;
/**
 * A draft that was sent, emptied or discarded, kept for as long as the relay keeps one, so that a
 * copy of it another device still holds does not come back.
 */
export type ClearedDraft = { key: string; updatedAt: number; shared?: number };
export const clearedKept = 30 * 24 * 60 * 60 * 1000;
export type SavedDrafts = { version: 1; drafts: SavedDraft[]; cleared?: ClearedDraft[] };
/** A draft set or cleared in this window, applied over the copy saved on this device. */
export type DraftChange = { at: number; draft?: SavedDraft; shared?: number };
/**
 * A draft as the devices exchange it: what a device saves of it, or the time it was cleared. One
 * without `images` comes from an app that knows of none in drafts, and says nothing of them.
 */
export type DraftEntry = (
  | Omit<SavedDraft, 'shared' | 'sharedImages' | 'images'>
  | { key: string; updatedAt: number; cleared: true }
) & { images?: StoredImage[] };

const clearedSchema = z.object({
  key: z.string(),
  updatedAt: stamp,
  shared: stamp.optional().catch(undefined),
});
/** The drafts every device shows: a chat's, and a scratch chat's. */
export const sharedDraft = (key: string) =>
  /^(?:chat|scratch):[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i.test(key);
const follow = (first: string, then: string) =>
  then.trim() ? `${first.trimEnd()}\n\n${then.trimStart()}` : first.trimEnd();
/**
 * A draft's text after two devices changed it before either saw what the other did. `before` is
 * what both had, unless this one no longer knows. A change only one made stands; of two, both
 * texts stay, theirs first, unless one holds the other. Where one put a text ahead of what both
 * had, as this does and a queued message taken back does, what the other made of that follows
 * it, which is nothing once it was sent.
 */
export function mergeDrafts(before: string | undefined, theirs: string, mine: string): string {
  if (mine === before || mine === theirs) return theirs;
  if (theirs === before) return mine;
  const tail = before?.trim() ? `\n\n${before.trim()}` : undefined;
  for (const [ahead, other] of [
    [theirs.trimEnd(), mine],
    [mine.trimEnd(), theirs],
  ])
    if (tail && ahead.endsWith(tail)) return follow(ahead.slice(0, -tail.length), other);
  if (theirs.includes(mine.trim())) return theirs;
  if (mine.includes(theirs.trim())) return mine;
  return follow(theirs, mine);
}
/**
 * A draft's images after two devices changed it before either saw what the other did. `before`
 * names those both had, unless this one no longer knows. One that either attached stays, theirs
 * first, and one that either removed, or sent, goes.
 */
export function mergeDraftImages(
  before: readonly string[] | undefined,
  theirs: readonly StoredImage[],
  mine: readonly StoredImage[],
): StoredImage[] {
  const had = new Set(before);
  const [there, here] = [theirs, mine].map((images) => new Set(images.map((image) => image.id)));
  return [
    ...theirs.filter((image) => here.has(image.id) || !had.has(image.id)),
    ...mine.filter((image) => !there.has(image.id) && !had.has(image.id)),
  ];
}
/** When this device last knew a draft to change: written here or elsewhere, or cleared. */
export const knownAt = (draft: { updatedAt: number } | undefined, cleared: number | undefined) =>
  Math.max(draft?.updatedAt ?? -1, cleared ?? -1);
/**
 * The time of a change made here, after every version of the draft this device knows, so that it
 * replaces them on every device however far their clocks are apart.
 */
export const nextStamp = (known: number, now = Date.now()) => Math.max(now, known + 1);

function parseScratch(value: unknown): SavedScratch | undefined {
  const parsed = savedScratchSchema.safeParse(value);
  if (parsed.success) return parsed.data;
  // Settings another release cannot read must not move the scratch chat out of its folder.
  const { settings: _settings, ...place } = (value ?? {}) as Record<string, unknown>;
  const placed = savedScratchSchema.safeParse(place);
  return placed.success ? placed.data : undefined;
}

const readableImages = (images: unknown): StoredImage[] =>
  (Array.isArray(images) ? images : []).flatMap(
    (image) => storedImageSchema.safeParse(image).data ?? [],
  );

function parseSavedDraft(value: unknown): SavedDraft | undefined {
  const parsed = savedDraftSchema.safeParse(value);
  if (parsed.success) return parsed.data;
  // Unreadable mention metadata, settings or images must not discard the rest.
  const { key, text, images, updatedAt, scratch, shared } = (value ?? {}) as Record<
    string,
    unknown
  >;
  const readable = readableImages(images);
  const rest = savedDraftSchema.safeParse({
    key,
    text,
    images: readable.length ? readable : undefined,
    updatedAt,
    scratch: parseScratch(scratch),
    shared: stamp.safeParse(shared).data,
  });
  return rest.success ? rest.data : undefined;
}

/** Reads a saved copy leniently: damaged entries are skipped, and the newest entry per key wins. */
export function readSavedDrafts(value: unknown): Map<string, SavedDraft> {
  const drafts = new Map<string, SavedDraft>();
  const file = z.object({ version: z.literal(1), drafts: z.array(z.unknown()) }).safeParse(value);
  if (!file.success) return drafts;
  for (const entry of file.data.drafts) {
    const draft = parseSavedDraft(entry);
    if (draft && (drafts.get(draft.key)?.updatedAt ?? -1) < draft.updatedAt)
      drafts.set(draft.key, draft);
  }
  return drafts;
}

/** The drafts a saved copy remembers as cleared within the last month, by key. */
export function readClearedDrafts(value: unknown, now = Date.now()): Map<string, ClearedDraft> {
  const cleared = new Map<string, ClearedDraft>();
  const file = z.object({ version: z.literal(1), cleared: z.array(z.unknown()) }).safeParse(value);
  if (!file.success) return cleared;
  for (const entry of file.data.cleared) {
    const read = clearedSchema.safeParse(entry);
    if (!read.success || !sharedDraft(read.data.key) || now - read.data.updatedAt > clearedKept)
      continue;
    if ((cleared.get(read.data.key)?.updatedAt ?? -1) < read.data.updatedAt)
      cleared.set(read.data.key, read.data);
  }
  return cleared;
}

/** The images saved drafts name, by the hash their bytes are kept under. */
export const draftImageHashes = (drafts: Iterable<SavedDraft>) =>
  new Set([...drafts].flatMap((draft) => draft.images?.map((image) => image.hash) ?? []));

/**
 * A draft as the relay gets it: one of images alone is cleared with its images, as it is to apps
 * that know of none in drafts.
 */
export function sentDraft(entry: DraftEntry) {
  if ('cleared' in entry || entry.text) return entry;
  const { key, updatedAt, images, scratch } = entry;
  return { key, updatedAt, cleared: true as const, images, ...(scratch ? { scratch } : {}) };
}

/**
 * Reads the drafts the relay sent leniently: one this release cannot read is left out, and the
 * copy this device holds stays.
 */
export function readDraftEntries(value: unknown): DraftEntry[] {
  if (!Array.isArray(value)) return [];
  return value.flatMap((item): DraftEntry[] => {
    const { images: sent, ...entry } = (item ?? {}) as Record<string, unknown>;
    const images = readableImages(sent);
    const told = Array.isArray(sent) ? { images } : {};
    if (entry.cleared === true && !images.length) {
      const cleared = clearedSchema.safeParse(entry);
      if (!cleared.success || !sharedDraft(cleared.data.key)) return [];
      const { key, updatedAt } = cleared.data;
      return [{ key, updatedAt, cleared: true, ...told }];
    }
    const text = entry.cleared === true ? '' : entry.text;
    const draft = parseSavedDraft({ ...entry, text, ...(images.length ? { images } : {}) });
    return draft && sharedDraft(draft.key) ? [{ ...draft, ...told }] : [];
  });
}

/** A saved draft as the composer holds it, its images where this device keeps them. */
export function restoredDraft(saved: SavedDraft): Draft {
  return {
    text: saved.text,
    images: saved.images ?? [],
    mentions: saved.mentions ?? [],
    staleMentions: saved.staleMentions ?? [],
    mentionScope: saved.mentionScope ?? '',
    updatedAt: saved.updatedAt,
  };
}

/**
 * The scratch chat a saved draft belongs to. Earlier releases kept one new-chat draft per folder
 * or Standalone location (`folder:`) and per computer without one (`computer:`); each becomes a
 * scratch chat in the same place, under a new id.
 */
export function savedScratch(saved: SavedDraft): ScratchChat | undefined {
  const id = scratchIdOf(saved.key);
  if (id !== undefined)
    return z.string().uuid().safeParse(id).success
      ? { computerId: '', createdAt: saved.updatedAt, ...saved.scratch, id }
      : undefined;
  if (saved.key.startsWith('computer:'))
    return {
      id: crypto.randomUUID(),
      computerId: saved.key.slice('computer:'.length),
      createdAt: saved.updatedAt,
    };
  if (!saved.key.startsWith('folder:')) return;
  // The key is `locationKey()`: computer, execution environment and folder environment IDs,
  // then the path, which may itself contain slashes.
  const [computerId, executionId, environmentId, ...path] = saved.key
    .slice('folder:'.length)
    .split('/');
  const location = locationSchema.safeParse({
    computerId,
    environmentId,
    ...(executionId !== environmentId ? { executionEnvironmentId: executionId } : {}),
    path: path.join('/'),
  });
  return location.success
    ? {
        id: crypto.randomUUID(),
        computerId: location.data.computerId,
        location: location.data,
        createdAt: saved.updatedAt,
      }
    : undefined;
}

/** The saved form of a draft: its text and mention identity, and references to its images. */
export function savedDraft(
  key: string,
  draft?: Draft,
  scratch?: SavedScratch,
): SavedDraft | undefined {
  if (!draft || !hasDraft(draft)) return;
  const mentions = retainMentions(draft.text, draft.mentions);
  const staleMentions = [...new Set(draft.staleMentions)].filter((token) =>
    hasMention(draft.text, token),
  );
  return parseSavedDraft({
    key,
    text: draft.text,
    ...(draft.images.length ? { images: draft.images.map(storedImage) } : {}),
    ...(mentions.length ? { mentions } : {}),
    ...(staleMentions.length ? { staleMentions } : {}),
    ...(mentions.length && draft.mentionScope ? { mentionScope: draft.mentionScope } : {}),
    ...(scratch && scratchIdOf(key) !== undefined ? { scratch } : {}),
    updatedAt: draft.updatedAt,
  });
}

/**
 * Every draft, the most recently edited first, with those cleared within the last month that no
 * later draft of their key replaced.
 */
export function savedDraftsFile(
  drafts: Iterable<SavedDraft>,
  cleared: Iterable<ClearedDraft> = [],
  now = Date.now(),
): SavedDrafts {
  const kept = [...drafts].sort((a, b) => b.updatedAt - a.updatedAt);
  const live = new Map(kept.map((draft) => [draft.key, draft.updatedAt]));
  const gone = [...cleared]
    .filter((c) => (live.get(c.key) ?? -1) < c.updatedAt && now - c.updatedAt <= clearedKept)
    .sort((a, b) => b.updatedAt - a.updatedAt);
  return { version: 1, drafts: kept, ...(gone.length ? { cleared: gone } : {}) };
}

/**
 * Applies this window's changes over the saved copy. Drafts saved by another window stay, and a
 * newer save or clearing for the same chat is not replaced by an older change.
 */
export function mergeSavedDrafts(
  saved: Map<string, SavedDraft>,
  changes: Map<string, DraftChange>,
  cleared: Map<string, ClearedDraft> = new Map(),
  now = Date.now(),
): SavedDrafts {
  const next = new Map(saved);
  const gone = new Map(cleared);
  for (const [key, change] of changes) {
    if (knownAt(next.get(key), gone.get(key)?.updatedAt) > change.at) continue;
    if (change.draft) {
      next.set(key, change.draft);
      gone.delete(key);
    } else {
      next.delete(key);
      const shared = change.shared === undefined ? {} : { shared: change.shared };
      if (sharedDraft(key)) gone.set(key, { key, updatedAt: change.at, ...shared });
    }
  }
  return savedDraftsFile(next.values(), gone.values(), now);
}
