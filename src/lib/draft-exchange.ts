/**
 * Unsent drafts between this device and the others of its workspace, through the relay's drafts
 * store (relay/drafts.ts). The store takes a draft only from a device that had seen the one it
 * replaces, so every version of a draft follows the one before it. A device that had not shows
 * what another wrote together with its own (`mergeDrafts`) and sends that: text written on two
 * devices at once is never lost on either.
 *
 * The images of a draft go through the relay's image store. A device puts each there before it
 * names it to the others, so that none shows one it cannot read, and the text waits for none.
 * Until then an image is this device's own, which nothing the others do to its draft takes away.
 */
import type { StoredImage } from './images';
import {
  mergeDraftImages,
  mergeDrafts,
  nextStamp,
  readDraftEntries,
  sentDraft,
  sharedDraft,
  type ClearedDraft,
  type DraftEntry,
  type SavedDraft,
} from './drafts';

/**
 * The relay's drafts store: which one it is, a revision that moves with each change, and whether
 * the relay keeps the images its drafts name.
 */
export type DraftStore = { id: string; revision: number; images?: boolean };
/** Where the store stands, and the drafts it was asked for. */
export type DraftAnswer = { id: string; revision: number; drafts: unknown };
/** A draft as a device sends it, with the time of the version it replaces, if it knows of one. */
export type SentDraft = ReturnType<typeof sentDraft> & { base?: number };
/**
 * A version of a draft: when it was written, with its text and its images' ids unless this device
 * no longer knows them.
 */
export type DraftVersion = { updatedAt: number; text?: string; images?: string[] };
/** A draft another device changed, as this one shows it. */
export type TakenDraft = {
  text: string;
  images: StoredImage[];
  updatedAt: number;
  /** Put together with what was here, which the others get in turn. */
  merged: boolean;
};
/** An image the relay refused, which asking again does not change. */
export class RefusedImage extends Error {}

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
  /**
   * A draft as it is here, with every image it has, or when it was cleared; undefined where this
   * device never had it.
   */
  entry(key: string): DraftEntry | undefined;
  /** Shows a draft another device changed. */
  take(entry: DraftEntry, now: TakenDraft): void;
  /** The store holds a draft of this device's, which its saved copy then tells. */
  agreed(key: string): void;
  /** The drafts here that have images. */
  pictured(): Iterable<string>;
  /** Stamps a draft again as it is, for the others to take it with an image it now names. */
  restamp(key: string, updatedAt: number): void;
  /** Which of these images the relay does not hold, all by hash. */
  lacking(hashes: string[]): Promise<Iterable<string>>;
  /** Puts an image of a draft here on the relay. */
  upload(image: StoredImage): Promise<void>;
};

/** How long writing goes on before the other devices see it, and how soon a failure is retried. */
const soon = 1000;
const later = 10_000;
/** How long an image that keeps failing waits at most before it is tried again. */
const longest = 10 * 60_000;
/**
 * How long an image counts as held by the relay before a draft names it there. The relay lets go of
 * one nothing names a day after it came, such as while this computer sleeps.
 */
const heldFor = 60 * 60_000;

