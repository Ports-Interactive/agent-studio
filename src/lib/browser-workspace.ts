import {
  initialWorkspace,
  restoreWorkspace,
  type Conversation,
  type Message,
  type Workspace,
} from './domain';
import { z } from 'zod';
import { draftImageHashes, readSavedDrafts } from './drafts';
import { sharedSchema, type SharedWorkspace } from './sync';
import { lightChat, messageIds } from './light-chats';
import { jsonEqual } from './json-equal';

export type BrowserWorkspaceScope = {
  url: string;
  workspaceId: string;
  instanceId: string;
};
// The Viewer keeps its private workspace copy, sync checkpoint and backup in IndexedDB.
// localStorage holds only about 5 MB per origin, less than two copies of a large workspace.
export type BrowserWorkspaceStore = {
  get(keys: string[]): Promise<unknown[]>;
  // Reads the given keys and every entry whose key starts with `prefix` in one transaction, so
  // no other tab's write lands between them.
  snapshot(
    keys: string[],
    prefix: string,
  ): Promise<{ values: unknown[]; entries: [string, unknown][] }>;
  // Writes only while `current` holds when the write starts, so a save from a former
  // session cannot land after that session's data was cleared.
  put(entries: [string, string | ArrayBuffer][], current?: () => boolean): Promise<boolean>;
  // Chooses what to write or remove from the stored keys, within one transaction. Writes only
  // while `current` holds, as `put` does.
  update(
    change: (keys: string[]) => { put?: [string, string][]; remove?: string[] },
    current?: () => boolean,
  ): Promise<void>;
};
export class BrowserWorkspaceStorageError extends Error {
  constructor() {
    super(
      'This browser’s saved private workspace could not be read. No saved data has been overwritten. Pair another browser to access the server copy, and recover this browser’s local data before clearing its storage.',
    );
    this.name = 'BrowserWorkspaceStorageError';
  }
}
export const browserSessionSignal = 'agent-studio.browser-session-change';
const scopePrefix = 'agent-studio.private-workspace.v1:';
const legacyKeys = [
  'agent-studio.browser.v1',
  'agent-studio.browser-sync',
  'agent-studio.browser-backup',
];
export const browserScopeKey = (scope: BrowserWorkspaceScope) =>
  `${scopePrefix}${encodeURIComponent(JSON.stringify([scope.url, scope.workspaceId, scope.instanceId]))}`;

// The unscoped copy saved before private workspaces belongs to the owner of its relay instance.
function legacyOwnerCopy(storage: Storage): [string, string][] | undefined {
  const saved = storage.getItem('agent-studio.browser.v1');
  const checkpoint = storage.getItem('agent-studio.browser-sync');
  if (!saved || !checkpoint) return undefined;
  try {
    const previous = JSON.parse(checkpoint);
    if (typeof previous.url !== 'string' || typeof previous.instanceId !== 'string')
      return undefined;
    // Validate before removing the old, unscoped copy.
    restoreWorkspace(JSON.parse(saved));
    sharedSchema.parse(previous.base);
    const key = browserScopeKey({
      url: previous.url,
      workspaceId: 'owner',
      instanceId: previous.instanceId,
    });
    return [
      [key, saved],
      [`${key}:sync`, checkpoint],
    ];
  } catch {
    // Untrusted or damaged legacy data must not replace the server workspace.
    return undefined;
  }
}

// What a workspace keeps in localStorage itself: drafts, and its accounts' usage readings
// (src/lib/usage-cache.ts).
const localSuffixes = [':drafts', ':usage'];

// Earlier releases kept this cache in localStorage. Move it into the store unchanged, never
// replacing newer stored data; drafts and usage readings stay in localStorage.
export async function adoptBrowserStorage(store: BrowserWorkspaceStore, storage: Storage) {
  const copies = new Map<string, string>();
  for (let index = 0; index < storage.length; index++) {
    const key = storage.key(index);
    if (key?.startsWith(scopePrefix) && !localSuffixes.some((suffix) => key.endsWith(suffix)))
      copies.set(key, storage.getItem(key) ?? '');
  }
  const legacy = legacyOwnerCopy(storage);
  if (legacy && !legacy.some(([key]) => copies.has(key)))
    for (const [key, value] of legacy) copies.set(key, value);
  if (copies.size) {
    await store.update((keys) => {
      const stored = new Set(keys);
      return {
        put: [...copies].filter(([key]) => {
          if (key.endsWith(':backup')) return !stored.has(key);
          // A saved workspace moves only together with its own checkpoint.
          const scope = key.replace(/:sync$/, '');
          return (
            !stored.has(scope) && !stored.has(`${scope}:index`) && !stored.has(`${scope}:sync`)
          );
        }),
      };
    });
  }
  for (const key of copies.keys()) storage.removeItem(key);
  if (legacy) for (const key of legacyKeys) storage.removeItem(key);
}

