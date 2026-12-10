/**
 * Unsent drafts between this device and the others of its workspace, through the relay's drafts
 * store (relay/drafts.ts). The store takes a draft only from a device that had seen the one it
 * replaces, so every version of a draft follows the one before it. A device that had not shows
 * what another wrote together with its own (`mergeDrafts`) and sends that: text written on two
 * devices at once is never lost on either.
 */
import {
  mergeDrafts,
  nextStamp,
  readDraftEntries,
  sharedDraft,
  type ClearedDraft,
  type DraftEntry,
  type SavedDraft,
} from './drafts';

/** The relay's drafts store: which one it is, and a revision that moves with each change. */
export type DraftStore = { id: string; revision: number };
/** Where the store stands, and the drafts it was asked for. */
export type DraftAnswer = DraftStore & { drafts: unknown };
/** A draft as a device sends it, with the time of the version it replaces, if it knows of one. */
export type SentDraft = DraftEntry & { base?: number };
/** A version of a draft: when it was written, and its text unless this device no longer knows. */
export type DraftVersion = { updatedAt: number; text?: string };

/** What the exchange reads and changes on the device it runs on. */
export type DraftDevice = {
  /** The relay's drafts store as its last answer named it, while this device reaches one. */
  store(): DraftStore | undefined;
  /** The drafts that changed after a revision of the store. */
  read(since: number): Promise<DraftAnswer>;
  /** Sends drafts. The answer also holds those that changed after `since`, and all it was sent. */
  write(since: number, drafts: SentDraft[]): Promise<DraftAnswer>;
  /** The drafts this device has, and those it knows to have been cleared. */
  keys(): Iterable<string>;
  /** A draft as it is here, or when it was cleared; undefined where this device never had it. */
  entry(key: string): DraftEntry | undefined;
  /** Shows a draft as another device left it, or put together with what was written here. */
  take(entry: DraftEntry, together?: { text: string; updatedAt: number }): void;
  /** The store holds a draft of this device's, which its saved copy then tells. */
  agreed(key: string): void;
};

/** How long writing goes on before the other devices see it, and how soon a failure is retried. */
const soon = 1000;
const later = 10_000;

const textOf = (entry?: DraftEntry) => (!entry || 'cleared' in entry ? '' : entry.text);