const textOf = (entry?: DraftEntry) => (!entry || 'cleared' in entry ? '' : entry.text);
const idsOf = (images?: StoredImage[]) => images?.map((image) => image.id);
const sameIds = (a: string[] = [], b: string[] = []) =>
  a.length === b.length && a.every((id, index) => id === b[index]);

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
  // Whether the relay this exchange reached keeps the images of drafts.
  let pictures = false;
  // Images of drafts here, by id: when those whose draft may not name them there yet were found or
  // put on the relay, those on their way, one after another, and when those that failed go again.
  const there = new Map<string, number>();
  const going = new Set<string>();
  let uploads: Promise<void> = Promise.resolve();
  const resting = new Map<string, { until: number; pause: number }>();
  let pictureTimer: ReturnType<typeof setTimeout> | undefined;
  let pictureAt = Infinity;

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

  /** Whether a draft names an image to the others: it did already, or the relay holds it. */
  function named(key: string, { id }: StoredImage) {
    if (!pictures) return false;
    const found = there.get(id);
    if (found !== undefined && Date.now() - found < heldFor) return true;
    return !!agreed.get(key)?.images?.includes(id);
  }

  /** A draft as the others get it: without the images the relay does not have yet, or keep. */
  function shared(key: string): DraftEntry | undefined {
    const entry = device.entry(key);
    if (!entry) return;
    const { images = [], ...rest } = entry;
    const told = pictures ? { images: images.filter((image) => named(key, image)) } : {};
    if ('cleared' in rest || rest.text || told.images?.length) return { ...rest, ...told };
    return { key, updatedAt: rest.updatedAt, cleared: true, ...told };
  }

  /**
   * Has the relay hold the images of the drafts here: asks which it lacks, also of those named to
   * the others already with `anew`, and sends those on their way. A draft whose version there does
   * not name one it holds goes again.
   */
  async function offerImages(anew: boolean) {
    const started = session;
    const now = Date.now();
    const waiting = new Map<string, StoredImage>();
    let next = Infinity;
    for (const key of device.pictured())
      for (const image of device.entry(key)?.images ?? []) {
        if (!sharedDraft(key) || going.has(image.id)) continue;
        const until = resting.get(image.id)?.until;
        if (until === undefined && !anew && named(key, image)) continue;
        if (until !== undefined && until > now) next = Math.min(next, until);
        else waiting.set(image.id, image);
      }
    if (waiting.size)
      try {
        const asked = new Set([...waiting.values()].map((image) => image.hash));
        const lacking = new Set(await device.lacking([...asked]));
        if (started !== session) return;
        for (const image of waiting.values())
          if (lacking.has(image.hash)) {
            there.delete(image.id);
            upload(image);
          } else {
            resting.delete(image.id);
            there.set(image.id, now);
          }
      } catch {
        if (started !== session) return;
        next = Math.min(next, now + later);
      }
    if (next < Infinity) offerAgain(next - now);
    for (const key of device.pictured()) {
      const entry = shared(key);
      const last = agreed.get(key);
      if (!last || !entry?.images || entry.updatedAt > last.updatedAt) continue;
      if (entry.images.every((image) => last.images?.includes(image.id))) continue;
      const at = nextStamp(entry.updatedAt);
      device.restamp(key, at);
      changed.set(key, at);
    }
  }
  function offerAgain(ms: number) {
    const at = Date.now() + ms;
    if (at >= pictureAt) return;
    clearTimeout(pictureTimer);
    pictureAt = at;
    pictureTimer = setTimeout(() => {
      pictureAt = Infinity;
      void run();
    }, ms);
  }

  /** Puts an image on the relay after those before it, and then has its draft name it. */
  function upload(image: StoredImage) {
    const started = session;
    const { id } = image;
    going.add(id);
    uploads = uploads.then(async () => {
      if (started !== session) return;
      try {
        // One removed or sent while it waited need not go.
        const kept = [...device.pictured()].some((key) =>
          device.entry(key)?.images?.some((other) => other.id === id),
        );
        if (kept) {
          await device.upload(image);
          if (started !== session) return;
          resting.delete(id);
          there.set(id, Date.now());
        }
        going.delete(id);
        if (kept) void run();
      } catch (error) {
        if (started !== session) return;
        going.delete(id);
        const before = resting.get(id)?.pause ?? later / 2;
        const pause = error instanceof RefusedImage ? Infinity : Math.min(before * 2, longest);
        resting.set(id, { until: Date.now() + pause, pause });
        if (pause < Infinity) offerAgain(pause);
      }
    });
  }

  async function exchange(started: number) {
    const found = device.store();
    if (!found || started !== session) return;
    pictures = !!found.images;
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
    // Text first: a page being left may have no time for more.
    await send(started);
    if (!pictures || started !== session) return;
    await offerImages(whole);
    if (started === session) await send(started);
  }

  /** Sends the drafts that changed here, and takes what the store holds of them. */
  async function send(started: number) {
    if (!changed.size || !store) return;
    const read = store;
    const sending = new Map(changed);
    const drafts = [...sending.keys()].flatMap((key) => shared(key) ?? []);
    for (const entry of drafts) {
      const { updatedAt, images } = entry;
      const version = { updatedAt, text: textOf(entry), images: idsOf(images) };
      sent.set(entry.key, [...(sent.get(entry.key) ?? []), version]);
    }
    const bases = drafts.map((entry) => {
      const base = agreed.get(entry.key)?.updatedAt;
      return base === undefined ? sentDraft(entry) : { ...sentDraft(entry), base };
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
    // What it says of images, unless its writer or the relay knows of none in drafts.
    const pictured = pictures ? entry.images : undefined;
    const ids = idsOf(pictured);
    const local = device.entry(key);
    const here = local?.images ?? [];
    // One it names is told, also where this device never heard that the relay took its word of it.
    const mine = here.filter((image) => named(key, image) || ids?.includes(image.id));
    // Two devices can write at the same time, by clocks that are behind what both had seen.
    const own = sent
      .get(key)
      ?.some((v) => v.updatedAt === updatedAt && v.text === theirs && sameIds(v.images, ids));
    agree(key, { updatedAt, text: theirs, images: ids ?? last?.images });
    if (own) {
      device.agreed(key);
      // Written on since, and not taken then.
      if (local && local.updatedAt > updatedAt) change(key, local.updatedAt);
      return;
    }
    const text = mergeDrafts(last ? last.text : '', theirs, textOf(local));
    const images = pictured ? mergeDraftImages(last ? last.images : [], pictured, mine) : mine;
    const merged = text !== theirs || !sameIds(idsOf(images), ids);
    const at = merged ? nextStamp(Math.max(updatedAt, local?.updatedAt ?? -1)) : updatedAt;
    if (!merged) changed.delete(key);
    // Images the others were never told of stay here, whatever they did to the draft.
    const untold = here.filter((image) => !mine.includes(image));
    device.take(entry, { text, images: [...images, ...untold], updatedAt: at, merged });
    if (merged) change(key, at);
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
    /** The version of a draft the store was last known to hold. */
    agreed: (key: string): Readonly<DraftVersion> | undefined => agreed.get(key),
    /** Goes on from a copy saved on this device, which tells what the store was known to hold. */
    restore(drafts: Iterable<SavedDraft>, cleared: Iterable<ClearedDraft>) {
      const known = ({ key, updatedAt, shared }: ClearedDraft, text: string, images?: string[]) => {
        if (shared === undefined) return;
        agree(key, { updatedAt: shared, images, ...(shared === updatedAt ? { text } : {}) });
      };
      for (const draft of drafts) known(draft, draft.text, draft.sharedImages ?? []);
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
      clearTimeout(pictureTimer);
      pictureAt = Infinity;
      uploads = Promise.resolve();
      there.clear();
      going.clear();
      resting.clear();
    },
  };
}