export async function clearBrowserWorkspace(
  store: BrowserWorkspaceStore,
  storage: Storage,
  scope: BrowserWorkspaceScope,
) {
  const key = browserScopeKey(scope);
  // Drafts, usage readings, and copies an earlier release has not moved yet, are in localStorage.
  for (const suffix of ['', ':sync', ':backup', ...localSuffixes])
    storage.removeItem(`${key}${suffix}`);
  await store.update((keys) => ({
    remove: keys.filter((stored) => stored === key || stored.startsWith(`${key}:`)),
  }));
}

/**
 * The images attached to unsent drafts, which no other device has until their message is sent. The
 * drafts in localStorage name each before its bytes come here, so an image none of them names is
 * one that was sent or removed.
 */
const draftImagePrefix = (key: string) => `${key}:draft-image:`;
/** Whether a stored entry is an image of this workspace's drafts that none of them names. */
function unnamedDraftImage(storage: Storage, key: string): (stored: string) => boolean {
  const prefix = draftImagePrefix(key);
  let named: Set<string>;
  try {
    const drafts: unknown = JSON.parse(storage.getItem(`${key}:drafts`) ?? 'null');
    named = draftImageHashes(readSavedDrafts(drafts).values());
  } catch {
    // Drafts that cannot be read may name any of them.
    return () => false;
  }
  return (stored) => stored.startsWith(prefix) && !named.has(stored.slice(prefix.length));
}
/** Keeps an image's bytes, and tells whether it did: nothing is kept once `current` ended. */
export const keepDraftImage = (
  store: BrowserWorkspaceStore,
  key: string,
  hash: string,
  bytes: ArrayBuffer,
  current: () => boolean,
) => store.put([[`${draftImagePrefix(key)}${hash}`, bytes]], current);
export async function readDraftImage(
  store: BrowserWorkspaceStore,
  key: string,
  hash: string,
): Promise<ArrayBuffer | undefined> {
  const [bytes] = await store.get([`${draftImagePrefix(key)}${hash}`]);
  return bytes instanceof ArrayBuffer ? bytes : undefined;
}
/** Lets go of the images this workspace's drafts no longer name. */
export const pruneDraftImages = (store: BrowserWorkspaceStore, storage: Storage, key: string) =>
  store.update((keys) => ({ remove: keys.filter(unnamedDraftImage(storage, key)) }));

export async function discardOtherBrowserWorkspaces(
  store: BrowserWorkspaceStore,
  storage: Storage,
  scope: BrowserWorkspaceScope,
) {
  const keep = browserScopeKey(scope);
  const other = (key: string) =>
    key.startsWith(scopePrefix) && key !== keep && !key.startsWith(`${keep}:`);
  const remove: string[] = [];
  for (let index = 0; index < storage.length; index++) {
    const key = storage.key(index);
    if (key && other(key)) remove.push(key);
  }
  for (const key of remove) storage.removeItem(key);
  // Legacy data can only move into the store above after validation. Once an identity is
  // accepted, do not leave unscoped chat copies behind.
  for (const key of [...legacyKeys, 'agent-studio.preview.v1']) storage.removeItem(key);
  await store.update((keys) => {
    // An image of a draft sent as the page closed is let go here.
    const unnamed = unnamedDraftImage(storage, keep);
    return { remove: keys.filter((key) => other(key) || unnamed(key)) };
  });
}

/**
 * The Viewer keeps one entry per conversation beside an index of everything else, so applying a
 * streamed reply's checkpoint writes that conversation alone. Releases before this kept the whole
 * workspace under the scope key itself; it is read once more and replaced on the next save.
 */
// A browser runs no replies: one saved as running still runs on its computer.
const viewer = { followsRuns: true };
const indexKey = (key: string) => `${key}:index`;
const chatKey = (key: string, id: string) => `${key}:chat:${id}`;
export const browserChatOrder = (index: unknown): string[] => {
  const chats = (index as { chats?: unknown })?.chats;
  if (!Array.isArray(chats) || chats.some((id) => typeof id !== 'string'))
    throw new BrowserWorkspaceStorageError();
  return chats as string[];
};