export function createDraftExchange(device: DraftDevice) {
  // Drafts changed here that the store has not taken, with the time of each change.
  const changed = new Map<string, number>();
  // The version of each draft the store was last known to hold.
  const agreed = new Map<string, DraftVersion>();
  // Versions sent to it whose arrival is not known: an answer can be lost on its way.
  const sent = new Map<string, DraftVersion[]>();
  // The store as this device last read it, unless it has to compare all of it with its drafts.
  let store: DraftStore | undefined;
  let running: Promise<void> = Promise.resolve();
  let timer: ReturnType<typeof setTimeout> | undefined;
  // Moves with each workspace: nothing of an earlier one's is taken.
  let session = 0;

  const wait = (ms: number) => (timer ??= setTimeout(() => void run(), ms));

  /** Takes what changed elsewhere and sends what changed here, after any exchange under way. */
  function run(): Promise<void> {
    clearTimeout(timer);
    timer = undefined;
    const started = session;
    running = running
      .then(() => exchange(started))
      .catch(() => {
        // What did not come in or go out does with the next exchange, or in a while.
        if (started === session) wait(later);
      });
    return running;
  }

  async function exchange(started: number) {
    const found = device.store();
    if (!found || started !== session) return;
    let whole = store?.id !== found.id;
    if (whole || found.revision !== store!.revision) {
      const since = whole ? 0 : store!.revision;
      let answer = await device.read(since);
      if (started !== session) return;
      // A relay put back on a backup of its data went back: all of it is compared again.
      if (!whole && (answer.id !== store?.id || answer.revision < since)) {
        whole = true;
        answer = await device.read(0);
        if (started !== session) return;
      }
      const held = new Map(take(answer).map((entry) => [entry.key, entry.updatedAt]));
      if (whole)
        for (const key of device.keys()) {
          const at = sharedDraft(key) ? device.entry(key)?.updatedAt : undefined;
          if (at !== undefined && (held.get(key) ?? -1) < at) changed.set(key, at);
        }
    }
    if (!changed.size || !store) return;
    const read = store;
    const sending = new Map(changed);
    const drafts = [...sending.keys()].flatMap((key) => device.entry(key) ?? []);
    for (const entry of drafts) {
      const version = { updatedAt: entry.updatedAt, text: textOf(entry) };
      sent.set(entry.key, [...(sent.get(entry.key) ?? []), version]);
    }
    const bases = drafts.map((entry) => {
      const base = agreed.get(entry.key)?.updatedAt;
      return base === undefined ? entry : { ...entry, base };
    });
    let answer: DraftAnswer;
    try {
      answer = await device.write(read.revision, bases);
    } catch (error) {
      // It may have taken them all the same, which the next exchange reads before it sends more.
      if (started === session) store = undefined;
      throw error;
    }
    if (started !== session) return;
    for (const [key, at] of sending) if (changed.get(key) === at) changed.delete(key);
    take(answer);
    // Another store took them, which is compared with every draft here.
    if (answer.id !== read.id) {
      store = undefined;
      wait(soon);
    }
  }

  /** Takes the drafts the store answered with, and gives them. */
  function take(answer: DraftAnswer): DraftEntry[] {
    const entries = readDraftEntries(answer.drafts);
    for (const entry of entries) takeEntry(entry);
    store = { id: answer.id, revision: answer.revision };
    return entries;
  }

  function takeEntry(entry: DraftEntry) {
    const { key, updatedAt } = entry;
    const last = agreed.get(key);
    // This device had this version, or one that came after it.
    if (last && updatedAt <= last.updatedAt) return;
    const theirs = textOf(entry);
    const local = device.entry(key);
    // Two devices can write at the same time, by clocks that are behind what both had seen.
    const own = sent.get(key)?.some((v) => v.updatedAt === updatedAt && v.text === theirs);
    agree(key, { updatedAt, text: theirs });
    if (own) {
      device.agreed(key);
      // Written on since, and not taken then.
      if (local && local.updatedAt > updatedAt) change(key, local.updatedAt);
      return;
    }
    const text = mergeDrafts(last ? last.text : '', theirs, textOf(local));
    if (text === theirs) {
      changed.delete(key);
      device.take(entry);
      return;
    }
    const at = nextStamp(Math.max(updatedAt, local?.updatedAt ?? -1));
    device.take(entry, { text, updatedAt: at });
    change(key, at);
  }

  /** The store was known to hold this version of a draft, which what is written here follows. */
  function agree(key: string, version: DraftVersion) {
    agreed.set(key, version);
    const open = sent.get(key)?.filter((v) => v.updatedAt > version.updatedAt) ?? [];
    if (open.length) sent.set(key, open);
    else sent.delete(key);
  }

  /** A draft changed here: the other devices see it within a second or two. */
  function change(key: string, at: number) {
    if (!sharedDraft(key)) return;
    changed.set(key, at);
    wait(soon);
  }

  return {
    run,
    change,
    /** When the version of a draft the store was last known to hold was written. */
    agreedAt: (key: string) => agreed.get(key)?.updatedAt,
    /** Goes on from a copy saved on this device, which tells what the store was known to hold. */
    restore(drafts: Iterable<SavedDraft>, cleared: Iterable<ClearedDraft>) {
      const known = ({ key, updatedAt, shared }: ClearedDraft, text: string) => {
        if (shared === undefined) return;
        agree(key, { updatedAt: shared, ...(shared === updatedAt ? { text } : {}) });
      };
      for (const draft of drafts) known(draft, draft.text);
      for (const draft of cleared) known(draft, '');
    },
    /** Another workspace's drafts take the place of these, or this window closes. */
    reset() {
      session++;
      clearTimeout(timer);
      timer = undefined;
      running = Promise.resolve();
      changed.clear();
      agreed.clear();
      sent.clear();
      store = undefined;
    },
  };
}