/**
 * What this device changed and has not published yet: the conversations, and whether the
 * replicated settings changed. Saved in the index, written in the same transaction as the
 * conversations, so the two never disagree however the page ends: the rest of the copy is what
 * the relay sent, which a sync never takes for this device's own change (src/lib/sync.ts).
 */
export type Unpublished = { chats: string[]; meta: boolean };
const unpublishedSchema = z.object({ chats: z.array(z.string()), meta: z.boolean() });

/**
 * Writes the index and the conversations given, or all of them when none are named, each as
 * `stored` gives it: a light connection leaves out the work the relay keeps. `unpublished` is
 * left out while it is not known, and the next start then counts every conversation as changed.
 * `pages` says the conversations are stored without the source of their pages too, which the
 * index then records.
 */
export async function saveBrowserWorkspace(
  store: BrowserWorkspaceStore,
  key: string,
  workspace: Workspace,
  changed: Conversation[] | undefined,
  current: () => boolean,
  stored: (conversation: Conversation) => Conversation = (conversation) => conversation,
  unpublished?: Unpublished,
  pages = false,
) {
  const { conversations, ...rest } = workspace;
  const order = conversations.map((c) => c.id);
  const entries: [string, string][] = [
    [
      indexKey(key),
      JSON.stringify({
        ...rest,
        chats: order,
        ...(unpublished ? { unpublished } : {}),
        ...(pages ? { pages: true } : {}),
      }),
    ],
  ];
  for (const conversation of changed ?? conversations)
    entries.push([chatKey(key, conversation.id), JSON.stringify(stored(conversation))]);
  const kept = new Set(order.map((id) => chatKey(key, id)));
  await store.update(
    (keys) => ({
      put: entries,
      // The copy an earlier release wrote whole, and any conversation that is gone.
      remove: keys.filter(
        (stored) =>
          stored === key || (stored.startsWith(`${key}:chat:`) && !kept.has(stored)),
      ),
    }),
    current,
  );
}

// A saved browser snapshot is never an authentication source. Call only after the
// server has confirmed both the session's workspace and that workspace's instance.
export async function readBrowserWorkspace(
  store: BrowserWorkspaceStore,
  scope: BrowserWorkspaceScope,
  // Whether this connection holds chats light (src/lib/light-chats.ts). A copy an earlier release
  // saved whole is read light, one conversation at a time.
  light = false,
  // Whether it holds them without the source of their pages too, which a copy saved before that
  // still has.
  pages = false,
) {
  const key = browserScopeKey(scope);
  // The index and its conversations are read together: another tab writing between two reads
  // could remove an entry the first read listed.
  const { values, entries } = await store.snapshot(
    [key, indexKey(key), `${key}:sync`, `${key}:sent`],
    chatKey(key, ''),
  );
  // Each saved string is let go once it is read: a copy saved whole holds tens of megabytes.
  const take = (at: number) => {
    const value = values[at];
    values[at] = undefined;
    return value;
  };
  const whole = take(0);
  const index = take(1);
  let checkpoint = take(2);
  const uploads = take(3);
  const saved = index === undefined ? whole : index;
  if (saved === undefined && checkpoint === undefined) return undefined;
  try {
    if (typeof checkpoint !== 'string') throw new BrowserWorkspaceStorageError();
    const previous = JSON.parse(checkpoint);
    checkpoint = undefined;
    if (previous.url !== scope.url || previous.instanceId !== scope.instanceId)
      throw new BrowserWorkspaceStorageError();
    // Whether this read found whole what a light connection holds light, which an earlier release
    // saved, so the caller writes the checkpoint back light instead of reading it whole again.
    let lightened = false;
    const lighter = (conversation: Conversation, keep?: (message: Message) => boolean) => {
      const light = lightChat(conversation, keep, pages);
      if (light !== conversation) lightened = true;
      return light;
    };
    // The baseline is the relay's own data, whose work the relay keeps.
    if (light && Array.isArray(previous.base?.conversations))
      previous.base.conversations = previous.base.conversations.map((c: Conversation) =>
        lighter(c),
      );
    const base = sharedSchema.parse(previous.base);
    // A message the baseline lacks is one only this device holds, which stays whole.
    const held = light ? messageIds(base.conversations) : undefined;
    const kept = (conversation: Conversation) =>
      held ? lighter(conversation, (message) => !held.has(message.id)) : conversation;
    // The revisions this baseline came from, when the checkpoint was written with them, and the
    // uploads that it does not hold yet (`Sent` in src/lib/transport.ts).
    const revisions: unknown = previous.revisions;
    const sent: unknown = typeof uploads === 'string' ? JSON.parse(uploads) : undefined;
    if (saved === undefined) return undefined;
    if (typeof saved !== 'string') throw new BrowserWorkspaceStorageError();
    const parsed = JSON.parse(saved);
    if (index === undefined) {
      if (held && Array.isArray(parsed.conversations))
        parsed.conversations = parsed.conversations.map(kept);
      return { workspace: restoreWorkspace(parsed, viewer), base, revisions, sent, lightened };
    }
    // An index an earlier release wrote names none, and every conversation then counts as changed.
    const unpublished: Unpublished | undefined = unpublishedSchema.safeParse(
      parsed.unpublished,
    ).data;
    delete parsed.unpublished;
    delete parsed.pages;
    const order = browserChatOrder(parsed);
    const stored = new Map(entries.map(([entry, value]) => [entry, value]));
    entries.length = 0;
    const checkpointed = new Map(base.conversations.map((c) => [c.id, c]));
    // The conversations this read changed from their saved entries, which alone the first save
    // writes again: the rest are saved as they are.
    const changed = new Set<string>();
    const conversations = order.flatMap((id) => {
      const value = stored.get(chatKey(key, id));
      stored.delete(chatKey(key, id));
      if (typeof value === 'string') {
        const saved = JSON.parse(value);
        const conversation = kept(saved);
        if (conversation !== saved) changed.add(id);
        return [conversation];
      }
      // Another tab of this workspace removes the entry of a conversation it never received,
      // after this index listed it. The conversation opens as the checkpoint holds it, and the
      // relay's copy merges over it, rather than locking this browser out of its workspace. One
      // the checkpoint lacks returns from the relay on the next sync if it ever reached it.
      const synced = checkpointed.get(id);
      if (synced) changed.add(id);
      return synced ? [synced] : [];
    });
    const workspace = restoreWorkspace(
      { ...parsed, chats: undefined, conversations },
      { ...viewer, changed },
    );
    // A conversation saved as the checkpoint holds it is the checkpoint's own, so the page keeps
    // one copy of it, as after signing in: reading both, a start held twice what signing in did,
    // 900 MB on a phone on 2026-12-09. The page's state never writes into what it was given.
    workspace.conversations = workspace.conversations.map((conversation) => {
      const synced = checkpointed.get(conversation.id);
      return synced && jsonEqual(synced, conversation) ? synced : conversation;
    });
    return { workspace, base, revisions, sent, lightened, unpublished, changed: [...changed] };
  } catch {
    throw new BrowserWorkspaceStorageError();
  }
}

/**
 * The saved copy's index alone, without reading a conversation: this device's own settings, what
 * it has not published, and whether its conversations are stored without the source of their
 * pages. `undefined` when there is no index, or one that cannot be read.
 */
export async function readBrowserIndex(
  store: BrowserWorkspaceStore,
  scope: BrowserWorkspaceScope,
): Promise<{ workspace: Workspace; unpublished?: Unpublished; pages: boolean } | undefined> {
  const [saved] = await store.get([indexKey(browserScopeKey(scope))]);
  if (typeof saved !== 'string') return undefined;
  try {
    const { unpublished, pages, chats, ...rest } = JSON.parse(saved);
    return {
      workspace: restoreWorkspace({ ...rest, conversations: [] }, viewer),
      unpublished: unpublishedSchema.safeParse(unpublished).data,
      pages: pages === true,
    };
  } catch {
    return undefined;
  }
}

const sharedFields = new Set(Object.keys(sharedSchema.shape));
/**
 * The workspace as the relay holds it, with this device's own settings from `own`, a copy saved
 * here, where there is one.
 */
export function browserWorkspaceFromServer(shared: SharedWorkspace, own?: Workspace): Workspace {
  const kept = own
    ? Object.fromEntries(Object.entries(own).filter(([key]) => !sharedFields.has(key)))
    : {};
  return { ...initialWorkspace(), ...kept, ...shared };
}
